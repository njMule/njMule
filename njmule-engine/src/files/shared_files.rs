// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The complete files we share: those of the incoming folders and of the shared folders, alone or with their
//! subfolders. Hashes are remembered in `known.met` by name, size and modification time, so unchanged files are not
//! hashed again. The disk is read off the engine's task ([`list`], [`hash`]); this state only decides what is shared.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use indexmap::{IndexMap, IndexSet};
use walkdir::WalkDir;

use crate::api::ed2k_link::FileLink;
use crate::api::search_result::Media;
use crate::api::shared_directory::{self, SharedDirectory};
use crate::api::shared_file_info::Statistics;
use crate::api::upload_priority::UploadPriority;
use crate::files::container_sniffer::ContainerVerdict;
use crate::files::disk_load_limiter::{DiskLoadLimiter, StopSignal};
use crate::files::hash::aich_tree::AichTree;
use crate::files::hash::file_hasher::{self, FileHashes};
use crate::files::hash::{aich_recovery, ed2k};
use crate::files::part_file;
use crate::files::share_exclude::ShareExcludeFilter;
use crate::persist::atomic_files;
use crate::persist::format::known_met::{self, KnownFile};
use crate::persist::format::known2_met;
use crate::persist::format::text_files;
use crate::protocol::tag::{Tag, TagName, file_tag, media_tags, tags};
use crate::security::path_sanitizer;

pub const KNOWN_FILE_NAME: &str = "known.met";
/// The AICH trees of the known files, by master hash.
pub const KNOWN2_FILE_NAME: &str = "known2_64.met";
/// The folders shared alone, besides the incoming ones, one a line as other clients write them.
pub const SHARED_DIRS: &str = "shareddir.dat";
/// The folders shared with their subfolders; other clients know only [`SHARED_DIRS`].
pub const SHARED_TREES: &str = "sharedtrees.dat";
/// Individual files shared outside shared folders, and files excluded from shared folders (`-` prefix).
pub const SHARED_FILES: &str = "sharedfiles.dat";
/// A client's private key: a folder holding one is a client's configuration.
pub const CLIENT_KEY: &str = "cryptkey.dat";
/// The folders are looked at again this often.
pub const RESCAN_INTERVAL: Duration = Duration::from_secs(10 * 60);

// Seconds a file date may be off from the one recorded, besides an hour.
const DATE_SLACK: i64 = 2;
const HOUR: i64 = 3600;
// A shared tree is walked this deep, and up to so many folders.
const MAX_TREE_DEPTH: usize = 32;
const MAX_TREE_DIRS: usize = 10_000;
const HASH_ATTEMPTS: u32 = 10;
// The AICH tree of a file not shared for so long is dropped; the file is hashed again when it is shared again.
const TREE_KEPT_UNSHARED: u64 = 31 * 24 * 3600;
// AICH trees kept built, for the files clients ask recovery data of now.
const MAX_BUILT_TREES: usize = 64;
const HASH_RETRY_DELAY: Duration = Duration::from_millis(500);
const SKIPPED: [&str; 9] = [
    "desktop.ini",
    "thumbs.db",
    "ehthumbs.db",
    "ehthumbs_vista.db",
    ".ds_store",
    ".localized",
    ".directory",
    "icon\r",
    "folder.jpg",
];
// Files other programs keep beside their work: Office owner files (they carry the user's name), macOS resource forks,
// lock files, NFS leftovers and the temporary files of sync tools.
const SKIPPED_PREFIXES: [&str; 6] = ["~$", "._", ".~lock.", ".nfs", ".sb-", ".syncthing."];
// Downloads still being written by browsers and other clients, links, temporary files and backups.
const SKIPPED_SUFFIXES: [&str; 14] = [
    ".crdownload",
    ".download",
    ".partial",
    ".opdownload",
    ".!ut",
    ".!qb",
    ".bc!",
    ".temp",
    "~",
    ".lnk",
    ".tmp",
    ".bak",
    part_file::DATA_SUFFIX,
    part_file::MET_SUFFIX,
];

/// A shared file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFile {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub path: PathBuf,
    pub mtime: u32,
    pub part_hashes: Vec<[u8; 16]>,
    pub aich_hash: Option<[u8; 20]>,
}

impl SharedFile {
    pub fn link(&self) -> FileLink {
        FileLink {
            name: self.name.clone(),
            size: self.size,
            hash: self.hash,
            aich_hash: self.aich_hash,
            part_hashes: Vec::new(),
            sources: Vec::new(),
            http_sources: Vec::new(),
        }
    }

    fn record(&self) -> KnownFile {
        let mut tags = vec![
            Tag::String { name: TagName::id(file_tag::FILENAME), value: self.name.clone() },
            Tag::Int { name: TagName::id(file_tag::FILESIZE), value: self.size },
        ];
        if let Some(aich) = self.aich_hash {
            tags.push(aich_tag(aich));
        }
        KnownFile { mtime: self.mtime, file_hash: self.hash, part_hashes: self.part_hashes.clone(), tags }
    }

    fn key(&self) -> Key {
        (self.name.clone(), self.size, self.mtime)
    }
}

/// What a shared file holds, as read from the file itself: whether that fits its name, and its media details.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    pub verdict: ContainerVerdict,
    pub media: Media,
}

/// A finished download: its hash and part hashes, which its download checked, and the AICH hash of its link or
/// sources, which nothing proved to be the file's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub hash: [u8; 16],
    pub size: u64,
    pub part_hashes: Vec<[u8; 16]>,
    pub aich_hash: Option<[u8; 20]>,
}

/// A file found in a shared folder: its name, size and modification time, which tell whether it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime: u32,
}

/// A file of a shared folder, as looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Looked {
    Found(Found),
    /// There but not to be looked at, such as a locked file: shared, it stays so.
    Unreadable(PathBuf),
    /// Larger than the eD2K maximum file size; never shared.
    Oversized(PathBuf),
}

/// What is never shared: what lies in or below the configuration folder and the other private ones, the home itself,
/// and any folder holding a client's private key, another client's configuration.
#[derive(Debug, Clone, Default)]
pub struct Private {
    roots: Vec<PathBuf>,
    home: Option<PathBuf>,
}

const SECRET_HOME_DIRS: [&str; 2] = [".ssh", ".gnupg"];

impl Private {
    pub fn holds(&self, dir: &Path) -> bool {
        let absolute = shared_directory::absolute(dir);
        // Through a link or a junction, the folder itself may be a private one.
        let real = shared_directory::real(&absolute);
        self.roots.iter().any(|root| is_under(&absolute, root) || is_under(&real, root))
            || self.home.as_ref().is_some_and(|home| same_path(&absolute, home) || same_path(&real, home))
            || absolute.join(CLIENT_KEY).exists()
    }

    /// Whether a single file at `file` must never be shared: inside a private root (config, temp), inside `.ssh` or
    /// `.gnupg`, or inside a folder holding a client's private key. Unlike [`Self::holds`], a single file directly in
    /// the user's home folder is allowed.
    pub fn holds_file(&self, file: &Path) -> bool {
        let absolute = shared_directory::absolute(file);
        let real = shared_directory::real(&absolute);
        self.roots.iter().any(|root| is_under(&absolute, root) || is_under(&real, root))
            || self.home.as_ref().is_some_and(|home| {
                SECRET_HOME_DIRS.iter().any(|secret| {
                    let dir = home.join(secret);
                    is_under(&absolute, &dir) || is_under(&real, &dir)
                })
            })
            || absolute.parent().is_some_and(|parent| parent.join(CLIENT_KEY).exists())
            || real.parent().is_some_and(|parent| parent.join(CLIENT_KEY).exists())
    }
}

/// Where a scan looks, handed to [`list`] off the engine's task.
#[derive(Debug, Clone, Default)]
pub struct Places {
    incoming: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    trees: Vec<PathBuf>,
    single_files: Vec<PathBuf>,
    excluded_files: Vec<PathBuf>,
    private: Private,
    exclude: ShareExcludeFilter,
}

/// Snapshot of the configured sharing rules used to classify shared files without re-reading disk lists per file.
#[derive(Debug, Clone, Default)]
pub struct SharingContext {
    incoming: Vec<PathBuf>,
    folders: Vec<PathBuf>,
    trees: Vec<PathBuf>,
    // By the key of their path.
    single_files: HashSet<String>,
}

/// How the files of a folder are shared, the same for each of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderSharing {
    pub incoming: bool,
    /// Through the folder itself or one above it.
    pub shared: bool,
}

impl SharingContext {
    /// How the files right in `folder` are shared: asked once for each folder of a long list, as comparing paths is
    /// slow.
    pub fn of_folder(&self, folder: &Path) -> FolderSharing {
        let folder = shared_directory::absolute(folder);
        FolderSharing {
            incoming: self.incoming.iter().any(|incoming| same_path(&folder, incoming)),
            shared: self.folders.iter().any(|dir| same_path(&folder, dir))
                || self.trees.iter().any(|tree| is_under(&folder, tree)),
        }
    }

    /// Whether `file` is named on its own among the files to share.
    pub fn is_named(&self, file: &Path) -> bool {
        !self.single_files.is_empty() && self.single_files.contains(&path_key(file))
    }

    pub fn is_in_incoming(&self, file: &Path) -> bool {
        file.parent().is_some_and(|folder| self.of_folder(folder).incoming)
    }

    pub fn is_in_shared_folder(&self, file: &Path) -> bool {
        file.parent().is_some_and(|folder| self.of_folder(folder).shared)
    }

    /// True when `file` is shared on its own rather than through an incoming or shared folder.
    pub fn is_individual(&self, file: &Path) -> bool {
        self.is_named(file) && !self.is_in_incoming(file) && !self.is_in_shared_folder(file)
    }

    /// True when `file` may be unshared (any file outside the incoming folders).
    pub fn is_unshareable(&self, file: &Path) -> bool {
        !self.is_in_incoming(file)
    }
}

/// What a scan read.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub files: Vec<Looked>,
    /// The folders read: the shared ones and the subfolders of the trees, which changes in are watched for.
    pub folders: Vec<PathBuf>,
    /// Warnings raised while listing: private or unreadable folders, files above the size limit.
    pub warnings: Vec<String>,
}

/// What a scan or a hash changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// The files shared and unshared, in turn.
    pub sharing: Vec<Sharing>,
    /// The files to hash, whose hashes come back through [`SharedFiles::hashed`].
    pub to_hash: Vec<Found>,
    /// Whether a file changed while it was hashed, so that a scan must look again once it rests.
    pub rescan: bool,
}

/// A content shared, or no longer shared from any copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sharing {
    Shared(SharedFile),
    Unshared(SharedFile),
}

// The verdicts as they are kept, by their place, and the version of what reads the files, in steps that leave room for
// them.
const VERDICTS: [ContainerVerdict; 4] =
    [ContainerVerdict::Unknown, ContainerVerdict::Matches, ContainerVerdict::Mislabelled, ContainerVerdict::Fake];
const CONTENTS_VERSION: u64 = 0x10;

/// What a file looked like right after it was hashed, checked off the engine's task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterHash {
    Present { size: u64, mtime: u32 },
    Missing,
}

/// Result of writing a [`KnownSnapshot`] to disk, carrying any updated `known2_64.met` byte offsets.
#[derive(Debug, Default)]
pub struct SavedTrees {
    /// Whether `known2_64.met` was rewritten from scratch rather than appended.
    pub compacted: bool,
    /// Updated `known2_64.met` index entries (all entries when `compacted`, only appended entries otherwise).
    pub entries: Vec<known2_met::IndexEntry>,
}

#[derive(Debug)]
enum TreesWrite {
    None,
    Append(Vec<Arc<known2_met::Entry>>),
    Compact { source: Option<PathBuf>, kept: Vec<known2_met::IndexEntry>, added: Vec<Arc<known2_met::Entry>> },
}

/// Snapshot of `known.met` and (when changed) `known2_64.met`, ready to be written off the engine's task.
#[derive(Debug)]
pub struct KnownSnapshot {
    config: PathBuf,
    records: Vec<KnownFile>,
    trees: TreesWrite,
}

impl KnownSnapshot {
    pub fn has_trees(&self) -> bool {
        !matches!(self.trees, TreesWrite::None)
    }

    pub fn needs_compact(&self) -> bool {
        matches!(self.trees, TreesWrite::Compact { .. })
    }

    pub fn write(self) -> io::Result<SavedTrees> {
        atomic_files::write_with(&self.config.join(KNOWN_FILE_NAME), true, false, |out| {
            known_met::write_to(out, &self.records)
        })?;
        match self.trees {
            TreesWrite::None => Ok(SavedTrees::default()),
            TreesWrite::Append(pending) => {
                if pending.is_empty() {
                    return Ok(SavedTrees::default());
                }
                let path = self.config.join(KNOWN2_FILE_NAME);
                if path.exists() {
                    let mut file = fs::OpenOptions::new().read(true).write(true).open(&path)?;
                    let entries = known2_met::append_to(&mut file, pending.iter().map(Arc::as_ref))?;
                    Ok(SavedTrees { compacted: false, entries })
                } else {
                    let mut entries = Vec::new();
                    atomic_files::write_with(&path, true, false, |out| {
                        entries =
                            known2_met::compact_to(None::<&mut fs::File>, out, &[], pending.iter().map(Arc::as_ref))?;
                        Ok(())
                    })?;
                    Ok(SavedTrees { compacted: true, entries })
                }
            }
            TreesWrite::Compact { source, kept, added } => {
                let mut src = match source {
                    Some(path) if !kept.is_empty() => Some(fs::File::open(&path)?),
                    _ => None,
                };
                let mut entries = Vec::new();
                atomic_files::write_with(&self.config.join(KNOWN2_FILE_NAME), true, false, |out| {
                    entries = known2_met::compact_to(src.as_mut(), out, &kept, added.iter().map(Arc::as_ref))?;
                    Ok(())
                })?;
                Ok(SavedTrees { compacted: true, entries })
            }
        }
    }
}

// A known file by name, size and modification time.
type Key = (String, u64, u32);

// Lightweight per-path metadata; part hashes stay only on `files` and `known`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SharedPath {
    hash: [u8; 16],
    name: String,
    size: u64,
    mtime: u32,
}

impl SharedPath {
    fn of(file: &SharedFile) -> Self {
        Self { hash: file.hash, name: file.name.clone(), size: file.size, mtime: file.mtime }
    }

    fn key(&self) -> Key {
        (self.name.clone(), self.size, self.mtime)
    }
}

#[derive(Debug, Default)]
pub struct SharedFiles {
    config: PathBuf,
    // The folders whose files are shared besides those of the lists, and those never shared besides the configuration.
    incoming: Vec<PathBuf>,
    private: Vec<PathBuf>,
    exclude: ShareExcludeFilter,
    // By hash, the copy shared; by path, lightweight metadata for every copy.
    files: IndexMap<[u8; 16], SharedFile>,
    by_path: IndexMap<PathBuf, SharedPath>,
    // Files hashed before, with a compact hash -> mtimes index so redating stays O(1).
    known: IndexMap<Key, KnownFile>,
    known_mtimes_by_hash: HashMap<[u8; 16], Vec<u32>>,
    hashing: HashSet<PathBuf>,
    // The asks, slots and bytes of the shared files in this run.
    counts: HashMap<[u8; 16], Counts>,
    // AICH trees indexed on disk in `aich_source` (master hash -> byte offset and block count), plus newly hashed
    // trees waiting to be flushed and trees currently in flight during a background save.
    aich_disk: IndexMap<[u8; 20], known2_met::IndexEntry>,
    aich_source: PathBuf,
    aich_pending: IndexMap<[u8; 20], Arc<known2_met::Entry>>,
    aich_in_flight: IndexMap<[u8; 20], Arc<known2_met::Entry>>,
    // Recently built AICH trees (LRU), for the files clients ask recovery data of now.
    built: IndexMap<[u8; 20], Option<Arc<AichTree>>>,
    // Whether `known2_64.met` must be rewritten (compacted) on the next save rather than appended.
    trees_need_compact: bool,
    // Finished downloads hashed again for their own tree; and those that finished while a scan was hashing their file,
    // maybe before it was whole.
    awaiting_tree: HashMap<PathBuf, Finished>,
    finishing: HashMap<PathBuf, Finished>,
    // Whether a scan said which files are shared.
    scanned: bool,
    // Whether known.met leaves out the files no longer shared, and with them what tells the files downloaded before.
    forget_downloaded: bool,
    // Whether known.met is behind what is known.
    unsaved: bool,
    closed: bool,
}

// The counts of a run, which start from the totals known.met kept; both are written back at each save.
#[derive(Debug, Clone, Copy, Default)]
struct Counts {
    requests_before: u64,
    accepted_before: u64,
    transferred_before: u64,
    requests: u64,
    accepted: u64,
    transferred: u64,
}

impl Counts {
    fn before(record: &KnownFile) -> Self {
        Self {
            requests_before: record.requests(),
            accepted_before: record.accepted(),
            transferred_before: record.transferred(),
            ..Self::default()
        }
    }

    fn statistics(&self) -> Statistics {
        Statistics {
            requests: self.requests,
            accepted: self.accepted,
            transferred: self.transferred,
            total_requests: self.requests_before.saturating_add(self.requests),
            total_accepted: self.accepted_before.saturating_add(self.accepted),
            total_transferred: self.transferred_before.saturating_add(self.transferred),
        }
    }
}

/// Why a shared file cannot be renamed.
#[derive(Debug)]
pub enum RenameError {
    /// A name the scans never share, such as that of a backup or of a hidden file: renamed so, the file would be
    /// unshared a moment later.
    NeverShared(String),
    /// The file could not be moved: another file has the name, or the disk refused.
    Failed(io::Error),
}

impl fmt::Display for RenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeverShared(name) => write!(f, "A file named {name} is not shared"),
            Self::Failed(e) => write!(f, "Cannot rename the file: {e}"),
        }
    }
}

// The file, else its backup; when both are damaged, what comes before the damage, from the one that keeps more. True
// with what was read from the backup or saved from damage, which the next save writes whole again.
fn load<T, E: std::error::Error + Send + Sync + 'static>(
    file: &Path,
    strict: impl Fn(&[u8]) -> Result<Vec<T>, E>,
    salvage: impl Fn(&[u8]) -> Vec<T>,
) -> (Vec<T>, bool) {
    match atomic_files::read_telling(file, |data| {
        strict(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }) {
        Ok(read) => (read.value, read.from_backup),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Vec::new(), false),
        Err(e) => {
            tracing::warn!("Cannot read {}; what can be read of it is kept: {e}", file.display());
            let best = [atomic_files::bak_path(file), file.to_path_buf()]
                .iter()
                .filter_map(|candidate| fs::read(candidate).ok())
                .map(|data| salvage(&data))
                .max_by_key(Vec::len)
                .unwrap_or_default();
            (best, true)
        }
    }
}

// The folders a list names; an entry that names no folder on any system is left out.
fn read_folders(file: &Path) -> Vec<PathBuf> {
    match fs::read(file) {
        Ok(data) => text_files::entries(&data)
            .into_iter()
            .filter(|entry| {
                let valid = !entry.contains('\0');
                if !valid {
                    tracing::warn!("Ignoring the shared folder {entry:?} of {}", file.display());
                }
                valid
            })
            .map(PathBuf::from)
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            tracing::warn!("Cannot read {}: {e}", file.display());
            Vec::new()
        }
    }
}

// The individual and excluded file paths recorded in `sharedfiles.dat`.
fn read_shared_file_entries(file: &Path) -> Vec<text_files::SharedFile> {
    match fs::read(file) {
        Ok(data) => text_files::shared_files(&data)
            .into_iter()
            .filter(|entry| {
                let valid = !entry.path.contains('\0');
                if !valid {
                    tracing::warn!("Ignoring the shared file {:?} of {}", entry.path, file.display());
                }
                valid
            })
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            tracing::warn!("Cannot read {}: {e}", file.display());
            Vec::new()
        }
    }
}

fn path_key(path: &Path) -> String {
    let text = shared_directory::absolute(path).to_string_lossy().into_owned();
    if cfg!(windows) { text.to_lowercase() } else { text }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) { a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b }
}

fn is_under(path: &Path, root: &Path) -> bool {
    path.ancestors().any(|ancestor| same_path(ancestor, root))
}

// Scans `known2_64.met` (or its backup when damaged) for entry offsets without loading block hashes into RAM.
fn load_aich_index(file: &Path) -> (IndexMap<[u8; 20], known2_met::IndexEntry>, PathBuf, bool) {
    let bak = atomic_files::bak_path(file);
    let mut failure = None;
    if file.exists() {
        match fs::File::open(file).and_then(|mut f| known2_met::index_from(&mut f)) {
            Ok(entries) => {
                let map = entries.into_iter().map(|entry| (entry.master_hash, entry)).collect();
                return (map, file.to_path_buf(), false);
            }
            Err(e) => {
                tracing::warn!("Cannot read {}, trying its backup: {e}", file.display());
                failure = Some(e);
            }
        }
    }
    if bak.exists() {
        match fs::File::open(&bak).and_then(|mut f| known2_met::index_from(&mut f)) {
            Ok(entries) => {
                tracing::warn!("Recovered {} from its backup", file.display());
                let map = entries.into_iter().map(|entry| (entry.master_hash, entry)).collect();
                return (map, bak, true);
            }
            Err(e) => {
                failure = failure.or(Some(e));
            }
        }
    }
    if let Some(e) = failure {
        tracing::warn!("Cannot read {}; what can be read of it is kept: {e}", file.display());
        let best = [bak, file.to_path_buf()]
            .into_iter()
            .filter_map(|candidate| {
                let mut f = fs::File::open(&candidate).ok()?;
                Some((known2_met::salvage_index_from(&mut f), candidate))
            })
            .max_by_key(|(entries, _)| entries.len());
        if let Some((entries, source)) = best {
            let map = entries.into_iter().map(|entry| (entry.master_hash, entry)).collect();
            return (map, source, true);
        }
        return (IndexMap::new(), file.to_path_buf(), true);
    }
    (IndexMap::new(), file.to_path_buf(), false)
}

impl SharedFiles {
    /// The files hashed before, from `known.met` in `config`; a scan says which are shared.
    pub fn load(config: &Path) -> Self {
        let mut shared = Self { config: config.to_path_buf(), ..Self::default() };
        let (aich_disk, aich_source, damaged_trees) = load_aich_index(&config.join(KNOWN2_FILE_NAME));
        shared.aich_disk = aich_disk;
        shared.aich_source = aich_source;
        shared.trees_need_compact = damaged_trees;
        let (records, damaged_known) = load(&config.join(KNOWN_FILE_NAME), known_met::read, known_met::salvage);
        let mut skipped = 0usize;
        for known in records {
            if let Some(key) = usable_key(&known) {
                shared.insert_known(key, known);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
        shared.unsaved = damaged_known || damaged_trees;
        if skipped > 0 {
            tracing::debug!(
                "Loaded {} known files ({skipped} unusable skipped) and {} AICH trees",
                shared.known.len(),
                shared.aich_disk.len(),
            );
        } else if !shared.known.is_empty() || !shared.aich_disk.is_empty() {
            tracing::debug!("Loaded {} known files and {} AICH trees", shared.known.len(), shared.aich_disk.len());
        }
        shared
    }

    /// Whether `known.met` keeps the files no longer shared, which tells the files downloaded before.
    pub fn remember_downloaded(&mut self, remember: bool) {
        if self.forget_downloaded == remember {
            self.forget_downloaded = !remember;
            self.unsaved = true;
        }
    }

    /// Remembers the records of another client's files, so that a scan shares the same files without hashing them
    /// again; returns how many were new. Of its AICH trees, only those of these files are kept.
    pub fn add_known(&mut self, files: &[KnownFile], trees: &[known2_met::Entry]) -> usize {
        let mut wanted = HashSet::new();
        let mut added = 0usize;
        for file in files {
            let Some(key) = usable_key(file) else {
                continue;
            };
            if !self.known.contains_key(&key) {
                wanted.extend(file.aich_hash());
                self.insert_known(key, file.clone());
                added = added.saturating_add(1);
            }
        }
        for tree in trees {
            if wanted.contains(&tree.master_hash) && !self.has_aich(&tree.master_hash) {
                self.aich_pending.insert(tree.master_hash, Arc::new(tree.clone()));
            }
        }
        if added > 0 {
            self.unsaved = true;
        }
        added
    }

    /// Sets the incoming folders, whose files are shared, and the folders never shared besides the configuration one,
    /// such as the temp one.
    pub fn set_folders(&mut self, incoming: Vec<PathBuf>, private: Vec<PathBuf>) {
        self.incoming = incoming;
        self.private = private;
    }

    /// Sets the file name exclusion filter applied to every shared folder; a scan applies the change.
    pub fn set_exclude(&mut self, exclude: ShareExcludeFilter) {
        self.exclude = exclude;
    }

    /// Takes a snapshot of `known.met` and (when changed) `known2_64.met` to write off the engine's task, clearing
    /// the dirty flags. Call [`Self::commit_saved`] on success or [`Self::restore_unsaved`] if the write fails.
    pub fn take_save(&mut self) -> KnownSnapshot {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        let mut needed = HashSet::new();
        let mut records = Vec::with_capacity(self.known.len());
        for record in self.known.values_mut() {
            let shared = self.files.contains_key(&record.file_hash);
            if self.forget_downloaded && !shared && self.scanned {
                continue;
            }
            if shared {
                set_int(record, file_tag::LASTSHARED, now);
                if let Some(counts) = self.counts.get(&record.file_hash) {
                    with_totals(record, &counts.statistics());
                }
            }
            let seen = tags::int_value(&record.tags, file_tag::LASTSHARED).unwrap_or(now);
            if (shared || !self.scanned || now.saturating_sub(seen) < TREE_KEPT_UNSHARED)
                && let Some(aich) = record.aich_hash()
            {
                needed.insert(aich);
            }
            records.push(record.clone());
        }
        let disk_before = self.aich_disk.len();
        self.aich_disk.retain(|master, _| needed.contains(master));
        if self.aich_disk.len() != disk_before {
            self.built.retain(|master, _| needed.contains(master));
            self.trees_need_compact = true;
        }
        self.aich_pending.retain(|master, _| needed.contains(master));
        let trees = if self.trees_need_compact {
            let mut added = Vec::with_capacity(self.aich_pending.len());
            for (master, entry) in self.aich_pending.drain(..) {
                added.push(Arc::clone(&entry));
                self.aich_in_flight.insert(master, entry);
            }
            let kept: Vec<known2_met::IndexEntry> = self.aich_disk.values().copied().collect();
            let source = (!kept.is_empty()).then(|| self.aich_source.clone());
            self.trees_need_compact = false;
            TreesWrite::Compact { source, kept, added }
        } else if !self.aich_pending.is_empty() {
            let mut pending = Vec::with_capacity(self.aich_pending.len());
            for (master, entry) in self.aich_pending.drain(..) {
                pending.push(Arc::clone(&entry));
                self.aich_in_flight.insert(master, entry);
            }
            TreesWrite::Append(pending)
        } else {
            TreesWrite::None
        };
        self.unsaved = false;
        KnownSnapshot { config: self.config.clone(), records, trees }
    }

    /// Commits the `known2_64.met` offsets produced by [`KnownSnapshot::write`] and releases the in-flight AICH entries
    /// from memory.
    pub fn commit_saved(&mut self, saved: SavedTrees) {
        if saved.compacted {
            self.aich_disk = saved.entries.into_iter().map(|entry| (entry.master_hash, entry)).collect();
            self.aich_source = self.config.join(KNOWN2_FILE_NAME);
        } else {
            for entry in saved.entries {
                self.aich_disk.insert(entry.master_hash, entry);
            }
        }
        self.aich_in_flight.clear();
    }

    /// Marks the known files dirty again when a background write of [`KnownSnapshot`] failed.
    pub fn restore_unsaved(&mut self, need_compact: bool) {
        self.unsaved = true;
        if need_compact {
            self.trees_need_compact = true;
        }
        for (master, entry) in self.aich_in_flight.drain(..) {
            self.aich_pending.entry(master).or_insert(entry);
        }
    }

    /// Writes `known.met`, the records of the files shared taking the date and the counts of this run, and
    /// `known2_64.met` when the trees changed. Once a scan said which files are shared, a tree no record needs goes, and
    /// so does that of a file not shared for a month: a record keeps the file known as downloaded before, a tree is
    /// needed only to share it. Then too the records of the files no longer shared go, when they are not remembered.
    pub fn save(&mut self) -> io::Result<()> {
        let snapshot = self.take_save();
        let need_compact = snapshot.needs_compact();
        match snapshot.write() {
            Ok(saved) => {
                self.commit_saved(saved);
                Ok(())
            }
            Err(e) => {
                self.restore_unsaved(need_compact);
                Err(e)
            }
        }
    }

    /// The AICH tree of the file shared with `hash`, when its block hashes are kept; loaded on demand from
    /// `known2_64.met` and cached for the requests that follow.
    pub fn aich_tree(&mut self, hash: &[u8; 16]) -> Option<Arc<AichTree>> {
        let file = self.files.get(hash)?;
        let master = file.aich_hash?;
        let size = file.size;
        if let Some(built) = self.built.shift_remove(&master) {
            self.built.insert(master, built.clone());
            return built;
        }
        let block_hashes = if let Some(entry) =
            self.aich_pending.get(&master).or_else(|| self.aich_in_flight.get(&master))
        {
            entry.block_hashes.clone()
        } else if let Some(&index) = self.aich_disk.get(&master) {
            match fs::File::open(&self.aich_source).and_then(|mut f| known2_met::read_entry_at(&mut f, index.offset)) {
                Ok(entry) if entry.master_hash == master => entry.block_hashes,
                Ok(_) => {
                    tracing::debug!("Mismatched AICH master hash in {} for {}", self.aich_source.display(), file.name);
                    return None;
                }
                Err(e) => {
                    tracing::debug!("Cannot read AICH hashes for {}: {e}", file.name);
                    return None;
                }
            }
        } else {
            return None;
        };
        let tree = match AichTree::from_block_hashes(size, block_hashes) {
            Ok(tree) if tree.master_hash() == master => Some(Arc::new(tree)),
            Ok(_) => None,
            Err(e) => {
                tracing::debug!("Unusable AICH hashes for {}: {e}", file.name);
                None
            }
        };
        self.built.insert(master, tree.clone());
        if self.built.len() > MAX_BUILT_TREES {
            self.built.shift_remove_index(0);
        }
        tree
    }

    fn has_aich(&self, master: &[u8; 20]) -> bool {
        self.aich_disk.contains_key(master)
            || self.aich_pending.contains_key(master)
            || self.aich_in_flight.contains_key(master)
    }

    /// The AICH recovery data of `part` of the file shared with `hash`, when we have its tree with `master`.
    pub fn aich_recovery(&mut self, hash: &[u8; 16], part: u32, master: &[u8; 20]) -> Option<Vec<u8>> {
        let tree = self.aich_tree(hash)?;
        if tree.master_hash() != *master || !aich_recovery::has_recovery(tree.size(), part) {
            return None;
        }
        aich_recovery::create(&tree, part).ok()
    }

    /// Whether `known.met` is behind what is known now.
    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// Saves, and from then on scans and hashes change nothing.
    pub fn close(&mut self) -> io::Result<()> {
        self.closed = true;
        self.save()
    }

    /// The folders shared alone, besides the incoming ones.
    pub fn directories(&self) -> Vec<PathBuf> {
        read_folders(&self.config.join(SHARED_DIRS))
    }

    /// The folders shared with their subfolders.
    pub fn trees(&self) -> Vec<PathBuf> {
        read_folders(&self.config.join(SHARED_TREES))
    }

    /// The folders shared alone, then those shared with their subfolders.
    pub fn shared_directories(&self) -> Vec<SharedDirectory> {
        let alone = self.directories().into_iter().map(|path| SharedDirectory { path, subdirectories: false });
        let trees = self.trees().into_iter().map(|path| SharedDirectory { path, subdirectories: true });
        alone.chain(trees).collect()
    }

    /// Individual files shared outside shared folders, as recorded in `sharedfiles.dat`.
    pub fn individual_files(&self) -> Vec<PathBuf> {
        read_shared_file_entries(&self.config.join(SHARED_FILES))
            .into_iter()
            .filter(|entry| !entry.excluded)
            .map(|entry| PathBuf::from(entry.path))
            .collect()
    }

    /// Files excluded from shared folders (`-` entries in `sharedfiles.dat`).
    pub fn excluded_files(&self) -> Vec<PathBuf> {
        read_shared_file_entries(&self.config.join(SHARED_FILES))
            .into_iter()
            .filter(|entry| entry.excluded)
            .map(|entry| PathBuf::from(entry.path))
            .collect()
    }

    /// Snapshot of the sharing rules for classifying shared files.
    pub fn sharing_context(&self) -> SharingContext {
        SharingContext {
            incoming: self.incoming.iter().map(|dir| shared_directory::absolute(dir)).collect(),
            folders: self.directories().into_iter().map(|dir| shared_directory::absolute(&dir)).collect(),
            trees: self.trees().into_iter().map(|dir| shared_directory::absolute(&dir)).collect(),
            single_files: self.individual_files().iter().map(|file| path_key(file)).collect(),
        }
    }

    /// Whether the files of `dir` must never be shared (see [`Private`]).
    pub fn is_private(&self, dir: &Path) -> bool {
        self.private_folders().holds(dir)
    }

    /// Whether a single file at `file` must never be shared (see [`Private::holds_file`]).
    pub fn is_private_file(&self, file: &Path) -> bool {
        self.private_folders().holds_file(file)
    }

    fn private_folders(&self) -> Private {
        let mut roots: Vec<PathBuf> = self.private.iter().map(|dir| shared_directory::absolute(dir)).collect();
        roots.push(shared_directory::absolute(&self.config));
        Private { roots, home: dirs::home_dir().map(|home| shared_directory::absolute(&home)) }
    }

    /// Shares `dir` too from now on, with its subfolders (also those made later) or alone; a scan shares its files.
    /// Answers why not for a private folder.
    pub fn add_directory(&mut self, dir: &Path, subdirectories: bool) -> Result<(), String> {
        let dir = shared_directory::absolute(dir);
        if self.is_private(&dir) {
            return Err(format!("Refusing to share the private folder {}", dir.display()));
        }
        self.change(SHARED_DIRS, &dir, !subdirectories)
            .and_then(|_| self.change(SHARED_TREES, &dir, subdirectories))
            .map(|_| ())
            .map_err(|e| format!("Cannot save the shared folders: {e}"))
    }

    /// Stops sharing `dir`, alone or with its subfolders; a scan unshares its files. False when it was not shared.
    pub fn remove_directory(&mut self, dir: &Path) -> io::Result<bool> {
        let dir = shared_directory::absolute(dir);
        let alone = self.change(SHARED_DIRS, &dir, false)?;
        let tree = self.change(SHARED_TREES, &dir, false)?;
        if alone || tree {
            self.prune_orphan_exclusions()?;
        }
        Ok(alone || tree)
    }

    /// Shares an individual file from now on (or lifts a previous per-file exclusion when inside a shared folder).
    pub fn add_file(&mut self, path: &Path) -> Result<(), String> {
        let file = shared_directory::absolute(path);
        if self.is_private_file(&file) {
            return Err(format!("Refusing to share the private file {}", file.display()));
        }
        let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
            return Err(format!("Invalid file name: {}", file.display()));
        };
        if is_skipped(name) {
            return Err(format!("Cannot share system or temporary file: {name}"));
        }
        let metadata = fs::symlink_metadata(&file).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => format!("File not found: {}", file.display()),
            _ => format!("Cannot read {}: {e}", file.display()),
        })?;
        if !metadata.is_file() {
            return Err(format!("Not a regular file: {}", file.display()));
        }
        if metadata.len() == 0 {
            return Err(format!("Cannot share an empty file: {name}"));
        }
        if metadata.len() > ed2k::MAX_FILE_SIZE {
            return Err(format!("File is larger than the eD2K size limit: {name}"));
        }
        let context = self.sharing_context();
        let covered_by_folder = context.is_in_incoming(&file) || context.is_in_shared_folder(&file);
        let list_path = self.config.join(SHARED_FILES);
        let mut entries = read_shared_file_entries(&list_path);
        let before_len = entries.len();
        // Re-sharing a previously excluded file lifts its exclusion.
        entries
            .retain(|entry| !(entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file)));
        let mut changed = entries.len() != before_len;
        if !covered_by_folder
            && !entries
                .iter()
                .any(|entry| !entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file))
        {
            entries.push(text_files::SharedFile { path: file.to_string_lossy().into_owned(), excluded: false });
            changed = true;
        }
        if changed {
            atomic_files::write(&list_path, &text_files::write_shared_files(&entries))
                .map_err(|e| format!("Cannot save the shared files: {e}"))?;
        }
        Ok(())
    }

    /// Stops sharing `path`: removes it from `sharedfiles.dat` if shared individually, or records a `-` exclusion when
    /// it lies inside a shared folder. Refuses files in an incoming folder. Returns false when the file is neither
    /// listed individually nor covered by a shared folder.
    pub fn remove_file(&mut self, path: &Path) -> Result<bool, String> {
        let file = shared_directory::absolute(path);
        let context = self.sharing_context();
        if context.is_in_incoming(&file) {
            return Err("Files in an incoming folder cannot be unshared".to_owned());
        }
        let list_path = self.config.join(SHARED_FILES);
        let mut entries = read_shared_file_entries(&list_path);
        let before_len = entries.len();
        entries.retain(|entry| {
            !(!entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file))
        });
        let removed_individual = entries.len() != before_len;
        let mut added_exclusion = false;
        if context.is_in_shared_folder(&file)
            && !entries
                .iter()
                .any(|entry| entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file))
        {
            entries.push(text_files::SharedFile { path: file.to_string_lossy().into_owned(), excluded: true });
            added_exclusion = true;
        }
        if removed_individual || added_exclusion {
            atomic_files::write(&list_path, &text_files::write_shared_files(&entries))
                .map_err(|e| format!("Cannot save the shared files: {e}"))?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Records a `-` exclusion for `path` (used when importing another client's exclusions). Refuses incoming folders
    /// and private paths; returns whether the exclusion list changed.
    pub fn add_excluded_file(&mut self, path: &Path) -> Result<bool, String> {
        let file = shared_directory::absolute(path);
        if self.is_private_file(&file) {
            return Err(format!("Refusing to reference the private path {}", file.display()));
        }
        if self.sharing_context().is_in_incoming(&file) {
            return Err("Files in an incoming folder cannot be excluded".to_owned());
        }
        let list_path = self.config.join(SHARED_FILES);
        let mut entries = read_shared_file_entries(&list_path);
        let before = entries.len();
        entries.retain(|entry| {
            !(!entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file))
        });
        let mut changed = entries.len() != before;
        if !entries
            .iter()
            .any(|entry| entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &file))
        {
            entries.push(text_files::SharedFile { path: file.to_string_lossy().into_owned(), excluded: true });
            changed = true;
        }
        if changed {
            atomic_files::write(&list_path, &text_files::write_shared_files(&entries))
                .map_err(|e| format!("Cannot save the shared files: {e}"))?;
        }
        Ok(changed)
    }

    // Drops `-` exclusions that are no longer inside any shared directory or tree.
    fn prune_orphan_exclusions(&self) -> io::Result<()> {
        let list_path = self.config.join(SHARED_FILES);
        if !list_path.exists() {
            return Ok(());
        }
        let context = self.sharing_context();
        let mut entries = read_shared_file_entries(&list_path);
        let before = entries.len();
        entries.retain(|entry| {
            !entry.excluded || context.is_in_shared_folder(&shared_directory::absolute(Path::new(&entry.path)))
        });
        if entries.len() != before {
            atomic_files::write(&list_path, &text_files::write_shared_files(&entries))?;
        }
        Ok(())
    }

    // Updates `sharedfiles.dat` when an individually shared file is renamed on disk.
    fn rename_listed_file(&self, old: &Path, new: &Path) {
        let list_path = self.config.join(SHARED_FILES);
        if !list_path.exists() {
            return;
        }
        let old_abs = shared_directory::absolute(old);
        let new_abs = shared_directory::absolute(new);
        let mut entries = read_shared_file_entries(&list_path);
        let mut changed = false;
        for entry in &mut entries {
            if !entry.excluded && same_path(&shared_directory::absolute(Path::new(&entry.path)), &old_abs) {
                entry.path = new_abs.to_string_lossy().into_owned();
                changed = true;
            }
        }
        if changed && let Err(e) = atomic_files::write(&list_path, &text_files::write_shared_files(&entries)) {
            tracing::warn!("Cannot update {} after rename: {e}", list_path.display());
        }
    }

    // Lists `dir` in the list `name`, or takes it out; true when that changed the list.
    fn change(&self, name: &str, dir: &Path, listed: bool) -> io::Result<bool> {
        let file = self.config.join(name);
        let mut folders = read_folders(&file);
        let changed = if listed {
            let missing = !folders.iter().any(|folder| folder == dir);
            if missing {
                folders.push(dir.to_path_buf());
            }
            missing
        } else {
            let before = folders.len();
            folders.retain(|folder| folder != dir);
            folders.len() != before
        };
        if changed {
            let lines: Vec<String> = folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect();
            atomic_files::write(&file, &text_files::write_lines(&lines))?;
        }
        Ok(changed)
    }

    /// Where a scan looks: the incoming folders, the shared ones, the trees and the individual files, with the private
    /// folders, per-file exclusions and excluded file patterns to leave out.
    pub fn places(&self) -> Places {
        Places {
            incoming: self.incoming.clone(),
            folders: self.directories(),
            trees: self.trees(),
            single_files: self.individual_files(),
            excluded_files: self.excluded_files(),
            private: self.private_folders(),
            exclude: self.exclude.clone(),
        }
    }

    /// Takes what a scan read: a new or changed file is shared at once when known, else to be hashed, and a file no
    /// longer there is unshared.
    pub fn scanned(&mut self, listing: Listing) -> Changes {
        let mut changes = Changes::default();
        if self.closed {
            return changes;
        }
        self.scanned = true;
        let mut seen = HashSet::new();
        for looked in listing.files {
            match looked {
                Looked::Found(found) => {
                    seen.insert(found.path.clone());
                    self.consider(found, &mut changes);
                }
                // A file locked meanwhile stays shared.
                Looked::Unreadable(path) => {
                    seen.insert(path);
                }
                Looked::Oversized(_) => {}
            }
        }
        let gone: Vec<PathBuf> = self.by_path.keys().filter(|path| !seen.contains(*path)).cloned().collect();
        for path in gone {
            self.unshare_path(&path, &mut changes);
        }
        changes
    }

    fn consider(&mut self, found: Found, changes: &mut Changes) {
        if self.by_path.get(&found.path).is_some_and(|shared| shared.size == found.size && shared.mtime == found.mtime)
        {
            return;
        }
        let mut missing_tree = false;
        if let Some(record) = self.known_record(&found.name, found.size, found.mtime) {
            let file = SharedFile {
                hash: record.file_hash,
                name: found.name.clone(),
                size: found.size,
                path: found.path.clone(),
                mtime: found.mtime,
                part_hashes: record.part_hashes.clone(),
                aich_hash: record.aich_hash(),
            };
            let has_tree = file.aich_hash.is_some_and(|aich| self.has_aich(&aich));
            self.share(file, None, changes);
            // Without its AICH tree, lost, dropped while the file was not shared or never built, it is hashed again.
            if has_tree {
                return;
            }
            missing_tree = true;
        }
        if self.hashing.insert(found.path.clone()) {
            if tracing::enabled!(tracing::Level::DEBUG) {
                self.log_hash_reason(&found, missing_tree);
            }
            changes.to_hash.push(found);
        }
    }

    fn log_hash_reason(&self, found: &Found, missing_tree: bool) {
        if missing_tree {
            tracing::debug!("Queuing {} for hashing: missing AICH tree", found.path.display());
            return;
        }
        let mut closest_mtime: Option<(u32, i64)> = None;
        let mut different_size: Option<u64> = None;
        for (name, size, known_mtime) in self.known.keys() {
            if *name != found.name {
                continue;
            }
            if *size == found.size {
                let delta = i64::from(found.mtime).saturating_sub(i64::from(*known_mtime));
                if closest_mtime.is_none_or(|(_, best)| delta.unsigned_abs() < best.unsigned_abs()) {
                    closest_mtime = Some((*known_mtime, delta));
                }
            } else if different_size.is_none() {
                different_size = Some(*size);
            }
        }
        if let Some((known_mtime, delta)) = closest_mtime {
            tracing::debug!(
                "Queuing {} for hashing: mtime changed by {delta:+} s (disk {}, known {known_mtime}, size {})",
                found.path.display(),
                found.mtime,
                found.size,
            );
        } else if let Some(known_size) = different_size {
            tracing::debug!(
                "Queuing {} for hashing: size changed (disk {}, known {known_size}, mtime {})",
                found.path.display(),
                found.size,
                found.mtime,
            );
        } else {
            tracing::debug!(
                "Queuing {} for hashing: not in known.met (size {}, mtime {})",
                found.path.display(),
                found.size,
                found.mtime,
            );
        }
    }

    /// Shares a finished download at once, its part hashes known. Its AICH hash comes with the tree that hashing it once
    /// more gives: the one of the link or of the sources is not proven to be the file's.
    pub fn finished(&mut self, path: &Path, download: Finished) -> Changes {
        let mut changes = Changes::default();
        let (Ok(metadata), Some(name)) = (fs::metadata(path), path.file_name().and_then(|name| name.to_str())) else {
            tracing::warn!("Cannot share {}", path.display());
            return changes;
        };
        if self.exclude.is_excluded(name) {
            tracing::debug!("Not sharing excluded finished download {}", path.display());
            return changes;
        }
        let file = SharedFile {
            hash: download.hash,
            name: name.to_owned(),
            size: download.size,
            path: path.to_path_buf(),
            mtime: mtime(&metadata),
            part_hashes: download.part_hashes.clone(),
            aich_hash: None,
        };
        let mtime = file.mtime;
        self.share(file, None, &mut changes);
        self.hash_finished(path, mtime, download, &mut changes);
        changes
    }

    // The download checked the parts, not the AICH blocks: hashing the file once more gives its tree, and with it the
    // recovery data other clients may ask for.
    fn hash_finished(&mut self, path: &Path, mtime: u32, download: Finished, changes: &mut Changes) {
        if !self.hashing.insert(path.to_path_buf()) {
            self.finishing.insert(path.to_path_buf(), download);
            return;
        }
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        changes.to_hash.push(Found { path: path.to_path_buf(), name, size: download.size, mtime });
        self.awaiting_tree.insert(path.to_path_buf(), download);
    }

    fn tree_of_finished(
        &mut self,
        found: Found,
        download: Finished,
        hashes: Result<FileHashes, String>,
        after: AfterHash,
    ) -> Changes {
        let mut changes = Changes::default();
        match &hashes {
            Err(_) if after == AfterHash::Missing => {
                // Renamed before it could be read: the copy shared now is hashed instead.
                if let Some(current) = self.files.get(&download.hash).cloned()
                    && current.path != found.path
                {
                    self.hash_finished(&current.path, current.mtime, download, &mut changes);
                }
                return changes;
            }
            Ok(hashes) if hashes.ed2k.file_hash() != download.hash => {
                tracing::warn!("{} changed since its download finished", found.path.display());
                return changes;
            }
            Ok(hashes)
                if download.aich_hash.is_some()
                    && hashes.aich.as_ref().map(AichTree::master_hash) != download.aich_hash =>
            {
                tracing::warn!("The AICH hash of the link of {} was wrong; the file's own is kept", found.name);
            }
            _ => {}
        }
        self.hashed_file(found, hashes, after, &mut changes);
        changes
    }

    /// Takes the hashes of a found file, or why it could not be hashed. A file that changed meanwhile is left for a
    /// scan once it rests, one gone is left out.
    pub fn hashed(&mut self, found: Found, hashes: Result<FileHashes, String>) -> Changes {
        let after = after_hash(&found.path);
        self.hashed_with(found, hashes, after)
    }

    /// As [`Self::hashed`], with the post-hash file metadata already read off the engine's task.
    pub fn hashed_with(&mut self, found: Found, hashes: Result<FileHashes, String>, after: AfterHash) -> Changes {
        self.hashing.remove(&found.path);
        let mut changes = Changes::default();
        if self.closed {
            return changes;
        }
        if let Some(download) = self.finishing.remove(&found.path) {
            // What the scan read may not be the whole download, nor still under this name: the file is read once more.
            if let Some(current) = self.files.get(&download.hash).cloned() {
                self.hash_finished(&current.path, current.mtime, download, &mut changes);
            }
            return changes;
        }
        if let Some(download) = self.awaiting_tree.remove(&found.path) {
            return self.tree_of_finished(found, download, hashes, after);
        }
        self.hashed_file(found, hashes, after, &mut changes);
        changes
    }

    fn hashed_file(
        &mut self,
        found: Found,
        hashes: Result<FileHashes, String>,
        after: AfterHash,
        changes: &mut Changes,
    ) {
        let hashes = match hashes {
            Ok(hashes) => hashes,
            Err(e) => {
                tracing::warn!("Cannot hash {}: {e}", found.path.display());
                return;
            }
        };
        let tree = hashes.aich.as_ref().map(|tree| known2_met::Entry {
            master_hash: tree.master_hash(),
            block_hashes: tree.block_hashes().to_vec(),
        });
        match after {
            AfterHash::Present { size, mtime }
                if size == found.size && size == hashes.ed2k.size() && mtime == found.mtime => {}
            AfterHash::Present { .. } => {
                // Written to while it was read: the hashes may be of neither content. A scan hashes it again once it
                // rests.
                tracing::debug!("{} changed while it was hashed", found.path.display());
                changes.rescan = true;
                return;
            }
            AfterHash::Missing => {
                // Renamed or gone while hashed: the copy shared now, if any, gets the AICH tree.
                if let Some(current) = self.files.get(&hashes.ed2k.file_hash()).cloned()
                    && current.size == hashes.ed2k.size()
                {
                    let master = tree.as_ref().map(|tree| tree.master_hash);
                    self.share(SharedFile { aich_hash: master, ..current }, tree, changes);
                }
                return;
            }
        }
        if self.exclude.is_excluded(&found.name) && !self.sharing_context().is_individual(&found.path) {
            tracing::debug!("Skipping excluded file {} after hashing", found.path.display());
            return;
        }
        let file = SharedFile {
            hash: hashes.ed2k.file_hash(),
            name: found.name,
            size: found.size,
            path: found.path,
            mtime: found.mtime,
            part_hashes: hashes.ed2k.part_hashes().to_vec(),
            aich_hash: tree.as_ref().map(|tree| tree.master_hash),
        };
        self.share(file, tree, changes);
    }

    /// A request of the shared file with `hash`, counted in its statistics.
    pub fn asked(&mut self, hash: &[u8; 16]) {
        self.counted(hash, 1, 0, 0);
    }

    /// An upload slot for the shared file with `hash`, counted in its statistics.
    pub fn accepted(&mut self, hash: &[u8; 16]) {
        self.counted(hash, 0, 1, 0);
    }

    /// Bytes of the shared file with `hash` that went out, counted in its statistics.
    pub fn sent(&mut self, hash: &[u8; 16], bytes: u64) {
        self.counted(hash, 0, 0, bytes);
    }

    /// Requests, slots and bytes of the shared file with `hash`, counted at once.
    pub fn counted(&mut self, hash: &[u8; 16], requests: u64, accepted: u64, bytes: u64) {
        let Some(file) = self.files.get(hash) else {
            return;
        };
        let record = self.known.get(&file.key());
        let counts = self.counts.entry(*hash).or_insert_with(|| record.map_or_else(Counts::default, Counts::before));
        counts.requests = counts.requests.saturating_add(requests);
        counts.accepted = counts.accepted.saturating_add(accepted);
        counts.transferred = counts.transferred.saturating_add(bytes);
    }

    /// What the shared file with `hash` was asked for and sent, in this run and in all; nothing for a file not shared.
    pub fn statistics(&self, hash: &[u8; 16]) -> Statistics {
        if let Some(counts) = self.counts.get(hash) {
            return counts.statistics();
        }
        self.record_of(hash).map(|record| Counts::before(record).statistics()).unwrap_or_default()
    }

    /// The upload priority of the file shared with `hash`: automatic unless one was chosen.
    pub fn priority(&self, hash: &[u8; 16]) -> UploadPriority {
        self.record_of(hash)
            .and_then(KnownFile::upload_priority)
            .map_or(UploadPriority::Auto, UploadPriority::of_code)
    }

    /// Sets the upload priority of a shared file, kept in `known.met`; false for a file not shared.
    pub fn set_priority(&mut self, hash: &[u8; 16], priority: UploadPriority) -> bool {
        let Some(file) = self.files.get(hash) else {
            return false;
        };
        let key = file.key();
        let mut record = self.known.get(&key).cloned().unwrap_or_else(|| file.record());
        set_int(&mut record, file_tag::ULPRIORITY, priority.code());
        self.insert_known(key, record);
        self.unsaved = true;
        true
    }

    /// What the file shared with `hash` holds; none while it was not read, by this version at least.
    pub fn contents(&self, hash: &[u8; 16]) -> Option<Contents> {
        let record = self.record_of(hash)?;
        let read = record.tags.iter().find_map(|tag| match tag {
            Tag::Int { name, value } if *name == contents_tag() => Some(*value),
            _ => None,
        })?;
        let verdict = VERDICTS.get(usize::try_from(read.checked_sub(CONTENTS_VERSION)?).ok()?)?;
        Some(Contents { verdict: *verdict, media: media_tags::read(&record.tags) })
    }

    /// Keeps in `known.met` what the file shared with `hash` holds; false for a file not shared.
    pub fn set_contents(&mut self, hash: &[u8; 16], contents: &Contents) -> bool {
        let Some(file) = self.files.get(hash) else {
            return false;
        };
        let key = file.key();
        let mut record = self.known.get(&key).cloned().unwrap_or_else(|| file.record());
        let code = VERDICTS.iter().position(|verdict| *verdict == contents.verdict).unwrap_or(0);
        let value = CONTENTS_VERSION.saturating_add(u64::try_from(code).unwrap_or(0));
        record.tags.retain(|tag| *tag.name() != contents_tag() && !media_tags::is_one(tag));
        record.tags.extend(media_tags::of(&contents.media));
        record.tags.push(Tag::Int { name: contents_tag(), value });
        self.insert_known(key, record);
        self.unsaved = true;
        true
    }

    fn record_of(&self, hash: &[u8; 16]) -> Option<&KnownFile> {
        self.files.get(hash).and_then(|file| self.known.get(&file.key()))
    }

    /// Renames a shared file in its folder; its hashes and priority stay known under the new name. None for a file not
    /// shared; the file as it was for an empty name or the same one.
    pub fn rename(&mut self, hash: &[u8; 16], new_name: &str) -> Result<Option<(SharedFile, Changes)>, RenameError> {
        let Some(file) = self.files.get(hash).cloned() else {
            return Ok(None);
        };
        let name = path_sanitizer::file_name(new_name);
        if new_name.trim().is_empty() || name == file.name {
            return Ok(Some((file, Changes::default())));
        }
        let individual = self.sharing_context().is_individual(&file.path);
        if name.starts_with('.') || is_skipped(&name) || (!individual && self.exclude.is_excluded(&name)) {
            return Err(RenameError::NeverShared(name));
        }
        let target = file.path.with_file_name(&name);
        move_file(&file.path, &target).map_err(RenameError::Failed)?;
        if individual {
            self.rename_listed_file(&file.path, &target);
        }
        let mtime = fs::metadata(&target).map_or(file.mtime, |metadata| mtime(&metadata));
        let renamed = SharedFile { path: target, name, mtime, ..file.clone() };
        let record = self.remove_known(&file.key());
        self.insert_known(renamed.key(), record.map_or_else(|| renamed.record(), |known| with_name(known, &renamed)));
        let mut changes = Changes::default();
        self.unshare_path(&file.path, &mut changes);
        self.share(renamed.clone(), None, &mut changes);
        self.unsaved = true;
        Ok(Some((renamed, changes)))
    }

    /// The files shared now or hashed before, by their hash.
    pub fn known_hashes(&self) -> HashSet<[u8; 16]> {
        self.files.keys().copied().chain(self.known.values().map(|known| known.file_hash)).collect()
    }

    pub fn files(&self) -> impl Iterator<Item = &SharedFile> {
        self.files.values()
    }

    /// Number of files waiting to be hashed or being hashed now.
    pub fn hashing_count(&self) -> usize {
        self.hashing.len()
    }

    pub fn get(&self, hash: &[u8; 16]) -> Option<&SharedFile> {
        self.files.get(hash)
    }

    fn share(&mut self, file: SharedFile, tree: Option<known2_met::Entry>, changes: &mut Changes) {
        if let Some(old) = self.by_path.insert(file.path.clone(), SharedPath::of(&file))
            && old.hash != file.hash
        {
            self.forget(&file.path, &old, changes);
        }
        let fresh = !self.files.contains_key(&file.hash);
        self.files.insert(file.hash, file.clone());
        let key = file.key();
        match self.known.get(&key) {
            None => {
                let record = self.take_older_date(&file).map_or_else(|| file.record(), |older| redated(older, &file));
                self.insert_known(key, record);
                self.unsaved = true;
            }
            Some(known) if file.aich_hash.is_some() && known.aich_hash() != file.aich_hash => {
                // A finished download comes with its AICH hash; its other tags stay.
                let record = with_aich(known.clone(), file.aich_hash);
                self.insert_known(key, record);
                self.unsaved = true;
            }
            Some(_) => {}
        }
        if let Some(tree) = tree {
            self.built.shift_remove(&tree.master_hash);
            let same_on_disk = self
                .aich_disk
                .get(&tree.master_hash)
                .is_some_and(|existing| usize::try_from(existing.count).ok() == Some(tree.block_hashes.len()));
            if !same_on_disk {
                if self.aich_disk.shift_remove(&tree.master_hash).is_some() {
                    self.trees_need_compact = true;
                }
                self.aich_pending.insert(tree.master_hash, Arc::new(tree));
                self.unsaved = true;
            }
        }
        if fresh {
            tracing::debug!("Sharing {}", file.path.display());
            changes.sharing.push(Sharing::Shared(file));
        }
    }

    fn unshare_path(&mut self, path: &Path, changes: &mut Changes) {
        if let Some(old) = self.by_path.shift_remove(path) {
            self.forget(path, &old, changes);
        }
    }

    // A path that went or changed: its content stays shared from another copy, if there is one.
    fn forget(&mut self, old_path: &Path, old: &SharedPath, changes: &mut Changes) {
        if !self.files.get(&old.hash).is_some_and(|current| current.path == old_path) {
            return;
        }
        if self.by_path.len() >= self.files.len()
            && let Some((other_path, other)) =
                self.by_path.iter().find(|(path, entry)| entry.hash == old.hash && path.as_path() != old_path)
            && let Some(current) = self.files.get_mut(&old.hash)
        {
            current.path = other_path.clone();
            current.name = other.name.clone();
            current.size = other.size;
            current.mtime = other.mtime;
            return;
        }
        if let Some(removed) = self.files.shift_remove(&old.hash) {
            tracing::debug!("No longer sharing {}", removed.path.display());
            changes.sharing.push(Sharing::Unshared(removed));
        }
    }

    // The record of a file by name, size and date. FAT keeps dates to 2 s and in local time, so a copy there or a
    // change of daylight saving time moves them by up to 2 s or by an hour: such a record is taken too, under the date
    // now.
    fn known_record(&mut self, name: &str, size: u64, mtime: u32) -> Option<KnownFile> {
        let key = (name.to_owned(), size, mtime);
        if let Some(exact) = self.known.get(&key) {
            return Some(exact.clone());
        }
        for hour in [0, HOUR, HOUR.saturating_neg()] {
            for slack in DATE_SLACK.saturating_neg()..=DATE_SLACK {
                let Some(near_mtime) =
                    i64::from(mtime).checked_add(hour.saturating_add(slack)).and_then(|near| u32::try_from(near).ok())
                else {
                    continue;
                };
                let near = (name.to_owned(), size, near_mtime);
                if near == key || !self.known.get(&near).is_some_and(|record| !self.is_in_use(&near, record)) {
                    continue;
                }
                let record = self.remove_known(&near)?;
                let moved = KnownFile { mtime, ..record };
                self.insert_known(key, moved.clone());
                self.unsaved = true;
                return Some(moved);
            }
        }
        None
    }

    // Whether a file shared now, elsewhere, is the one recorded under the key.
    fn is_in_use(&self, key: &Key, record: &KnownFile) -> bool {
        self.files.get(&record.file_hash).is_some_and(|shared| shared.key() == *key)
    }

    fn is_key_shared(&self, key: &Key, hash: &[u8; 16]) -> bool {
        if self.files.get(hash).is_some_and(|shared| shared.key() == *key) {
            return true;
        }
        self.by_path.len() > self.files.len()
            && self.by_path.values().any(|shared| shared.hash == *hash && shared.key() == *key)
    }

    // The record of the same name, size and content under another date: the file before it was touched, whose record
    // would otherwise stay for good. One that a copy shared now uses stays.
    fn take_older_date(&mut self, file: &SharedFile) -> Option<KnownFile> {
        let older = self.known_mtimes_by_hash.get(&file.hash)?.iter().copied().find_map(|old_mtime| {
            let key = (file.name.clone(), file.size, old_mtime);
            let matches = self.known.get(&key).is_some_and(|record| record.file_hash == file.hash);
            (matches && !self.is_key_shared(&key, &file.hash)).then_some(key)
        })?;
        self.remove_known(&older)
    }

    fn insert_known(&mut self, key: Key, record: KnownFile) {
        let hash = record.file_hash;
        let mtime = record.mtime;
        if let Some(previous) = self.known.insert(key, record) {
            self.untrack_known_mtime(&previous.file_hash, previous.mtime);
        }
        self.known_mtimes_by_hash.entry(hash).or_default().push(mtime);
    }

    fn remove_known(&mut self, key: &Key) -> Option<KnownFile> {
        let removed = self.known.shift_remove(key)?;
        self.untrack_known_mtime(&removed.file_hash, removed.mtime);
        Some(removed)
    }

    fn untrack_known_mtime(&mut self, hash: &[u8; 16], mtime: u32) {
        if let Some(mtimes) = self.known_mtimes_by_hash.get_mut(hash) {
            if let Some(pos) = mtimes.iter().position(|&m| m == mtime) {
                mtimes.swap_remove(pos);
            }
            if mtimes.is_empty() {
                self.known_mtimes_by_hash.remove(hash);
            }
        }
    }
}

// Where a record is known: its name, size and date. A record without them, or whose part hashes do not make its hash,
// is of no use.
fn usable_key(known: &KnownFile) -> Option<Key> {
    let (Some(name), Some(size)) = (known.name(), known.size()) else {
        return None;
    };
    known.is_consistent().then(|| (name.to_owned(), size, known.mtime))
}

// The record of a file whose date changed: its other tags, such as its priority, stay.
fn redated(older: KnownFile, file: &SharedFile) -> KnownFile {
    let moved =
        KnownFile { mtime: file.mtime, file_hash: file.hash, part_hashes: file.part_hashes.clone(), tags: older.tags };
    with_aich(moved, file.aich_hash)
}

fn with_aich(mut known: KnownFile, aich: Option<[u8; 20]>) -> KnownFile {
    let Some(aich) = aich else {
        return known;
    };
    known.tags.retain(|tag| *tag.name() != TagName::id(file_tag::AICH_HASH));
    known.tags.push(aich_tag(aich));
    known
}

// The record of a renamed file: its name and date change, and whether it holds what that tells is read again; its other
// tags stay.
fn with_name(mut known: KnownFile, file: &SharedFile) -> KnownFile {
    known.tags.retain(|tag| *tag.name() != TagName::id(file_tag::FILENAME) && *tag.name() != contents_tag());
    known.tags.push(Tag::String { name: TagName::id(file_tag::FILENAME), value: file.name.clone() });
    known.mtime = file.mtime;
    known
}

// The totals of all runs, as other clients keep them: the counts on 32 bits, the bytes on two.
fn with_totals(known: &mut KnownFile, statistics: &Statistics) {
    let low = u64::from(u32::MAX);
    set_int(known, file_tag::ATREQUESTED, statistics.total_requests.min(low));
    set_int(known, file_tag::ATACCEPTED, statistics.total_accepted.min(low));
    set_int(known, file_tag::ATTRANSFERRED, statistics.total_transferred & low);
    set_int(known, file_tag::ATTRANSFERREDHI, statistics.total_transferred >> 32);
}

// Our own tag, which other clients keep or skip: the version of what reads the files, more with each verdict.
fn contents_tag() -> TagName {
    TagName::of_bytes(b"njMule contents")
}

fn set_int(known: &mut KnownFile, id: u8, value: u64) {
    known.tags.retain(|tag| *tag.name() != TagName::id(id));
    known.tags.push(Tag::Int { name: TagName::id(id), value });
}

// Moves a file to a free name. A change of case only is made through another name: a system that ignores case does not
// see it as a move.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        if !same_file::is_same_file(from, to)? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} exists", to.display())));
        }
        let step = atomic_files::tmp_path(to);
        fs::rename(from, &step)?;
        return fs::rename(&step, to).inspect_err(|_| {
            let _ = fs::rename(&step, from);
        });
    }
    fs::rename(from, to)
}

fn aich_tag(aich: [u8; 20]) -> Tag {
    Tag::String { name: TagName::id(file_tag::AICH_HASH), value: data_encoding::BASE32_NOPAD.encode(&aich) }
}

/// Reads the shared folders and individual files off the engine's task: the files that may be shared, and the folders
/// watched for changes.
pub fn list(places: &Places) -> Listing {
    let incoming_folders: IndexSet<PathBuf> =
        places.incoming.iter().map(|dir| shared_directory::absolute(dir)).collect();
    let incoming_keys: HashSet<String> = incoming_folders.iter().map(|dir| path_key(dir)).collect();
    let mut shared_folders: IndexSet<PathBuf> =
        places.folders.iter().map(|dir| shared_directory::absolute(dir)).collect();
    for tree in &places.trees {
        walk(&shared_directory::absolute(tree), &places.private, &mut shared_folders);
    }
    let excluded_keys: HashSet<String> = places.excluded_files.iter().map(|file| path_key(file)).collect();
    let mut files = Vec::new();
    let mut read = IndexSet::new();
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();

    for folder in incoming_folders {
        scan_folder(&folder, &places.private, &places.exclude, None, &mut files, &mut seen, &mut read, &mut warnings);
    }
    for folder in shared_folders {
        if incoming_keys.contains(&path_key(&folder)) {
            continue;
        }
        scan_folder(
            &folder,
            &places.private,
            &places.exclude,
            Some(&excluded_keys),
            &mut files,
            &mut seen,
            &mut read,
            &mut warnings,
        );
    }
    for single in &places.single_files {
        let file = shared_directory::absolute(single);
        let key = path_key(&file);
        if seen.contains(&key) || excluded_keys.contains(&key) {
            continue;
        }
        if places.private.holds_file(&file) {
            let line = format!("Not sharing the private file {}", file.display());
            tracing::warn!("{line}");
            warnings.push(line);
            continue;
        }
        match look_individual(&file) {
            Ok(Some(item)) => {
                if let Looked::Oversized(path) = &item {
                    let line = format!("Skipped {}: larger than the eD2K size limit", path.display());
                    tracing::warn!("{line}");
                    warnings.push(line);
                }
                seen.insert(key);
                files.push(item);
                if let Some(parent) = file.parent().filter(|parent| parent.is_dir()) {
                    read.insert(parent.to_path_buf());
                }
            }
            Ok(None) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::debug!("Cannot look at {}: {e}", file.display());
                seen.insert(key);
                files.push(Looked::Unreadable(file.clone()));
                if let Some(parent) = file.parent().filter(|parent| parent.is_dir()) {
                    read.insert(parent.to_path_buf());
                }
            }
        }
    }
    Listing { files, folders: read.into_iter().collect(), warnings }
}

#[allow(clippy::too_many_arguments)]
fn scan_folder(
    folder: &Path,
    private: &Private,
    exclude: &ShareExcludeFilter,
    excluded_keys: Option<&HashSet<String>>,
    files: &mut Vec<Looked>,
    seen: &mut HashSet<String>,
    read: &mut IndexSet<PathBuf>,
    warnings: &mut Vec<String>,
) {
    if !folder.is_dir() {
        return;
    }
    if private.holds(folder) {
        let line = format!("Not sharing the private folder {}", folder.display());
        tracing::warn!("{line}");
        warnings.push(line);
        return;
    }
    match files_in_filtered(folder, exclude) {
        Ok(looked) => {
            for item in looked {
                let item_path = match &item {
                    Looked::Found(found) => &found.path,
                    Looked::Unreadable(path) | Looked::Oversized(path) => path,
                };
                let key = path_key(item_path);
                if excluded_keys.is_some_and(|keys| keys.contains(&key)) {
                    continue;
                }
                if let Looked::Oversized(path) = &item {
                    let line = format!("Skipped {}: larger than the eD2K size limit", path.display());
                    tracing::warn!("{line}");
                    warnings.push(line);
                }
                seen.insert(key);
                files.push(item);
            }
            read.insert(folder.to_path_buf());
        }
        Err(e) => {
            let line = format!("Cannot list the shared folder {}: {e}", folder.display());
            tracing::warn!("{line}");
            warnings.push(line);
        }
    }
}

// An individually shared file: a regular non-empty file below the size limit, leaving out system/temporary files.
// Explicit individual selections bypass the folder-wide exclusion patterns.
fn look_individual(path: &Path) -> io::Result<Option<Looked>> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    if is_skipped(name) {
        return Ok(None);
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Ok(None);
    }
    if metadata.len() > ed2k::MAX_FILE_SIZE {
        return Ok(Some(Looked::Oversized(path.to_path_buf())));
    }
    Ok(Some(Looked::Found(Found {
        path: path.to_path_buf(),
        name: name.to_owned(),
        size: metadata.len(),
        mtime: mtime(&metadata),
    })))
}

/// The files of `folder` that may be shared, looked at one by one, without going into its folders: a file gone
/// meanwhile is left out and the others are looked at still.
pub fn files_in(folder: &Path) -> io::Result<impl Iterator<Item = Looked> + use<>> {
    files_in_filtered(folder, &ShareExcludeFilter::default())
}

fn files_in_filtered(folder: &Path, exclude: &ShareExcludeFilter) -> io::Result<impl Iterator<Item = Looked> + use<>> {
    let exclude = exclude.clone();
    Ok(fs::read_dir(folder)?.filter_map(Result::ok).filter_map(move |entry| {
        let path = entry.path();
        match look(&path, &exclude) {
            Ok(looked) => looked,
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                tracing::debug!("Cannot look at {}: {e}", path.display());
                Some(Looked::Unreadable(path))
            }
        }
    }))
}

// A file that may be shared: a complete file of our own, neither empty, hidden, excluded nor one other programs keep.
fn look(path: &Path, exclude: &ShareExcludeFilter) -> io::Result<Option<Looked>> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    if is_skipped(name) || exclude.is_excluded(name) {
        return Ok(None);
    }
    // Looked at again, not as the folder was listed: a file gone meanwhile is seen gone.
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 || is_hidden(name, &metadata) {
        return Ok(None);
    }
    if metadata.len() > ed2k::MAX_FILE_SIZE {
        return Ok(Some(Looked::Oversized(path.to_path_buf())));
    }
    Ok(Some(Looked::Found(Found {
        path: path.to_path_buf(),
        name: name.to_owned(),
        size: metadata.len(),
        mtime: mtime(&metadata),
    })))
}

// The subfolders of a tree, without hidden or private ones, never through a link or a junction: so never out of the
// tree nor round in a loop. A folder that cannot be read leaves the rest of the tree alone.
fn walk(root: &Path, private: &Private, folders: &mut IndexSet<PathBuf>) {
    if !root.is_dir() {
        return;
    }
    let walker = WalkDir::new(root).max_depth(MAX_TREE_DEPTH).into_iter().filter_entry(|entry| {
        entry.depth() == 0
            || (entry.file_type().is_dir()
                && !entry.metadata().is_ok_and(|metadata| is_hidden(&entry.file_name().to_string_lossy(), &metadata))
                && !private.holds(entry.path()))
    });
    for entry in walker.filter_map(Result::ok) {
        folders.insert(entry.into_path());
        if folders.len() >= MAX_TREE_DIRS {
            return;
        }
    }
}

// A dot file, and on Windows one marked hidden too.
fn is_hidden(name: &str, metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        if metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0 {
            return true;
        }
    }
    #[cfg(not(windows))]
    let _ = metadata;
    name.starts_with('.')
}

/// Whether `name` is an OS metadata, lock, backup or temporary file that njMule never shares.
pub fn is_skipped(name: &str) -> bool {
    let lower = name.to_lowercase();
    SKIPPED.contains(&lower.as_str())
        || SKIPPED_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
        || SKIPPED_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

fn mtime(metadata: &fs::Metadata) -> u32 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| u32::try_from(since.as_secs()).ok())
        .unwrap_or(0)
}

/// Hashes a found file off the engine's task and reads its post-hash metadata on the same thread.
pub fn hash_checked(found: &Found) -> (Result<FileHashes, String>, AfterHash) {
    let hashes = hash(found).map_err(|e| e.to_string());
    let after = after_hash(&found.path);
    (hashes, after)
}

/// As [`hash_checked`], throttling disk reads through `limiter` and cancelling promptly on `stop`.
pub fn hash_checked_with(
    found: &Found,
    limiter: &mut DiskLoadLimiter,
    stop: &StopSignal,
) -> (Result<FileHashes, String>, AfterHash) {
    let hashes = hash_with(found, limiter, stop).map_err(|e| e.to_string());
    let after = after_hash(&found.path);
    (hashes, after)
}

fn after_hash(path: &Path) -> AfterHash {
    match fs::symlink_metadata(path) {
        Ok(now) => AfterHash::Present { size: now.len(), mtime: mtime(&now) },
        Err(_) => AfterHash::Missing,
    }
}

/// Hashes a found file, off the engine's task. A file another program holds or locks, such as one it is still writing
/// on Windows, is tried again for a few seconds before it is left for the next scan; one we may not read is not.
pub fn hash(found: &Found) -> io::Result<FileHashes> {
    let mut attempt = 1;
    loop {
        match file_hasher::hash_file(&found.path) {
            Err(e)
                if attempt < HASH_ATTEMPTS
                    && !matches!(
                        e.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::PermissionDenied
                            | io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::Interrupted
                    ) =>
            {
                tracing::debug!("Cannot read {} yet: {e}", found.path.display());
                attempt = attempt.saturating_add(1);
                std::thread::sleep(HASH_RETRY_DELAY);
            }
            hashed => return hashed,
        }
    }
}

fn hash_with(found: &Found, limiter: &mut DiskLoadLimiter, stop: &StopSignal) -> io::Result<FileHashes> {
    let mut attempt = 1;
    loop {
        match file_hasher::hash_file_with(&found.path, limiter) {
            Err(e)
                if attempt < HASH_ATTEMPTS
                    && !matches!(
                        e.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::PermissionDenied
                            | io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::Interrupted
                    ) =>
            {
                tracing::debug!("Cannot read {} yet: {e}", found.path.display());
                attempt = attempt.saturating_add(1);
                if stop.wait(HASH_RETRY_DELAY) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "hashing cancelled"));
                }
            }
            hashed => return hashed,
        }
    }
}
