// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-peer record of download sessions that delivered less than a block, keyed by user hash so peers sharing a NAT
//! address never pay for one another.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::util::instants;

/// Two fruitless sessions within this window trigger a pause.
pub const WINDOW: Duration = Duration::from_secs(5 * 60);
/// Cooldown applied after two fruitless sessions within [`WINDOW`].
pub const PAUSE: Duration = Duration::from_secs(3 * 60);
/// Consecutive pauses that escalate a peer to quarantine.
pub const PAUSES_TO_QUARANTINE: u32 = 2;
/// Total fruitless/declined events within [`WINDOW`] that trigger immediate quarantine.
pub const EVENTS_TO_QUARANTINE: u32 = 10;
/// Long cooldown applied to quarantined peers.
pub const QUARANTINE: Duration = Duration::from_secs(4 * 60 * 60);
/// Idle entries older than this are eligible for eviction when the table is full.
pub const ENTRY_TTL: Duration = Duration::from_secs(4 * 60 * 60);
/// Maximum number of peers tracked simultaneously.
pub const MAX_ENTRIES: usize = 4096;

/// Outcome of recording a fruitless session or a declined accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Recorded, no cooldown active yet.
    Noted,
    /// Peer is paused for [`PAUSE`].
    Paused,
    /// Peer is quarantined for [`QUARANTINE`].
    Quarantined,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    last_used: Instant,
    last_fruitless: Option<Instant>,
    window_start: Option<Instant>,
    window_events: u32,
    pauses: u32,
    held_until: Option<Instant>,
    quarantined: bool,
}

impl Entry {
    fn fresh(now: Instant) -> Self {
        Self {
            last_used: now,
            last_fruitless: None,
            window_start: None,
            window_events: 0,
            pauses: 0,
            held_until: None,
            quarantined: false,
        }
    }

    fn is_held(&self, now: Instant) -> bool {
        self.held_until.is_some_and(|until| until > now)
    }

    fn count_event(&mut self, now: Instant) -> bool {
        let expired = self.window_start.is_none_or(|start| now.saturating_duration_since(start) >= WINDOW);
        if expired {
            self.window_start = Some(now);
            self.window_events = 0;
        }
        self.window_events = self.window_events.saturating_add(1);
        self.window_events >= EVENTS_TO_QUARANTINE && !self.quarantined
    }

    fn quarantine(&mut self, now: Instant) -> Verdict {
        self.quarantined = true;
        self.held_until = Some(instants::later(now, QUARANTINE));
        self.last_fruitless = None;
        Verdict::Quarantined
    }
}

/// Bounded per-user-hash ledger of peers whose download sessions end without delivering data.
#[derive(Debug, Default)]
pub struct FruitlessSessionLedger {
    entries: HashMap<[u8; 16], Entry>,
}

impl FruitlessSessionLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that `user_hash` ended a download session without delivering at least one block.
    pub fn note_fruitless_session(&mut self, user_hash: [u8; 16], now: Instant) -> Verdict {
        let entry = self.entry(user_hash, now);
        if entry.count_event(now) {
            return entry.quarantine(now);
        }
        if entry.is_held(now) {
            return if entry.quarantined { Verdict::Quarantined } else { Verdict::Paused };
        }
        if entry.last_fruitless.is_some_and(|prev| now.saturating_duration_since(prev) <= WINDOW) {
            entry.last_fruitless = None;
            entry.pauses = entry.pauses.saturating_add(1);
            if entry.pauses >= PAUSES_TO_QUARANTINE {
                return entry.quarantine(now);
            }
            entry.held_until = Some(instants::later(now, PAUSE));
            return Verdict::Paused;
        }
        entry.last_fruitless = Some(now);
        Verdict::Noted
    }

    /// Records that an upload accept from `user_hash` was declined while it was held back; counts toward quarantine.
    pub fn note_declined_accept(&mut self, user_hash: [u8; 16], now: Instant) -> Verdict {
        let entry = self.entry(user_hash, now);
        if entry.count_event(now) {
            return entry.quarantine(now);
        }
        if entry.is_held(now) {
            return if entry.quarantined { Verdict::Quarantined } else { Verdict::Paused };
        }
        Verdict::Noted
    }

    /// Resets fruitless counters after a session that delivered at least one block. Does not lift an active cooldown
    /// or quarantine already earned.
    pub fn note_productive_session(&mut self, user_hash: &[u8; 16]) {
        let Some(entry) = self.entries.get_mut(user_hash) else {
            return;
        };
        entry.last_fruitless = None;
        entry.window_start = None;
        entry.window_events = 0;
        if !entry.quarantined {
            entry.pauses = 0;
        }
    }

    /// How long `user_hash` is still held back, or [`Duration::ZERO`] when free.
    pub fn held_back_for(&self, user_hash: &[u8; 16], now: Instant) -> Duration {
        self.entries
            .get(user_hash)
            .and_then(|entry| entry.held_until)
            .filter(|&until| until > now)
            .map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    /// Whether `user_hash` is currently quarantined.
    pub fn is_quarantined(&self, user_hash: &[u8; 16], now: Instant) -> bool {
        self.entries.get(user_hash).is_some_and(|entry| entry.quarantined && entry.is_held(now))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn entry(&mut self, user_hash: [u8; 16], now: Instant) -> &mut Entry {
        if !self.entries.contains_key(&user_hash) {
            self.make_room(now);
        }
        let entry = self.entries.entry(user_hash).or_insert_with(|| Entry::fresh(now));
        // A served quarantine is over: the peer starts clean.
        if entry.quarantined && !entry.is_held(now) {
            *entry = Entry::fresh(now);
        }
        entry.last_used = now;
        entry
    }

    fn make_room(&mut self, now: Instant) {
        if self.entries.len() < MAX_ENTRIES {
            return;
        }
        self.entries
            .retain(|_, entry| now.saturating_duration_since(entry.last_used) < ENTRY_TTL || entry.is_held(now));
        if self.entries.len() < MAX_ENTRIES {
            return;
        }
        if let Some(oldest) = self.entries.iter().min_by_key(|(_, entry)| entry.last_used).map(|(hash, _)| *hash) {
            self.entries.remove(&oldest);
        }
    }
}
