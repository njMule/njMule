// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Estimates how many complete sources exist for each shared file by combining local peer
//! observations, eD2K server queries (`ed2k::<hash>`), and Kad source counts adjusted for partial
//! sources.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// How long an availability reading counts as fresh before scheduling another server query.
pub const CACHE_FRESH: Duration = Duration::from_secs(12 * 3600);
/// How long an availability reading is kept before expiring completely.
pub const CACHE_EXPIRE: Duration = Duration::from_secs(36 * 3600);
/// Minimum interval between outbound server `ed2k::<hash>` availability queries (1 file/min).
pub const SERVER_QUERY_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy)]
struct Sample {
    complete: u32,
    at: Instant,
}

#[derive(Debug, Default, Clone)]
struct Entry {
    local: Option<Sample>,
    server: Option<Sample>,
    kad: Option<Sample>,
    last_queried: Option<Instant>,
}

impl Entry {
    fn valid(sample: Option<Sample>, now: Instant) -> Option<u32> {
        sample.filter(|s| now.saturating_duration_since(s.at) < CACHE_EXPIRE).map(|s| s.complete)
    }

    fn complete_sources(&self, now: Instant) -> Option<u32> {
        [Self::valid(self.local, now), Self::valid(self.server, now), Self::valid(self.kad, now)]
            .into_iter()
            .flatten()
            .max()
    }

    fn is_server_fresh(&self, now: Instant) -> bool {
        self.server.is_some_and(|s| now.saturating_duration_since(s.at) < CACHE_FRESH)
    }

    fn queried_recently(&self, now: Instant) -> bool {
        self.last_queried.is_some_and(|at| now.saturating_duration_since(at) < CACHE_FRESH)
    }
}

/// Bounded availability estimator for shared files.
#[derive(Debug, Default)]
pub struct SourceAvailability {
    entries: HashMap<[u8; 16], Entry>,
    last_server_query: Option<Instant>,
}

impl SourceAvailability {
    /// Records the number of complete sources observed locally (for example via peer/source exchange).
    pub fn record_local(&mut self, hash: [u8; 16], complete: u32, now: Instant) {
        self.entries.entry(hash).or_default().local = Some(Sample { complete, at: now });
    }

    /// Records the complete source count reported by an eD2K server query for `hash`.
    pub fn record_server(&mut self, hash: [u8; 16], complete: u32, now: Instant) {
        let entry = self.entries.entry(hash).or_default();
        entry.server = Some(Sample { complete, at: now });
        entry.last_queried = Some(now);
    }

    /// Records Kad source counts for `hash`, subtracting partial sources to avoid over-counting.
    pub fn record_kad(&mut self, hash: [u8; 16], total_sources: u32, partial_sources: u32, now: Instant) {
        let complete = total_sources.saturating_sub(partial_sources);
        self.entries.entry(hash).or_default().kad = Some(Sample { complete, at: now });
    }

    /// Estimated complete sources for `hash` (`max(local, server, kad_adjusted)`), or `None` if
    /// no non-expired reading exists.
    pub fn complete_sources(&self, hash: &[u8; 16], now: Instant) -> Option<u32> {
        self.entries.get(hash).and_then(|entry| entry.complete_sources(now))
    }

    /// Returns the next shared file hash due for a rate-limited server `ed2k::<hash>` query
    /// (at most one per [`SERVER_QUERY_INTERVAL`]), marking it queried if returned.
    pub fn next_due_server_query(&mut self, shared_hashes: &[[u8; 16]], now: Instant) -> Option<[u8; 16]> {
        if self.last_server_query.is_some_and(|at| now.saturating_duration_since(at) < SERVER_QUERY_INTERVAL) {
            return None;
        }
        let chosen = shared_hashes.iter().copied().find(|hash| {
            self.entries.get(hash).is_none_or(|entry| !entry.is_server_fresh(now) && !entry.queried_recently(now))
        })?;
        self.entries.entry(chosen).or_default().last_queried = Some(now);
        self.last_server_query = Some(now);
        Some(chosen)
    }

    /// Builds the server search expression (`ed2k::<32-hex-hash>`) for a file hash.
    pub fn server_query_expression(hash: &[u8; 16]) -> String {
        format!("ed2k::{}", data_encoding::HEXUPPER.encode(hash))
    }

    /// Keeps only entries for currently shared files and drops expired samples.
    pub fn retain_shared(&mut self, shared: &HashSet<[u8; 16]>, now: Instant) {
        self.entries.retain(|hash, entry| {
            if !shared.contains(hash) {
                return false;
            }
            if entry.local.is_some_and(|s| now.saturating_duration_since(s.at) >= CACHE_EXPIRE) {
                entry.local = None;
            }
            if entry.server.is_some_and(|s| now.saturating_duration_since(s.at) >= CACHE_EXPIRE) {
                entry.server = None;
            }
            if entry.kad.is_some_and(|s| now.saturating_duration_since(s.at) >= CACHE_EXPIRE) {
                entry.kad = None;
            }
            entry.local.is_some() || entry.server.is_some() || entry.kad.is_some() || entry.last_queried.is_some()
        });
    }
}
