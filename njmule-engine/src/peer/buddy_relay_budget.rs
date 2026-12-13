// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Requester-side mirror of the rate and byte limits a Kad buddy relay applies.
//!
//! A relay silently drops requests above its limits (and may ban repeated callback bursts), so the requester tracks
//! what it sends and holds back requests that would be dropped.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::time::{Duration, Instant};

/// Relayed bytes allowed per served buddy per minute (64 KiB).
pub const RELAY_BYTES_PER_MIN: u32 = 64 * 1024;
/// Payload size of a relayed `CALLBACK` TCP packet (BuddyID 16 + FileHash 16 + IP 4 + Port 2).
pub const RELAYED_CALLBACK_SIZE: u32 = 16 + 16 + 4 + 2;
/// Largest valid `REASKCALLBACKUDP` packet (BuddyID 16 + FileHash 16 + PartCount 2 + 8192 bitfield + Sources 2).
pub const MAX_REASK_CALLBACK_UDP_SIZE: u32 = 16 + 16 + 2 + 8192 + 2;
/// Default served-buddy slot count assumed for an unknown relay when mirroring its per-IP callback bucket.
pub const ASSUMED_RELAY_SERVED_BUDDIES: u32 = 8;
/// Per-sender IP per-buddy callback limit on a multi-buddy relay.
pub const CALLBACKS_PER_SENDER_PER_MIN: u32 = 100;

const WINDOW: Duration = Duration::from_secs(60);
const WINDOW_MS: i64 = 60_000;
const CALLBACK_COST_MS: i64 = WINDOW_MS / ASSUMED_RELAY_SERVED_BUDDIES as i64;

/// Relayed TCP body size produced from a `REASKCALLBACKUDP` packet of `udp_size` bytes.
pub fn relayed_reask_size(udp_size: u32, ipv6: bool) -> u32 {
    let trimmed = udp_size.saturating_sub(16);
    trimmed.saturating_add(if ipv6 { 22 } else { 6 })
}

/// Kind of request routed through a Kad buddy relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayRequest {
    KadCallback,
    ReaskCallback,
}

#[derive(Debug, Clone, Copy)]
struct CallerBucket {
    tokens_ms: i64,
    latest: Instant,
}

#[derive(Debug, Clone, Copy)]
struct MinuteWindow {
    start: Instant,
    count: u32,
}

#[derive(Debug, Clone, Copy)]
struct RelaySend {
    at: Instant,
    bytes: u32,
}

#[derive(Debug, Default)]
struct BuddySends {
    sends: VecDeque<RelaySend>,
    bytes: u32,
}

/// Tracks outbound relay traffic so callers do not exceed a buddy relay's per-IP or per-buddy limits.
#[derive(Debug, Default)]
pub struct BuddyRelayBudget {
    callback_buckets: HashMap<IpAddr, CallerBucket>,
    callback_per_buddy: HashMap<(IpAddr, [u8; 16]), MinuteWindow>,
    relay_sends: HashMap<[u8; 16], BuddySends>,
    last_prune: Option<Instant>,
}

impl BuddyRelayBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks and charges one relay request to `relay` for `buddy_id`. Returns `false` (charging nothing) if the
    /// relay would likely drop it.
    pub fn try_charge(
        &mut self,
        relay: IpAddr,
        buddy_id: [u8; 16],
        kind: RelayRequest,
        reask_size: u32,
        now: Instant,
    ) -> bool {
        if self.last_prune.is_none_or(|last| now.saturating_duration_since(last) >= WINDOW) {
            self.prune(now);
        }

        // Charge reasks in their IPv6 relayed form (the larger worst case).
        let bytes = match kind {
            RelayRequest::KadCallback => RELAYED_CALLBACK_SIZE,
            RelayRequest::ReaskCallback => relayed_reask_size(reask_size.max(17), true),
        };

        let buddy = self.relay_sends.entry(buddy_id).or_default();
        while let Some(front) = buddy.sends.front() {
            if now.saturating_duration_since(front.at) >= WINDOW {
                buddy.bytes = buddy.bytes.saturating_sub(front.bytes);
                buddy.sends.pop_front();
            } else {
                break;
            }
        }
        if buddy.bytes.saturating_add(bytes) > RELAY_BYTES_PER_MIN {
            return false;
        }

        if kind == RelayRequest::KadCallback {
            let pair = (relay, buddy_id);
            if let Some(window) = self.callback_per_buddy.get(&pair)
                && now.saturating_duration_since(window.start) < WINDOW
                && window.count >= 1
            {
                return false;
            }
            let bucket =
                self.callback_buckets.entry(relay).or_insert(CallerBucket { tokens_ms: WINDOW_MS, latest: now });
            let elapsed = i64::try_from(now.saturating_duration_since(bucket.latest).as_millis()).unwrap_or(i64::MAX);
            bucket.tokens_ms = bucket.tokens_ms.saturating_add(elapsed).min(WINDOW_MS);
            bucket.latest = now;
            if bucket.tokens_ms < CALLBACK_COST_MS {
                return false;
            }
            bucket.tokens_ms = bucket.tokens_ms.saturating_sub(CALLBACK_COST_MS);
            self.callback_per_buddy
                .entry(pair)
                .and_modify(|w| {
                    if now.saturating_duration_since(w.start) >= WINDOW {
                        *w = MinuteWindow { start: now, count: 1 };
                    } else {
                        w.count = w.count.saturating_add(1);
                    }
                })
                .or_insert(MinuteWindow { start: now, count: 1 });
        }

        buddy.sends.push_back(RelaySend { at: now, bytes });
        buddy.bytes = buddy.bytes.saturating_add(bytes);
        true
    }

    pub fn clear(&mut self) {
        self.callback_buckets.clear();
        self.callback_per_buddy.clear();
        self.relay_sends.clear();
        self.last_prune = None;
    }

    fn prune(&mut self, now: Instant) {
        self.last_prune = Some(now);
        self.callback_buckets.retain(|_, bucket| now.saturating_duration_since(bucket.latest) < WINDOW);
        self.callback_per_buddy.retain(|_, window| now.saturating_duration_since(window.start) < WINDOW);
        self.relay_sends
            .retain(|_, sends| sends.sends.back().is_some_and(|last| now.saturating_duration_since(last.at) < WINDOW));
    }
}
