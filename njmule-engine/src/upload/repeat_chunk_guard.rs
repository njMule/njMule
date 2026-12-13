// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded LRU tracker of how many times each full eD2K part was delivered to a peer for a file within a rolling
//! window. A part counts only once every byte of it has been handed to the socket, so cut-short slots and retried
//! blocks do not trigger false positives.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use rangemap::RangeSet;

use crate::files::hash::ed2k;

/// Maximum `(user_hash, file_hash)` pairs remembered simultaneously.
pub const MAX_ENTRIES: usize = 500;
/// Full deliveries of one part allowed within [`WINDOW`] (one normal download plus one repair).
pub const MAX_DELIVERIES: u32 = 2;
/// Maximum in-progress parts tracked per `(user_hash, file_hash)` pair.
pub const MAX_PARTIAL_PARTS: usize = 16;
/// Deliveries older than this are forgotten.
pub const WINDOW: Duration = Duration::from_secs(12 * 60 * 60);
/// Minimum interval between full prune sweeps.
pub const PRUNE_INTERVAL: Duration = Duration::from_secs(30 * 60);

const MAX_STAMPS: usize = MAX_DELIVERIES as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    user_hash: [u8; 16],
    file_hash: [u8; 16],
}

#[derive(Debug)]
struct Partial {
    part: usize,
    first: Instant,
    covered: RangeSet<u32>,
}

#[derive(Debug, Default)]
struct Entry {
    delivered: Vec<[Option<Instant>; MAX_STAMPS]>,
    partial: VecDeque<Partial>,
}

/// Counts full part deliveries per `(user_hash, file_hash)` pair within [`WINDOW`].
#[derive(Debug, Default)]
pub struct RepeatChunkGuard {
    last_prune: Option<Instant>,
    // Ordered least-recently-used (index 0) to most-recently-used (end).
    entries: IndexMap<Key, Entry>,
}

impl RepeatChunkGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that payload range `[start, end)` of `file_hash` (`file_size` bytes) was sent to `user_hash`.
    pub fn note_sent(
        &mut self,
        user_hash: [u8; 16],
        file_hash: [u8; 16],
        file_size: u64,
        mut start: u64,
        end: u64,
        now: Instant,
    ) {
        if start >= end || end > file_size {
            return;
        }
        let entry = self.touch(Key { user_hash, file_hash });
        while start < end {
            let part = start.checked_div(ed2k::PARTSIZE).unwrap_or(0);
            let part_start = part.saturating_mul(ed2k::PARTSIZE);
            let part_end = part_start.saturating_add(ed2k::PARTSIZE).min(file_size);
            let piece_end = end.min(part_end);
            if let (Ok(part_index), Ok(part_len), Ok(rel_start), Ok(rel_end)) = (
                usize::try_from(part),
                u32::try_from(part_end.saturating_sub(part_start)),
                u32::try_from(start.saturating_sub(part_start)),
                u32::try_from(piece_end.saturating_sub(part_start)),
            ) {
                add_piece(entry, part_index, part_len, rel_start, rel_end, now);
            }
            start = piece_end;
        }
    }

    /// How many full deliveries of the part holding `offset` went to `user_hash` within [`WINDOW`].
    pub fn deliveries(&self, user_hash: &[u8; 16], file_hash: &[u8; 16], offset: u64, now: Instant) -> u32 {
        let Some(stamps) = self.stamps(user_hash, file_hash, offset) else {
            return 0;
        };
        let count = stamps.iter().filter(|&&stamp| is_recent(stamp, now)).count();
        u32::try_from(count).unwrap_or(MAX_DELIVERIES)
    }

    /// Whether any part overlapped by `[start, end)` has already been delivered at least [`MAX_DELIVERIES`] times
    /// within [`WINDOW`].
    pub fn has_exceeded(&self, user_hash: &[u8; 16], file_hash: &[u8; 16], start: u64, end: u64, now: Instant) -> bool {
        if start >= end {
            return false;
        }
        let mut cursor = start;
        while cursor < end {
            if self.deliveries(user_hash, file_hash, cursor, now) >= MAX_DELIVERIES {
                return true;
            }
            let part = cursor.checked_div(ed2k::PARTSIZE).unwrap_or(0);
            let next_part_start = part.saturating_add(1).saturating_mul(ed2k::PARTSIZE);
            if next_part_start <= cursor {
                break;
            }
            cursor = next_part_start;
        }
        false
    }

    /// Timestamp of the latest full delivery of the part holding `offset` within [`WINDOW`], if any.
    pub fn last_delivery(
        &self,
        user_hash: &[u8; 16],
        file_hash: &[u8; 16],
        offset: u64,
        now: Instant,
    ) -> Option<Instant> {
        let stamps = self.stamps(user_hash, file_hash, offset)?;
        stamps.iter().copied().flatten().filter(|&stamp| now.saturating_duration_since(stamp) < WINDOW).max()
    }

    /// Drops pairs with no remaining recent deliveries or in-progress parts. Cheap to call often: runs at most once
    /// every [`PRUNE_INTERVAL`].
    pub fn prune(&mut self, now: Instant) {
        if self.last_prune.is_some_and(|last| now.saturating_duration_since(last) < PRUNE_INTERVAL) {
            return;
        }
        self.last_prune = Some(now);
        self.entries.retain(|_, entry| {
            entry.partial.retain(|partial| now.saturating_duration_since(partial.first) < WINDOW);
            let any_delivery = entry.delivered.iter().any(|stamps| stamps.iter().any(|&stamp| is_recent(stamp, now)));
            any_delivery || !entry.partial.is_empty()
        });
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.last_prune = None;
    }

    fn touch(&mut self, key: Key) -> &mut Entry {
        if let Some(index) = self.entries.get_index_of(&key) {
            let last = self.entries.len().saturating_sub(1);
            if index != last {
                self.entries.move_index(index, last);
            }
        } else if self.entries.len() >= MAX_ENTRIES {
            self.entries.shift_remove_index(0);
        }
        self.entries.entry(key).or_default()
    }

    fn stamps(
        &self,
        user_hash: &[u8; 16],
        file_hash: &[u8; 16],
        offset: u64,
    ) -> Option<&[Option<Instant>; MAX_STAMPS]> {
        let entry = self.entries.get(&Key { user_hash: *user_hash, file_hash: *file_hash })?;
        let part = usize::try_from(offset.checked_div(ed2k::PARTSIZE).unwrap_or(0)).ok()?;
        entry.delivered.get(part)
    }
}

fn is_recent(stamp: Option<Instant>, now: Instant) -> bool {
    stamp.is_some_and(|at| now.saturating_duration_since(at) < WINDOW)
}

fn add_piece(entry: &mut Entry, part: usize, part_len: u32, start: u32, end: u32, now: Instant) {
    if part_len == 0 || start >= end {
        return;
    }
    if let Some(pos) = entry.partial.iter().position(|partial| partial.part == part)
        && entry.partial.get(pos).is_some_and(|partial| now.saturating_duration_since(partial.first) >= WINDOW)
    {
        entry.partial.remove(pos);
    }
    let pos = match entry.partial.iter().position(|partial| partial.part == part) {
        Some(pos) => pos,
        None => {
            if entry.partial.len() >= MAX_PARTIAL_PARTS {
                entry.partial.pop_front();
            }
            entry.partial.push_back(Partial { part, first: now, covered: RangeSet::new() });
            entry.partial.len().saturating_sub(1)
        }
    };
    let complete = if let Some(partial) = entry.partial.get_mut(pos) {
        partial.covered.insert(start..end);
        partial.covered.iter().next().is_some_and(|range| range.start == 0 && range.end >= part_len)
    } else {
        false
    };
    if complete {
        let needed = part.saturating_add(1);
        if entry.delivered.len() < needed {
            entry.delivered.resize(needed, [None; MAX_STAMPS]);
        }
        if let Some(stamps) = entry.delivered.get_mut(part)
            && let Some(slot) = stamps.iter_mut().min_by_key(|stamp| **stamp)
        {
            *slot = Some(now);
        }
        entry.partial.remove(pos);
    }
}
