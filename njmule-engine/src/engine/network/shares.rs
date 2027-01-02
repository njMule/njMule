// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shared files of the network: the folders read off the engine's task at the start, every ten minutes and when
//! they change, and the files new to them hashed one after the other on a thread of their own.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::{Network, Tick};
use crate::api::engine_status::HashingStatus;
use crate::api::log_line::Level as LogLevel;
use crate::api::search_result::Media;
use crate::api::shared_directory::SharedDirectory;
use crate::api::shared_file_info::SharedFileInfo;
use crate::api::upload_priority::UploadPriority;
use crate::ed3k::host::News;
use crate::files::container_sniffer;
use crate::files::disk_load_limiter::{DiskLoadLimiter, StopSignal};
use crate::files::hash::file_hasher::FileHashes;
use crate::files::media_info;
use crate::files::share_exclude::ShareExcludeFilter;
use crate::files::shared_files::{
    self, AfterHash, Changes, Contents, FolderSharing, Found, Listing, SavedTrees, Sharing,
};
use crate::files::source_availability::{Lookup, SourceAvailability};
use crate::persist::format::known_met::KnownFile;
use crate::persist::format::known2_met;
use crate::upload::power_share::{self, PowerShareFileMode, PowerSharePolicy, PowerShareState};
use crate::upload::upload_manager::{FileCounts, UploadManager};

/// A file that changed while it was hashed is looked at again this long after, once a copy is done.
const RESCAN_DELAY: Duration = Duration::from_secs(5);
/// A change in a shared folder is looked at this long after the last of a burst, such as a file being copied.
const WATCH_DELAY: Duration = Duration::from_secs(5);
/// How often `known.met` and `known2_64.met` are checkpointed to disk while a hashing batch is still running.
const HASHING_SAVE_INTERVAL: Duration = Duration::from_secs(60);

/// What the network keeps of its scans.
pub(super) struct SharesSide {
    // The files to hash, which the hasher takes one after the other.
    to_hash: std_mpsc::Sender<Found>,
    // Target hashing disk load percentage (10-100), updated live from preferences.
    hashing_disk_load: Arc<AtomicU32>,
    // Signals the background hasher thread to cancel pauses and exit promptly on shutdown.
    stop_hasher: StopSignal,
    // Whether a scan runs, and whether another was asked for meanwhile.
    scanning: bool,
    again: bool,
    next_scan: Instant,
    // When the folders last changed, a scan follows a moment later; the rescans every ten minutes go on meanwhile.
    changed_scan: Option<Instant>,
    // Background write of `known.met` / `known2_64.met` in flight, serialized so only one runs at a time.
    saving: Option<JoinHandle<(Option<SavedTrees>, bool)>>,
    // Earliest time to checkpoint while a hashing batch is running; cleared once hashing finishes.
    next_hashing_save: Option<Instant>,
    // Whether shared files changed during an active hashing batch and Kad's cache still needs invalidation.
    kad_shares_dirty: bool,
    // Whether the shared files changed since PowerShare last looked at them all, which it does once a second at most.
    power_share_stale: bool,
    // The files shared whose contents are to be read, and whether one is being read.
    to_read: VecDeque<[u8; 16]>,
    reading: bool,
    // The folders read, watched for changes; none where the system watches nothing.
    watch: Option<Arc<Mutex<Watch>>>,
    // The incoming and private folders of the last scan, whose change asks for another.
    folders: (Vec<PathBuf>, Vec<PathBuf>),
    // The upload priorities chosen for the files shared, which the upload queue reads; and what it counted of them
    // since the shared files last took it.
    priorities: Arc<Mutex<HashMap<[u8; 16], UploadPriority>>>,
    // Shared file hashes currently actively PowerShared, read by the upload queue.
    power_share_active: Arc<Mutex<HashSet<[u8; 16]>>>,
    power_share: PowerShareState,
    power_share_file: PathBuf,
    availability: SourceAvailability,
    counted: Arc<Mutex<HashMap<[u8; 16], Tally>>>,
    // Log and live-status state for scans and hashing batches.
    first_scan_logged: bool,
    user_scan_requested: bool,
    reported_warnings: HashSet<String>,
    current_hashing: Option<String>,
    batch_hashed: usize,
    batch_failed: usize,
}

// Requests, slots and bytes of a file.
type Tally = (u64, u64, u64);

// The watches of the folders read, which each scan updates off the engine's task: a folder watch takes a handle of the
// system, set up in a call each.
struct Watch {
    watcher: RecommendedWatcher,
    watched: HashSet<PathBuf>,
}

impl Watch {
    // Each change but a read asks for a scan; reads come from uploads and hashes.
    fn start(ticks: mpsc::UnboundedSender<Tick>) -> notify::Result<Self> {
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok_and(|event| !matches!(event.kind, EventKind::Access(_))) {
                let _ = ticks.send(Tick::SharesChanged);
            }
        })?;
        Ok(Self { watcher, watched: HashSet::new() })
    }

    // Each folder read is watched alone, not its subfolders, which a tree lists when they are shared; the watch of a
    // folder no longer read ends.
    fn follow(&mut self, folders: &[PathBuf]) {
        let read: HashSet<&PathBuf> = folders.iter().collect();
        let gone: Vec<PathBuf> = self.watched.iter().filter(|dir| !read.contains(dir)).cloned().collect();
        for dir in gone {
            self.watched.remove(&dir);
            let _ = self.watcher.unwatch(&dir);
        }
        for dir in folders {
            if self.watched.contains(dir) {
                continue;
            }
            match self.watcher.watch(dir, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    self.watched.insert(dir.clone());
                }
                Err(e) => tracing::debug!("Cannot watch {}: {e}", dir.display()),
            }
        }
    }
}

// Where the upload queue counts, for the shared files to take.
struct Counter(Arc<Mutex<HashMap<[u8; 16], Tally>>>);

impl Counter {
    fn add(&self, file: &[u8; 16], requests: u64, accepted: u64, bytes: u64) {
        let mut counted = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tally = counted.entry(*file).or_default();
        *tally = (tally.0.saturating_add(requests), tally.1.saturating_add(accepted), tally.2.saturating_add(bytes));
    }
}

impl FileCounts for Counter {
    fn asked(&mut self, file: &[u8; 16]) {
        self.add(file, 1, 0, 0);
    }

    fn accepted(&mut self, file: &[u8; 16]) {
        self.add(file, 0, 1, 0);
    }

    fn sent(&mut self, file: &[u8; 16], bytes: u64) {
        self.add(file, 0, 0, bytes);
    }
}

impl Drop for SharesSide {
    fn drop(&mut self) {
        self.stop_hasher.stop();
    }
}

impl SharesSide {
    /// Starts the hasher, whose hashes come back as ticks. It runs on a thread of its own, not on one of the runtime's,
    /// so that a large file being hashed holds up neither the scans nor the engine's stop.
    pub(super) fn new(ticks: mpsc::UnboundedSender<Tick>, hashing_disk_load: u32, config: &Path) -> Self {
        let power_share_file = config.join(power_share::FILE_NAME);
        let power_share = PowerShareState::load(&power_share_file);
        let watch = Watch::start(ticks.clone())
            .map_err(|e| tracing::warn!("Changes in the shared folders show at the next rescan only: {e}"))
            .ok()
            .map(|watch| Arc::new(Mutex::new(watch)));
        let (to_hash, files) = std_mpsc::channel::<Found>();
        let disk_load = Arc::new(AtomicU32::new(hashing_disk_load));
        let stop_hasher = StopSignal::new();
        let worker_load = Arc::clone(&disk_load);
        let worker_stop = stop_hasher.clone();
        let started = std::thread::Builder::new().name("njmule-hasher".to_owned()).spawn(move || {
            let mut limiter = DiskLoadLimiter::new(move || worker_load.load(Ordering::Relaxed), worker_stop.clone());
            // Ends once the network is gone.
            for found in files {
                if worker_stop.is_stopped() || ticks.send(Tick::Hashing(found.clone())).is_err() {
                    return;
                }
                let (hashes, after) = shared_files::hash_checked_with(&found, &mut limiter, &worker_stop);
                if worker_stop.is_stopped() || ticks.send(Tick::Hashed(found, hashes, after)).is_err() {
                    return;
                }
            }
        });
        if let Err(e) = started {
            tracing::error!("Cannot start the hasher, new files are not shared: {e}");
        }
        Self {
            to_hash,
            hashing_disk_load: disk_load,
            stop_hasher,
            scanning: false,
            again: false,
            next_scan: Instant::now(),
            changed_scan: None,
            saving: None,
            next_hashing_save: None,
            kad_shares_dirty: false,
            power_share_stale: false,
            to_read: VecDeque::new(),
            reading: false,
            watch,
            folders: (Vec::new(), Vec::new()),
            priorities: Arc::default(),
            power_share_active: Arc::default(),
            power_share,
            power_share_file,
            availability: SourceAvailability::default(),
            counted: Arc::default(),
            first_scan_logged: false,
            user_scan_requested: false,
            reported_warnings: HashSet::new(),
            current_hashing: None,
            batch_hashed: 0,
            batch_failed: 0,
        }
    }

    /// Updates the hashing disk load limit live without restarting the hasher thread.
    pub(super) fn set_hashing_disk_load(&self, percent: u32) {
        self.hashing_disk_load.store(percent, Ordering::Relaxed);
    }

    /// Lets the upload queue read the priorities of the files and count their requests, slots and bytes.
    pub(super) fn wire(&self, uploads: &mut UploadManager) {
        let priorities = Arc::clone(&self.priorities);
        uploads.set_priorities(move |file| {
            priorities.lock().unwrap_or_else(PoisonError::into_inner).get(file).copied().unwrap_or(UploadPriority::Auto)
        });
        let power_shared = Arc::clone(&self.power_share_active);
        uploads
            .set_power_shared(move |file| power_shared.lock().unwrap_or_else(PoisonError::into_inner).contains(file));
        uploads.count_in(Box::new(Counter(Arc::clone(&self.counted))));
    }
}

impl Network {
    /// Looks at the shared folders again, off the engine's task; a scan asked for while one runs follows it.
    pub(super) fn scan_shares(&mut self) {
        if self.shares.scanning {
            self.shares.again = true;
            return;
        }
        self.shares.scanning = true;
        self.shares.next_scan = later(shared_files::RESCAN_INTERVAL);
        self.shares.changed_scan = None;
        let (incoming, private) = self.share_folders();
        self.shared_files.set_folders(incoming.clone(), private.clone());
        self.shares.folders = (incoming, private);
        let places = self.shared_files.places();
        let ticks = self.ticks.clone();
        let watch = self.shares.watch.clone();
        tokio::task::spawn_blocking(move || {
            let listing = shared_files::list(&places);
            if let Some(watch) = watch {
                watch.lock().unwrap_or_else(PoisonError::into_inner).follow(&listing.folders);
            }
            let _ = ticks.send(Tick::Listed(listing));
        });
    }

    /// Whether the shared folders were read since the start: until then no file is known to be shared.
    pub(super) fn shares_read_once(&self) -> bool {
        self.shares.first_scan_logged
    }

    /// A shared folder changed: a scan follows once the changes stop for a moment.
    pub(super) fn shares_watched(&mut self) {
        self.shares.changed_scan = Some(later(WATCH_DELAY));
    }

    pub(super) fn shares_listed(&mut self, listing: Listing) {
        self.shares.scanning = false;
        let warnings: HashSet<String> = listing.warnings.iter().cloned().collect();
        for warning in &listing.warnings {
            if !self.shares.reported_warnings.contains(warning) {
                self.user_log(LogLevel::Warning, warning.clone());
            }
        }
        self.shares.reported_warnings = warnings;
        let changes = self.shared_files.scanned(listing);
        let queued = changes.to_hash.len();
        let known = self.shared_files.files().count();
        let remaining = self.shared_files.hashing_count();
        let announce = !self.shares.first_scan_logged || self.shares.user_scan_requested;
        if queued > 0 {
            if announce {
                self.user_log(
                    LogLevel::Info,
                    format!(
                        "Found {known} shared {}, hashing {remaining} new {}",
                        plural(known, "file", "files"),
                        plural(remaining, "file", "files"),
                    ),
                );
            } else {
                self.user_log(
                    LogLevel::Info,
                    format!("Found {queued} new {} to hash", plural(queued, "file", "files")),
                );
            }
        } else if announce {
            if remaining == 0 {
                self.user_log(LogLevel::Info, format!("Found {known} shared {}", plural(known, "file", "files")));
            } else {
                self.user_log(
                    LogLevel::Info,
                    format!("Found {known} shared {}, {remaining} still hashing", plural(known, "file", "files")),
                );
            }
        }
        self.shares.first_scan_logged = true;
        self.shares.user_scan_requested = false;
        self.shares_changed(changes);
        if std::mem::take(&mut self.shares.again) {
            self.scan_shares();
        }
    }

    pub(super) fn shares_hashing(&mut self, found: Found) {
        let remaining = self.shared_files.hashing_count();
        self.shares.current_hashing = Some(found.name.clone());
        let done = self.shares.batch_hashed.saturating_add(self.shares.batch_failed);
        let total = done.saturating_add(remaining);
        if total > 1 {
            self.user_log(LogLevel::Info, format!("Hashing {} ({} of {total})", found.name, done.saturating_add(1)));
        } else {
            self.user_log(LogLevel::Info, format!("Hashing {}", found.name));
        }
    }

    pub(super) fn shares_hashed(&mut self, found: Found, hashes: Result<FileHashes, String>, after: AfterHash) {
        let name = found.name.clone();
        if self.shares.current_hashing.as_deref() == Some(name.as_str()) {
            self.shares.current_hashing = None;
        }
        let error = hashes.as_ref().err().cloned();
        let changes = self.shared_files.hashed_with(found, hashes, after);
        if let Some(reason) = error {
            if changes.to_hash.is_empty() {
                self.shares.batch_failed = self.shares.batch_failed.saturating_add(1);
                self.user_log(LogLevel::Error, format!("Cannot hash {name}: {reason}"));
            }
        } else if changes.rescan {
            self.user_log(LogLevel::Warning, format!("{name} changed while hashing, will retry"));
        } else {
            self.shares.batch_hashed = self.shares.batch_hashed.saturating_add(1);
            for sharing in &changes.sharing {
                if let Sharing::Shared(file) = sharing {
                    tracing::info!("Sharing {}", file.name);
                }
            }
        }
        self.shares_changed(changes);
        if self.shared_files.hashing_count() == 0 {
            self.shares.next_hashing_save = None;
            if std::mem::take(&mut self.shares.kad_shares_dirty) {
                self.kad_shares_changed();
            }
            if self.shares.batch_hashed > 0 || self.shares.batch_failed > 0 {
                if self.shares.batch_failed == 0 {
                    if self.shares.batch_hashed == 1 {
                        self.user_log(LogLevel::Success, format!("Finished hashing {name}"));
                    } else {
                        self.user_log(
                            LogLevel::Success,
                            format!("Finished hashing {} files", self.shares.batch_hashed),
                        );
                    }
                } else {
                    self.user_log(
                        LogLevel::Warning,
                        format!(
                            "Finished hashing: {} shared, {} failed",
                            self.shares.batch_hashed, self.shares.batch_failed
                        ),
                    );
                }
                self.shares.batch_hashed = 0;
                self.shares.batch_failed = 0;
            }
            if self.shared_files.is_unsaved() && self.shares.saving.is_none() {
                self.save_shares_async();
            }
        } else if self.shares.next_hashing_save.is_none() {
            self.shares.next_hashing_save = Some(later(HASHING_SAVE_INTERVAL));
        }
    }

    pub(super) async fn finish_shares_save(&mut self) {
        if let Some(saving) = self.shares.saving.take()
            && let Ok((saved, need_compact)) = saving.await
        {
            self.apply_shares_saved(saved, need_compact);
        }
    }

    fn apply_shares_saved(&mut self, saved: Option<SavedTrees>, need_compact: bool) {
        match saved {
            Some(saved) => {
                self.shared_files.commit_saved(saved);
                if self.shared_files.is_unsaved() && self.shared_files.hashing_count() == 0 {
                    self.save_shares_async();
                }
            }
            None => self.shared_files.restore_unsaved(need_compact),
        }
    }

    /// Waits for any in-flight background write of `known.met` / `known2_64.met` before the final shutdown save.
    pub(super) async fn wait_shares_save(&mut self) {
        if let Some(saving) = self.shares.saving.take()
            && let Ok((saved, need_compact)) = saving.await
        {
            match saved {
                Some(saved) => self.shared_files.commit_saved(saved),
                None => self.shared_files.restore_unsaved(need_compact),
            }
        }
    }

    fn save_shares_async(&mut self) {
        self.take_counts();
        let snapshot = self.shared_files.take_save();
        let need_compact = snapshot.needs_compact();
        let ticks = self.ticks.clone();
        self.shares.saving = Some(tokio::task::spawn_blocking(move || {
            let saved = match snapshot.write() {
                Ok(saved) => Some(saved),
                Err(e) => {
                    tracing::warn!("Cannot save the known files: {e}");
                    None
                }
            };
            let _ = ticks.send(Tick::SharesSaved);
            (saved, need_compact)
        }));
    }

    pub(super) fn shares_hashing_status(&self) -> Option<HashingStatus> {
        let remaining = self.shared_files.hashing_count();
        (remaining > 0).then(|| HashingStatus { file: self.shares.current_hashing.clone(), remaining })
    }

    /// Each second: a scan when one is due, the shared folders changed or the incoming or private folders are others,
    /// and the known files saved off the engine's task when due.
    pub(super) fn shares_second(&mut self) {
        let now = Instant::now();
        if now >= self.shares.next_scan
            || self.shares.changed_scan.is_some_and(|due| now >= due)
            || self.share_folders() != self.shares.folders
        {
            self.scan_shares();
        }
        self.shared_files.remember_downloaded(self.applied.remember_downloaded_files);
        self.take_counts();
        if self.shares.power_share_stale {
            self.refresh_power_share();
        }
        if !self.shared_files.is_unsaved() || self.shares.saving.is_some() {
            return;
        }
        let hashing = self.shared_files.hashing_count() > 0;
        if !hashing {
            self.shares.next_hashing_save = None;
            self.save_shares_async();
        } else if self.shares.next_hashing_save.is_none_or(|due| now >= due) {
            self.shares.next_hashing_save = Some(later(HASHING_SAVE_INTERVAL));
            if std::mem::take(&mut self.shares.kad_shares_dirty) {
                self.kad_shares_changed();
            }
            self.save_shares_async();
        }
    }

    /// Remembers another client's records of its files, and their trees, then looks at the folders again so that the
    /// files they name are shared without hashing them; answers how many records were new.
    pub(super) fn add_known_files(&mut self, files: &[KnownFile], trees: &[known2_met::Entry]) -> usize {
        let added = self.shared_files.add_known(files, trees);
        if added > 0 {
            self.scan_shares();
        }
        added
    }

    pub(super) fn shared_directories(&self) -> Vec<SharedDirectory> {
        self.shared_files.shared_directories()
    }

    /// Shares a folder from now on, with its subfolders or alone; why not for a private folder.
    pub(super) fn share_directory(&mut self, dir: &Path, subdirectories: bool) -> Result<(), String> {
        let (incoming, private) = self.share_folders();
        self.shared_files.set_folders(incoming, private);
        self.shared_files.add_directory(dir, subdirectories)?;
        self.shares.user_scan_requested = true;
        self.scan_shares();
        Ok(())
    }

    pub(super) fn unshare_directory(&mut self, dir: &Path) -> Result<(), String> {
        self.shared_files.remove_directory(dir).map_err(|e| format!("Cannot save the shared folders: {e}"))?;
        self.shares.user_scan_requested = true;
        self.scan_shares();
        Ok(())
    }

    pub(super) fn shared_single_files(&self) -> Vec<PathBuf> {
        self.shared_files.individual_files()
    }

    /// Shares an individual file from now on (or lifts a previous exclusion); why not for a private or invalid file.
    pub(super) fn share_file(&mut self, file: &Path) -> Result<(), String> {
        let (incoming, private) = self.share_folders();
        self.shared_files.set_folders(incoming, private);
        self.shared_files.add_file(file)?;
        self.shares.user_scan_requested = true;
        self.scan_shares();
        Ok(())
    }

    /// Stops sharing an individual file, or excludes a file inside a shared folder. Returns false when not shared.
    pub(super) fn unshare_file(&mut self, file: &Path) -> Result<bool, String> {
        let (incoming, private) = self.share_folders();
        self.shared_files.set_folders(incoming, private);
        let changed = self.shared_files.remove_file(file)?;
        if changed {
            self.shares.user_scan_requested = true;
            self.scan_shares();
        }
        Ok(changed)
    }

    /// Records a per-file exclusion for `file` (used when importing another client's exclusions).
    pub(super) fn exclude_file(&mut self, file: &Path) -> Result<bool, String> {
        let (incoming, private) = self.share_folders();
        self.shared_files.set_folders(incoming, private);
        let changed = self.shared_files.add_excluded_file(file)?;
        if changed {
            self.shares.user_scan_requested = true;
            self.scan_shares();
        }
        Ok(changed)
    }

    /// Applies a new exclusion filter and scans the shared folders again so excluded files stop being shared at once.
    pub(super) fn share_exclude_changed(&mut self, patterns: &str) {
        self.shared_files.set_exclude(ShareExcludeFilter::parse(patterns).unwrap_or_default());
        self.shares.user_scan_requested = true;
        self.scan_shares();
    }

    /// The files shared, with their priority, PowerShare status, estimated complete sources and
    /// what they were asked for and sent.
    pub(super) fn shared_file_infos(&mut self) -> Vec<SharedFileInfo> {
        self.take_counts();
        self.refresh_power_share();
        let now = Instant::now();
        let active = self.shares.power_share_active.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let files = &self.shared_files;
        let context = files.sharing_context();
        let mut folders: HashMap<&Path, FolderSharing> = HashMap::new();
        files
            .files()
            .map(|file| {
                let folder = file.path.parent().unwrap_or(&file.path);
                (file, *folders.entry(folder).or_insert_with(|| context.of_folder(folder)))
            })
            .map(|(file, sharing)| SharedFileInfo {
                hash: file.hash,
                name: file.name.clone(),
                size: file.size,
                path: file.path.clone(),
                priority: files.priority(&file.hash),
                power_share: self.shares.power_share.mode(&file.hash),
                power_share_active: active.contains(&file.hash),
                complete_sources: self.shares.availability.complete_sources(&file.hash, now),
                container_verdict: files.contents(&file.hash).unwrap_or_default().verdict,
                statistics: files.statistics(&file.hash),
                individual: !sharing.incoming && !sharing.shared && context.is_named(&file.path),
                unshareable: !sharing.incoming,
            })
            .collect()
    }

    /// Renames a shared file in its folder; false for a file not shared, why not for a name never shared or a move
    /// that fails.
    pub(super) fn rename_shared_file(&mut self, hash: &[u8; 16], name: &str) -> Result<bool, String> {
        match self.shared_files.rename(hash, name) {
            Ok(Some((file, changes))) => {
                if !changes.sharing.is_empty() {
                    self.user_log(LogLevel::Info, format!("Renamed to {}", file.path.display()));
                }
                self.shares_changed(changes);
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Sets the upload priority of a shared file; false for a file not shared.
    pub(super) fn set_upload_priority(&mut self, hash: &[u8; 16], priority: UploadPriority) -> bool {
        let set = self.shared_files.set_priority(hash, priority);
        if set {
            self.follow_priority(hash);
        }
        set
    }

    /// Sets the per-file PowerShare mode of a shared file; false for a file not shared.
    pub(super) fn set_power_share(&mut self, hash: &[u8; 16], mode: PowerShareFileMode) -> bool {
        if self.shared_files.get(hash).is_none() {
            return false;
        }
        self.shares.power_share.set_mode(*hash, mode);
        if let Err(e) = self.shares.power_share.save(&self.shares.power_share_file) {
            tracing::warn!("Cannot save PowerShare settings: {e}");
        }
        self.refresh_power_share();
        true
    }

    /// Recomputes which shared files are actively PowerShared under the current preferences and
    /// source availability observations.
    pub(super) fn refresh_power_share(&mut self) {
        self.shares.power_share_stale = false;
        let policy = self.power_share_policy();
        self.uploads.set_power_share_slot_percent(policy.slot_percent);
        let now = Instant::now();
        let mut active = HashSet::new();
        let mut shared_hashes = HashSet::new();
        for file in self.shared_files.files() {
            shared_hashes.insert(file.hash);
            let stats = self.shared_files.statistics(&file.hash);
            let complete = self.shares.availability.complete_sources(&file.hash, now);
            if self.shares.power_share.evaluate(
                file.hash,
                &file.name,
                file.size,
                stats.total_transferred,
                complete,
                &policy,
                now,
            ) {
                active.insert(file.hash);
            }
        }
        self.shares.power_share.retain_auto_for(&shared_hashes);
        self.shares.availability.retain_shared(&shared_hashes, now);
        *self.shares.power_share_active.lock().unwrap_or_else(PoisonError::into_inner) = active;
    }

    fn power_share_policy(&self) -> PowerSharePolicy {
        let prefs = self.preferences();
        PowerSharePolicy::from_raw(
            prefs.power_share,
            prefs.power_share_slot_percent,
            prefs.power_share_stop_copies,
            &prefs.power_share_keywords,
        )
    }

    /// Follows, while any file may be PowerShared, how many clients have the files asked for: as those that ask tell,
    /// and as the networks count for the files it decides about, the one most wait for first.
    pub(super) fn follow_availability(&mut self) {
        let policy = self.power_share_policy();
        if !self.shares.power_share.is_in_use(&policy) {
            return;
        }
        let now = Instant::now();
        let mut wanted = Vec::new();
        for (hash, requesters) in self.uploads.requesters() {
            let Some(file) = self.shared_files.get(&hash) else {
                continue;
            };
            self.shares.availability.record_local(hash, requesters.complete_sources(), requesters.partial, now);
            let sent = self.shared_files.statistics(&hash).total_transferred;
            if self.shares.power_share.is_automatic(&hash, &file.name, file.size, sent, &policy) {
                wanted.push((requesters.count, hash));
            }
        }
        wanted.sort_unstable_by(|one, other| other.cmp(one));
        let files: Vec<[u8; 16]> = wanted.into_iter().map(|(_, hash)| hash).collect();
        let server = self.session.id().is_some() && self.searches.may_look_up();
        let kad = self.kad.is_connected();
        if let Some(lookup) = self.shares.availability.next_lookup(&files, server, kad, now) {
            self.look_up_sources(lookup);
        }
        self.refresh_power_share();
    }

    fn look_up_sources(&mut self, lookup: Lookup) {
        let Some(size) = self.shared_files.get(&lookup.file).map(|file| file.size) else {
            return;
        };
        if lookup.server {
            let mut effects = Vec::new();
            let session = &mut self.session;
            self.searches.look_up(lookup.file, |packet| session.send(packet), &mut effects);
            self.search_effects(effects);
        }
        if lookup.kad {
            self.kad.find_sources(lookup.file, size);
        }
    }

    /// The server counts `total` sources of a file, `complete` of them with all of it: kept for a file we share.
    pub(super) fn server_counted(&mut self, hash: [u8; 16], complete: u32, total: u32) {
        if self.shared_files.get(&hash).is_some() {
            self.shares.availability.record_server(hash, complete, total, Instant::now());
        }
    }

    /// Kad found clients that have a file we share.
    pub(super) fn kad_counted(&mut self, hash: &[u8; 16], publishers: impl Iterator<Item = [u8; 16]>) {
        for user_hash in publishers {
            self.shares.availability.record_kad(hash, user_hash);
        }
    }

    pub(super) fn shares_changed(&mut self, changes: Changes) {
        self.tell_ed3k(News::SharesChanged);
        if !changes.sharing.is_empty() {
            if self.shared_files.hashing_count() > 0 {
                self.shares.kad_shares_dirty = true;
            } else {
                self.kad_shares_changed();
            }
        }
        if changes.sharing.iter().any(|sharing| matches!(sharing, Sharing::Shared(_))) {
            self.publisher.changed(None);
        }
        for sharing in &changes.sharing {
            match sharing {
                Sharing::Shared(file) | Sharing::Unshared(file) => self.follow_priority(&file.hash),
            }
            if let Sharing::Shared(file) = sharing
                && self.shared_files.contents(&file.hash).is_none()
            {
                self.shares.to_read.push_back(file.hash);
            }
        }
        self.read_next_contents();
        self.shares.power_share_stale |= !changes.sharing.is_empty();
        for found in changes.to_hash {
            if self.shares.to_hash.send(found).is_err() {
                tracing::debug!("The hasher is gone");
            }
        }
        if changes.rescan {
            self.shares.next_scan = self.shares.next_scan.min(later(RESCAN_DELAY));
        }
    }

    // What the files just shared hold is read one after the other, once they are hashed: whether that fits their names,
    // and the media details the networks are told.
    fn read_next_contents(&mut self) {
        if self.shares.reading || self.shared_files.hashing_count() > 0 {
            return;
        }
        let Some((hash, path, name)) = std::iter::from_fn(|| self.shares.to_read.pop_front())
            .find_map(|hash| self.shared_files.get(&hash).map(|file| (hash, file.path.clone(), file.name.clone())))
        else {
            return;
        };
        self.shares.reading = true;
        let ticks = self.ticks.clone();
        tokio::task::spawn_blocking(move || {
            let read = container_sniffer::sniff_file_as(&name, &path).and_then(|sniffed| {
                let media = media_info::extract(&path)?.unwrap_or_default().published();
                Ok(Contents { verdict: sniffed.verdict, media })
            });
            let contents = read.inspect_err(|e| tracing::debug!("Cannot read what {} holds: {e}", path.display()));
            let _ = ticks.send(Tick::ContentsRead(hash, contents.ok()));
        });
    }

    pub(super) fn contents_read(&mut self, hash: [u8; 16], contents: Option<Contents>) {
        self.shares.reading = false;
        if let Some(contents) = contents
            && self.shared_files.set_contents(&hash, &contents)
            && contents.media != Media::default()
        {
            // Offered without them so far.
            self.publisher.changed(Some(hash));
            self.shares.kad_shares_dirty = true;
        }
        self.read_next_contents();
        if !self.shares.reading && std::mem::take(&mut self.shares.kad_shares_dirty) {
            self.kad_shares_changed();
        }
    }

    // The upload queue reads the priority chosen for a file shared; none, it takes the automatic one.
    fn follow_priority(&self, hash: &[u8; 16]) {
        let priority = self.shared_files.get(hash).map(|_| self.shared_files.priority(hash));
        let mut priorities = self.shares.priorities.lock().unwrap_or_else(PoisonError::into_inner);
        match priority {
            Some(priority) if priority != UploadPriority::Auto => priorities.insert(*hash, priority),
            _ => priorities.remove(hash),
        };
    }

    // What the upload queue counted, into the statistics of the shared files.
    fn take_counts(&mut self) {
        let counted = std::mem::take(&mut *self.shares.counted.lock().unwrap_or_else(PoisonError::into_inner));
        for (file, (requests, accepted, bytes)) in counted {
            self.shared_files.counted(&file, requests, accepted, bytes);
        }
    }

    // The folders whose files are shared besides the lists: the incoming one of the preferences and those of the
    // categories; and the temp folder, never shared.
    fn share_folders(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let dirs = &self.shared.dirs;
        let mut incoming = vec![self.applied.effective_incoming_dir(dirs)];
        incoming.extend(self.categories.iter().filter_map(|category| category.incoming.clone()));
        (incoming, vec![self.applied.effective_temp_dir(dirs)])
    }
}

fn later(wait: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(wait).unwrap_or(now)
}

fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}
