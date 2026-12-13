// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Endgame source trim: near the end of a download, slow and incomplete sources are released so the fastest complete
//! sources finish the last blocks alone without tail stalls.

use std::time::Duration;

/// A complete source this many times slower than the fastest complete source is released during endgame.
pub const SLOW_FACTOR: u64 = 5;
/// A downloading session is left alone for this long before its rate is judged.
pub const GRACE: Duration = Duration::from_secs(10);
/// How often endgame trimming checks a download.
pub const INTERVAL: Duration = Duration::from_secs(2);
/// Minimum number of complete sources kept (fastest keeper plus one backup).
pub const MIN_KEPT: usize = 2;
/// Endgame begins once at most this many blocks remain.
pub const BLOCKS_LEFT: u64 = 3;
/// Endgame also begins once the current download rate would finish the file within this many seconds.
pub const SECONDS_LEFT: u64 = 30;

/// Whether a download has reached the endgame stretch: at most [`BLOCKS_LEFT`] blocks left, at least 99.9% complete,
/// or at most [`SECONDS_LEFT`] seconds remaining at `rate` bytes per second.
pub fn reached(left: u64, size: u64, rate: u64, block_size: u64) -> bool {
    if size == 0 || left == 0 {
        return false;
    }
    let by_blocks = left <= BLOCKS_LEFT.saturating_mul(block_size);
    let by_ratio = left <= size.checked_div(1000).unwrap_or(0);
    let by_time = left <= rate.saturating_mul(SECONDS_LEFT);
    by_blocks || by_ratio || by_time
}

/// One settled downloading source considered for endgame trimming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate<Id> {
    pub id: Id,
    /// Current delivery rate in bytes per second.
    pub rate: u64,
    /// Whether the source has every part that is still incomplete.
    pub has_all: bool,
    /// Whether the source may be released (false for non-droppable sources).
    pub droppable: bool,
}

/// Returns the sources to release, slowest first.
///
/// Only acts while at least one source with every still-needed part is actively delivering (`rate > 0`, the keeper);
/// the next-fastest complete source stays as backup. Releases sources lacking a needed part, complete sources at least
/// [`SLOW_FACTOR`] times slower than the keeper, and the slowest excess complete sources beyond one per remaining block
/// (always keeping at least [`MIN_KEPT`]). Callers should only pass sources past [`GRACE`].
pub fn to_drop<Id: Copy>(mut sources: Vec<Candidate<Id>>, blocks_left: u64) -> Vec<Id> {
    sources.sort_by_key(|source| source.rate);
    let mut keeper: Option<(usize, u64)> = None;
    let mut backup: Option<usize> = None;
    for (index, source) in sources.iter().enumerate().rev() {
        if !source.has_all {
            continue;
        }
        if keeper.is_none() {
            keeper = Some((index, source.rate));
        } else if backup.is_none() {
            backup = Some(index);
            break;
        }
    }
    let Some((keeper_index, keeper_rate)) = keeper else {
        return Vec::new();
    };
    if keeper_rate == 0 {
        return Vec::new();
    }

    let min_kept = u64::try_from(MIN_KEPT).unwrap_or(2);
    let max_kept = min_kept.max(blocks_left);
    let mut kept = u64::try_from(sources.iter().filter(|source| source.has_all).count()).unwrap_or(u64::MAX);
    let mut drop = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        if index == keeper_index || backup == Some(index) || !source.droppable {
            continue;
        }
        if !source.has_all {
            drop.push(source.id);
        } else if source.rate.saturating_mul(SLOW_FACTOR) <= keeper_rate || kept > max_kept {
            drop.push(source.id);
            kept = kept.saturating_sub(1);
        }
    }
    drop
}
