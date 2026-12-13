// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Upload queue waiting times persisted across restarts and brief peer disconnections in a dedicated file, leaving
//! `clients.met` in the standard format. Entries expire after [`TTL`] and never grow while a peer is away; peers
//! verified with secure identification carry their wait across IP changes, while unsecured peers are bound to their IP.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use indexmap::IndexMap;

use crate::persist::atomic_files;
use crate::protocol::io::{DecodeError, EncodeError, PacketReader, PacketWriter};
use crate::upload::credits::Clock;
use crate::util::ipv6;

pub const FILE_NAME: &str = "upload_wait_times.dat";

/// Saved waiting times older than this are discarded.
pub const TTL: Duration = Duration::from_secs(12 * 3600);
/// Upper bound on the accumulated waiting time kept for one peer.
pub const MAX_WAITED: Duration = Duration::from_secs(24 * 3600);

const MIN_WAITED_SECS: u32 = 1;
const MAX_CLOCK_AHEAD_SECS: u64 = 3600;
const MIN_CAPACITY: usize = 5_000;
const MAX_RECORDS: usize = 100_000;

const MAGIC: [u8; 4] = *b"NJWT";
const VERSION: u8 = 1;
const MIN_RECORD_BYTES: usize = 16 + 4 + 8 + 1;
const IP_NONE: u8 = 0;
const IP_V4: u8 = 4;
const IP_V6: u8 = 6;

/// One peer's saved queue waiting time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedWait {
    pub waited_secs: u32,
    pub saved_at: u64,
    /// Address required when the peer was not cryptographically verified; none when secure identification verified it.
    pub bound_ip: Option<IpAddr>,
}

/// Snapshot of `upload_wait_times.dat` ready to be written (or removed when empty) off the engine's task.
#[derive(Debug)]
pub struct WaitTimesSnapshot {
    file: PathBuf,
    entries: Vec<([u8; 16], SavedWait)>,
}

impl WaitTimesSnapshot {
    pub fn write(self) -> io::Result<()> {
        if self.entries.is_empty() {
            atomic_files::delete(&self.file)?;
            atomic_files::delete(&atomic_files::bak_path(&self.file))?;
            return Ok(());
        }
        let data = encode(&self.entries).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        atomic_files::write(&self.file, &data)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }
}

/// In-memory and on-disk store of saved upload queue waiting times.
pub struct WaitTimes {
    file: Option<PathBuf>,
    clock: Clock,
    entries: IndexMap<[u8; 16], SavedWait>,
    dirty: bool,
}

impl WaitTimes {
    /// Store that stays in memory only, without touching disk.
    pub fn in_memory(clock: Clock) -> Self {
        Self { file: None, clock, entries: IndexMap::new(), dirty: false }
    }

    /// Reads `upload_wait_times.dat` from `config_dir`, discarding expired entries; an unreadable file starts empty.
    pub fn load(config_dir: &Path, clock: Clock) -> Self {
        let file = config_dir.join(FILE_NAME);
        let mut store = Self { file: Some(file.clone()), clock, entries: IndexMap::new(), dirty: false };
        let now = store.now();
        let read =
            atomic_files::read(&file, |data| decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)));
        match read {
            Ok(loaded) => {
                for (user_hash, entry) in loaded {
                    if !is_expired(&entry, now) && entry.waited_secs >= MIN_WAITED_SECS {
                        store.entries.insert(user_hash, clamp_entry(entry));
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("Cannot read {}, saved upload queue wait times start empty: {e}", file.display()),
        }
        store
    }

    /// Empty store backed by `config_dir`, ready to clear or overwrite any existing file when disabled or saved.
    pub fn empty_at(config_dir: &Path, clock: Clock) -> Self {
        Self { file: Some(config_dir.join(FILE_NAME)), clock, entries: IndexMap::new(), dirty: false }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Records `waited` for `user_hash`, dated `age_since_ask` before now so offline time never extends the TTL.
    pub fn record(
        &mut self,
        user_hash: [u8; 16],
        waited: Duration,
        age_since_ask: Duration,
        bound_ip: Option<IpAddr>,
        capacity: usize,
    ) {
        let waited_secs = waited_seconds(waited);
        if waited_secs < MIN_WAITED_SECS {
            return;
        }
        let now = self.now();
        let saved_at = now.saturating_sub(age_since_ask.as_secs());
        let entry = SavedWait { waited_secs, saved_at, bound_ip };
        if is_expired(&entry, now) {
            return;
        }
        self.entries.insert(user_hash, entry);
        self.prune(now, capacity);
        self.dirty = true;
    }

    /// Consumes and returns a peer's non-expired saved wait time when its identity matches how the entry was saved.
    /// Entries whose identity check fails are left untouched for the legitimate peer.
    pub fn take(&mut self, user_hash: &[u8; 16], ip: IpAddr, identified: bool) -> Option<Duration> {
        let entry = *self.entries.get(user_hash)?;
        let now = self.now();
        if is_expired(&entry, now) {
            self.entries.shift_remove(user_hash);
            self.dirty = true;
            return None;
        }
        let allowed = match entry.bound_ip {
            None => identified,
            Some(saved_ip) => saved_ip == ip,
        };
        if !allowed {
            return None;
        }
        self.entries.shift_remove(user_hash);
        self.dirty = true;
        Some(Duration::from_secs(u64::from(entry.waited_secs)).min(MAX_WAITED))
    }

    /// Drops any saved wait time for `user_hash`, e.g. once it receives an upload slot or is banned.
    pub fn remove(&mut self, user_hash: &[u8; 16]) {
        if self.entries.shift_remove(user_hash).is_some() {
            self.dirty = true;
        }
    }

    /// Drops IP-bound saved wait times belonging to `network` (the IPv4 address or IPv6 /64).
    pub fn remove_ip(&mut self, network: IpAddr) {
        let before = self.entries.len();
        self.entries.retain(|_, entry| entry.bound_ip.is_none_or(|ip| ipv6::network(ip) != network));
        if self.entries.len() != before {
            self.dirty = true;
        }
    }

    /// Clears all in-memory entries and marks the store dirty so the next snapshot removes the file on disk.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.dirty = true;
    }

    /// Marks the store dirty again when a deferred background write failed.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Builds a snapshot merging non-expired stored entries with `active` waiting peers, returning `None` when the
    /// store is in-memory only or nothing changed since the last snapshot.
    pub fn take_snapshot(
        &mut self,
        active: &[([u8; 16], Duration, Option<IpAddr>)],
        capacity: usize,
        force: bool,
    ) -> Option<WaitTimesSnapshot> {
        let file = self.file.clone()?;
        let now = self.now();
        self.prune_expired(now);
        if !force && !self.dirty && active.is_empty() {
            return None;
        }
        let mut merged: IndexMap<[u8; 16], SavedWait> = self.entries.clone();
        for &(user_hash, waited, bound_ip) in active {
            let waited_secs = waited_seconds(waited);
            if waited_secs >= MIN_WAITED_SECS {
                merged.insert(user_hash, SavedWait { waited_secs, saved_at: now, bound_ip });
            }
        }
        let entries = cap_entries(merged, capacity);
        self.dirty = false;
        Some(WaitTimesSnapshot { file, entries })
    }

    /// Writes `upload_wait_times.dat` synchronously, logging on failure and keeping the dirty flag set.
    pub fn save_with(&mut self, active: &[([u8; 16], Duration, Option<IpAddr>)], capacity: usize, force: bool) {
        let Some(snapshot) = self.take_snapshot(active, capacity, force) else {
            return;
        };
        let path = snapshot.file().to_path_buf();
        if let Err(e) = snapshot.write() {
            self.dirty = true;
            tracing::warn!("Cannot save {}: {e}", path.display());
        }
    }

    fn prune(&mut self, now: u64, capacity: usize) {
        self.prune_expired(now);
        let limit = effective_capacity(capacity);
        if self.entries.len() > limit {
            let kept = cap_entries(std::mem::take(&mut self.entries), limit);
            self.entries = kept.into_iter().collect();
        }
    }

    fn prune_expired(&mut self, now: u64) {
        let before = self.entries.len();
        self.entries.retain(|_, entry| !is_expired(entry, now));
        if self.entries.len() != before {
            self.dirty = true;
        }
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }
}

pub fn encode(entries: &[([u8; 16], SavedWait)]) -> Result<Vec<u8>, EncodeError> {
    let mut out = PacketWriter::new();
    out.bytes(&MAGIC).u8(VERSION).count32(entries.len())?;
    for &(user_hash, entry) in entries {
        let entry = clamp_entry(entry);
        out.hash16(&user_hash).u32(entry.waited_secs).u64(entry.saved_at);
        match entry.bound_ip {
            None => {
                out.u8(IP_NONE);
            }
            Some(IpAddr::V4(v4)) => {
                out.u8(IP_V4).bytes(&v4.octets());
            }
            Some(IpAddr::V6(v6)) => {
                out.u8(IP_V6).bytes(&v6.octets());
            }
        }
    }
    Ok(out.into_byte_array())
}

pub fn decode(data: &[u8]) -> Result<Vec<([u8; 16], SavedWait)>, DecodeError> {
    let mut input = PacketReader::of(data);
    let magic = input.bytes(MAGIC.len())?;
    if magic != MAGIC {
        return Err(DecodeError::new("upload_wait_times.dat: unknown header"));
    }
    let version = input.u8()?;
    if version != VERSION {
        return Err(DecodeError::new(format!("upload_wait_times.dat: unsupported version {version}")));
    }
    let declared = input.u32()?;
    let count = input.count(u64::from(declared), MIN_RECORD_BYTES, MAX_RECORDS)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let user_hash = input.hash16()?;
        let waited_secs = input.u32()?;
        let saved_at = input.u64()?;
        let bound_ip = match input.u8()? {
            IP_NONE => None,
            IP_V4 => {
                let raw = input.bytes(4)?;
                let octets: [u8; 4] = raw.try_into().map_err(|_| DecodeError::new("truncated IPv4 address"))?;
                Some(IpAddr::V4(Ipv4Addr::from(octets)))
            }
            IP_V6 => {
                let raw = input.bytes(16)?;
                let octets: [u8; 16] = raw.try_into().map_err(|_| DecodeError::new("truncated IPv6 address"))?;
                Some(IpAddr::V6(Ipv6Addr::from(octets)))
            }
            other => return Err(DecodeError::new(format!("upload_wait_times.dat: invalid address tag {other}"))),
        };
        out.push((user_hash, clamp_entry(SavedWait { waited_secs, saved_at, bound_ip })));
    }
    input.expect_end()?;
    Ok(out)
}

fn waited_seconds(waited: Duration) -> u32 {
    u32::try_from(waited.min(MAX_WAITED).as_secs()).unwrap_or(u32::MAX)
}

fn clamp_entry(entry: SavedWait) -> SavedWait {
    let max_secs = u32::try_from(MAX_WAITED.as_secs()).unwrap_or(u32::MAX);
    SavedWait { waited_secs: entry.waited_secs.min(max_secs), ..entry }
}

fn is_expired(entry: &SavedWait, now: u64) -> bool {
    if entry.saved_at > now.saturating_add(MAX_CLOCK_AHEAD_SECS) {
        return true;
    }
    now.saturating_sub(entry.saved_at) >= TTL.as_secs()
}

fn effective_capacity(capacity: usize) -> usize {
    capacity.clamp(MIN_CAPACITY, MAX_RECORDS)
}

fn cap_entries(entries: IndexMap<[u8; 16], SavedWait>, capacity: usize) -> Vec<([u8; 16], SavedWait)> {
    let limit = effective_capacity(capacity);
    let mut list: Vec<([u8; 16], SavedWait)> = entries.into_iter().collect();
    if list.len() > limit {
        list.sort_by(|a, b| b.1.saved_at.cmp(&a.1.saved_at).then_with(|| b.1.waited_secs.cmp(&a.1.waited_secs)));
        list.truncate(limit);
    }
    list
}
