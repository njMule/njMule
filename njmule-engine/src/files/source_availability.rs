// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Estimates how many clients, we among them, have each shared file whole: the most of what those asking us for it
//! tell, what the eD2K server counts and how many Kad finds. They are never added up, as they are the same clients.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// How long a network is not asked again about a file.
pub const CACHE_FRESH: Duration = Duration::from_secs(12 * 3600);
/// How long an answer counts.
pub const CACHE_EXPIRE: Duration = Duration::from_secs(36 * 3600);
/// The networks are asked about one file in this long at most.
pub const LOOKUP_INTERVAL: Duration = Duration::from_secs(60);
// From so many sources on the server's share of complete ones tells something of Kad's too.
const TELLING_SOURCES: u32 = 3;

#[derive(Debug, Clone, Copy)]
struct Sample {
    complete: u32,
    total: u32,
    at: Instant,
}

#[derive(Debug, Default, Clone)]
struct Entry {
    // What the clients that ask us for the file tell, and how many of them have a part of it.
    local: Option<Sample>,
    partial_requesters: u32,
    server: Option<Sample>,
    server_asked: Option<Instant>,
    // The clients Kad found to have the file, whole or not.
    kad: HashSet<[u8; 16]>,
    kad_asked: Option<Instant>,
}

impl Entry {
    fn complete_sources(&self, now: Instant) -> Option<u32> {
        let valid = |sample: Option<Sample>| sample.filter(|s| is_younger(s.at, CACHE_EXPIRE, now));
        let server = valid(self.server);
        let complete = |sample: Option<Sample>| sample.map(|s| s.complete);
        [complete(valid(self.local)), complete(server), self.kad_complete(server, now)].into_iter().flatten().max()
    }

    // Kad finds those with a part of the file too. Taken for complete, the many of a file just out would end its
    // PowerShare when it is needed most.
    fn kad_complete(&self, server: Option<Sample>, now: Instant) -> Option<u32> {
        let found = u32::try_from(self.kad.len()).unwrap_or(u32::MAX);
        if found == 0 || !self.kad_asked.is_some_and(|at| is_younger(at, CACHE_EXPIRE, now)) {
            return None;
        }
        let mut complete = found.saturating_sub(self.partial_requesters);
        if let Some(server) = server.filter(|server| server.total >= TELLING_SOURCES) {
            let share = u64::from(found).saturating_mul(server.complete.into()).checked_div(server.total.into());
            complete = complete.min(share.and_then(|share| u32::try_from(share).ok()).unwrap_or(u32::MAX));
        }
        Some(complete.max(1))
    }

    fn is_empty(&self) -> bool {
        self.local.is_none() && self.server.is_none() && self.server_asked.is_none() && self.kad_asked.is_none()
    }
}

/// A file to ask the networks about, and which of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lookup {
    pub file: [u8; 16],
    pub server: bool,
    pub kad: bool,
}

/// What is known of the shared files.
#[derive(Debug, Default)]
pub struct SourceAvailability {
    entries: HashMap<[u8; 16], Entry>,
    last_lookup: Option<Instant>,
}

impl SourceAvailability {
    /// The clients that ask us for the file know `complete` clients that have it whole; `partial` of them have a part.
    pub fn record_local(&mut self, file: [u8; 16], complete: Option<u32>, partial: u32, now: Instant) {
        let entry = self.entries.entry(file).or_default();
        entry.partial_requesters = partial;
        if let Some(complete) = complete {
            entry.local = Some(Sample { complete, total: complete, at: now });
        }
    }

    /// The server counts `total` sources of the file, `complete` of them with all of it. As we have it all, a server
    /// that knows of none does not count them.
    pub fn record_server(&mut self, file: [u8; 16], complete: u32, total: u32, now: Instant) {
        if complete > 0 {
            self.entries.entry(file).or_default().server = Some(Sample { complete, total, at: now });
        }
    }

    /// Kad found that the client with `user_hash` has the file; only for a file it was asked about.
    pub fn record_kad(&mut self, file: &[u8; 16], user_hash: [u8; 16]) {
        if let Some(entry) = self.entries.get_mut(file).filter(|entry| entry.kad_asked.is_some()) {
            entry.kad.insert(user_hash);
        }
    }

    /// How many clients have the file whole; none when nobody told lately.
    pub fn complete_sources(&self, file: &[u8; 16], now: Instant) -> Option<u32> {
        self.entries.get(file).and_then(|entry| entry.complete_sources(now))
    }

    /// The first of `files` that one of the networks to be asked now, the `server` and `kad`, was not asked about lately;
    /// it counts as asked.
    pub fn next_lookup(&mut self, files: &[[u8; 16]], server: bool, kad: bool, now: Instant) -> Option<Lookup> {
        if self.last_lookup.is_some_and(|at| is_younger(at, LOOKUP_INTERVAL, now)) {
            return None;
        }
        let due = |asked: Option<Instant>| !asked.is_some_and(|at| is_younger(at, CACHE_FRESH, now));
        let lookup = files.iter().find_map(|file| {
            let entry = self.entries.get(file);
            let server = server && due(entry.and_then(|entry| entry.server_asked));
            let kad = kad && due(entry.and_then(|entry| entry.kad_asked));
            (server || kad).then_some(Lookup { file: *file, server, kad })
        })?;
        let entry = self.entries.entry(lookup.file).or_default();
        if lookup.server {
            entry.server_asked = Some(now);
        }
        if lookup.kad {
            entry.kad_asked = Some(now);
            entry.kad.clear();
        }
        self.last_lookup = Some(now);
        Some(lookup)
    }

    /// Forgets the files no longer shared and what is too old.
    pub fn retain_shared(&mut self, shared: &HashSet<[u8; 16]>, now: Instant) {
        let keep = |at: Instant| is_younger(at, CACHE_EXPIRE, now);
        self.entries.retain(|file, entry| {
            entry.local = entry.local.filter(|sample| keep(sample.at));
            entry.server = entry.server.filter(|sample| keep(sample.at));
            entry.server_asked = entry.server_asked.filter(|at| keep(*at));
            entry.kad_asked = entry.kad_asked.filter(|at| keep(*at));
            if entry.kad_asked.is_none() {
                entry.kad.clear();
            }
            shared.contains(file) && !entry.is_empty()
        });
    }
}

fn is_younger(at: Instant, age: Duration, now: Instant) -> bool {
    now.saturating_duration_since(at) < age
}
