// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded, pure-Rust index of previously seen eD2K file hashes and their observed names, fronted
//! by a 512 KiB in-memory Bloom filter for O(1) negative lookups without disk I/O.

use std::collections::HashSet;
use std::io::{self, Cursor, Read};
use std::path::Path;

use indexmap::IndexMap;

use crate::persist::atomic_files;
use crate::search::fake_file_detector;

/// Binary file persisted inside the configuration folder.
pub const FILE_NAME: &str = "seen_files.dat";
/// Maximum distinct hashes kept in the index.
pub const MAX_ENTRIES: usize = 200_000;
/// Maximum distinct names stored per hash.
pub const MAX_NAMES_PER_HASH: usize = 8;
/// Retention window before an unseen entry expires (180 days).
pub const TTL_SECS: u64 = 180 * 24 * 3600;
/// Size of the in-memory Bloom filter in bytes (512 KiB = 4,194,304 bits).
pub const BLOOM_BYTES: usize = 512 * 1024;

// A search's first results may be recorded a little before its start is noted.
const SAME_SEARCH_SECS: u64 = 5;

const MAGIC: &[u8; 4] = b"NJSE";
const VERSION: u8 = 1;
const MAX_NAME_LEN: usize = 512;

/// Record of a previously seen file hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenEntry {
    pub first_seen: u64,
    pub last_seen: u64,
    pub size: u64,
    pub names: Vec<String>,
}

/// Pure-Rust bounded index of seen file hashes with an O(1) in-memory Bloom filter.
pub struct SeenFileIndex {
    entries: IndexMap<[u8; 16], SeenEntry>,
    bloom: Vec<u8>,
    max_entries: usize,
    dirty: bool,
}

impl Default for SeenFileIndex {
    fn default() -> Self {
        Self::with_capacity(MAX_ENTRIES)
    }
}

impl SeenFileIndex {
    /// Creates an empty index with a custom entry cap (used in tests).
    pub fn with_capacity(max_entries: usize) -> Self {
        Self { entries: IndexMap::new(), bloom: vec![0u8; BLOOM_BYTES], max_entries: max_entries.max(1), dirty: false }
    }

    /// Loads the binary index from `path`, dropping entries older than [`TTL_SECS`].
    pub fn load(path: &Path, now_unix: u64) -> Self {
        atomic_files::read(path, |bytes| {
            Self::decode(bytes, now_unix, MAX_ENTRIES)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid seen_files.dat"))
        })
        .unwrap_or_default()
    }

    /// Atomically persists the index to `path` when modified since last save.
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let encoded = self.encode();
        atomic_files::write(path, &encoded)?;
        self.dirty = false;
        Ok(())
    }

    /// The bytes to write to the index's file when it changed since they were last taken or saved.
    pub fn take_unsaved(&mut self) -> Option<Vec<u8>> {
        std::mem::take(&mut self.dirty).then(|| self.encode())
    }

    /// The bytes last taken could not be written: they are to be saved again.
    pub fn not_saved(&mut self) {
        self.dirty = true;
    }

    /// Number of stored file hashes.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// O(1) Bloom-filter check: returns `false` when `hash` is guaranteed never seen.
    pub fn may_contain(&self, hash: &[u8; 16]) -> bool {
        bloom_contains(&self.bloom, hash)
    }

    /// Looks up a previously seen entry, short-circuiting through the Bloom filter first.
    pub fn get(&self, hash: &[u8; 16]) -> Option<&SeenEntry> {
        if !self.may_contain(hash) {
            return None;
        }
        self.entries.get(hash)
    }

    /// Whether `hash` was seen before `since`, and not only by what started then.
    pub fn seen_before(&self, hash: &[u8; 16], since: u64) -> bool {
        self.get(hash).is_some_and(|entry| entry.first_seen.saturating_add(SAME_SEARCH_SECS) < since)
    }

    /// Records an observation of `hash` under `name` and `size` at `now_unix`.
    pub fn record(&mut self, hash: [u8; 16], name: &str, size: u64, now_unix: u64) {
        let clean_name = truncate_utf8(name.trim(), MAX_NAME_LEN);
        if let Some(entry) = self.entries.get_mut(&hash) {
            entry.last_seen = now_unix.max(entry.last_seen);
            if entry.size == 0 && size > 0 {
                entry.size = size;
            }
            if !clean_name.is_empty()
                && entry.names.len() < MAX_NAMES_PER_HASH
                && !entry.names.iter().any(|existing| existing.eq_ignore_ascii_case(&clean_name))
            {
                entry.names.push(clean_name);
            }
            self.dirty = true;
            return;
        }

        let names = if clean_name.is_empty() { Vec::new() } else { vec![clean_name] };
        self.entries.insert(hash, SeenEntry { first_seen: now_unix, last_seen: now_unix, size, names });
        bloom_insert(&mut self.bloom, &hash);
        if self.entries.len() > self.max_entries {
            self.forget_the_oldest();
        }
        self.dirty = true;
    }

    // Some at once, as the whole index is gone through for it.
    fn forget_the_oldest(&mut self) {
        let spare = self.max_entries.checked_div(20).unwrap_or(0);
        let kept = self.max_entries.saturating_sub(spare);
        let gone = self.entries.len().saturating_sub(kept);
        let mut ages: Vec<(u64, [u8; 16])> =
            self.entries.iter().map(|(hash, entry)| (entry.last_seen, *hash)).collect();
        if gone == 0 || gone > ages.len() {
            return;
        }
        let (oldest, last, _) = ages.select_nth_unstable(gone.saturating_sub(1));
        let forgotten: HashSet<[u8; 16]> = oldest.iter().chain([&*last]).map(|(_, hash)| *hash).collect();
        self.entries.retain(|hash, _| !forgotten.contains(hash));
        self.rebuild_bloom();
    }

    /// Counts how many previously recorded names for `hash` conflict semantically with `current_name`.
    pub fn conflicting_names_count(&self, hash: &[u8; 16], current_name: &str) -> usize {
        let Some(entry) = self.get(hash) else {
            return 0;
        };
        entry
            .names
            .iter()
            .filter(|prev| {
                !prev.eq_ignore_ascii_case(current_name) && fake_file_detector::names_conflict(prev, current_name)
            })
            .count()
    }

    /// Removes entries not seen for at least [`TTL_SECS`] and rebuilds the Bloom filter if any dropped.
    pub fn prune(&mut self, now_unix: u64) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, entry| now_unix.saturating_sub(entry.last_seen) < TTL_SECS);
        let removed = before.saturating_sub(self.entries.len());
        if removed > 0 {
            self.rebuild_bloom();
            self.dirty = true;
        }
        removed
    }

    /// Encodes the index to its compact binary format.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9usize.saturating_add(self.entries.len().saturating_mul(64)));
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        let count = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&count.to_le_bytes());
        for (hash, entry) in &self.entries {
            out.extend_from_slice(hash);
            out.extend_from_slice(&entry.first_seen.to_le_bytes());
            out.extend_from_slice(&entry.last_seen.to_le_bytes());
            out.extend_from_slice(&entry.size.to_le_bytes());
            let name_count = u8::try_from(entry.names.len().min(MAX_NAMES_PER_HASH)).unwrap_or(0);
            out.push(name_count);
            for name in entry.names.iter().take(usize::from(name_count)) {
                let bytes = name.as_bytes();
                let len = u16::try_from(bytes.len().min(MAX_NAME_LEN)).unwrap_or(0);
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(bytes.get(..usize::from(len)).unwrap_or_default());
            }
        }
        out
    }

    /// Decodes a binary index payload, filtering expired entries and capping at `max_entries`.
    pub fn decode(bytes: &[u8], now_unix: u64, max_entries: usize) -> Option<Self> {
        let mut cursor = Cursor::new(bytes);
        let mut magic = [0u8; 4];
        cursor.read_exact(&mut magic).ok()?;
        if &magic != MAGIC {
            return None;
        }
        let version = read_u8(&mut cursor)?;
        if version != VERSION {
            return None;
        }
        let count = usize::try_from(read_u32(&mut cursor)?).ok()?;
        let mut index = Self::with_capacity(max_entries);
        for _ in 0..count.min(MAX_ENTRIES) {
            let mut hash = [0u8; 16];
            cursor.read_exact(&mut hash).ok()?;
            let first_seen = read_u64(&mut cursor)?;
            let last_seen = read_u64(&mut cursor)?;
            let size = read_u64(&mut cursor)?;
            let name_count = usize::from(read_u8(&mut cursor)?);
            let mut names = Vec::with_capacity(name_count.min(MAX_NAMES_PER_HASH));
            for _ in 0..name_count {
                let len = usize::from(read_u16(&mut cursor)?);
                if len > MAX_NAME_LEN {
                    return None;
                }
                let mut buf = vec![0u8; len];
                cursor.read_exact(&mut buf).ok()?;
                if names.len() < MAX_NAMES_PER_HASH
                    && let Ok(name) = String::from_utf8(buf)
                {
                    names.push(name);
                }
            }
            if now_unix.saturating_sub(last_seen) < TTL_SECS {
                index.entries.insert(hash, SeenEntry { first_seen, last_seen, size, names });
            }
        }
        if index.entries.len() > index.max_entries {
            index.forget_the_oldest();
        }
        index.rebuild_bloom();
        index.dirty = false;
        Some(index)
    }

    fn rebuild_bloom(&mut self) {
        self.bloom.fill(0);
        for hash in self.entries.keys() {
            bloom_insert(&mut self.bloom, hash);
        }
    }
}

fn bloom_indices(hash: &[u8; 16]) -> [usize; 3] {
    let bits = BLOOM_BYTES.saturating_mul(8);
    let h1 = u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]);
    let h2 = u32::from_le_bytes([hash[4], hash[5], hash[6], hash[7]]);
    let h3 = u32::from_le_bytes([hash[8], hash[9], hash[10], hash[11]]);
    let idx = |v: u32| usize::try_from(v).unwrap_or(0).checked_rem(bits).unwrap_or(0);
    [idx(h1), idx(h2), idx(h3)]
}

fn bloom_insert(bloom: &mut [u8], hash: &[u8; 16]) {
    for bit in bloom_indices(hash) {
        let byte_idx = bit >> 3;
        let mask = 1u8 << (bit & 7);
        if let Some(slot) = bloom.get_mut(byte_idx) {
            *slot |= mask;
        }
    }
}

fn bloom_contains(bloom: &[u8], hash: &[u8; 16]) -> bool {
    bloom_indices(hash).into_iter().all(|bit| {
        let byte_idx = bit >> 3;
        let mask = 1u8 << (bit & 7);
        bloom.get(byte_idx).is_some_and(|&slot| (slot & mask) != 0)
    })
}

fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    let mut b = [0u8; 1];
    cursor.read_exact(&mut b).ok()?;
    Some(b[0])
}

fn read_u16(cursor: &mut Cursor<&[u8]>) -> Option<u16> {
    let mut b = [0u8; 2];
    cursor.read_exact(&mut b).ok()?;
    Some(u16::from_le_bytes(b))
}

fn read_u32(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    let mut b = [0u8; 4];
    cursor.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

fn read_u64(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    let mut b = [0u8; 8];
    cursor.read_exact(&mut b).ok()?;
    Some(u64::from_le_bytes(b))
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    s.get(..end).unwrap_or_default().to_owned()
}
