// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Outbound mirror of the per-IP Kad flood buckets.
//!
//! Remote Kad nodes enforce a one-minute token bucket per sender IP and request opcode, dropping excess requests and
//! banning sustained bursts for two hours. When sharing many files, background publishing and routing lookups can
//! converge on the same contact and exhaust its bucket. This guard mirrors each destination IP's buckets on our side,
//! holding back requests that the receiver would drop while keeping part of the lookup budget reserved for foreground
//! searches and downloads.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use crate::kad::packet_tracking;
use crate::protocol::packet::opcodes::kad;

/// Safety margin kept in every bucket so network jitter does not bunch spaced packets past a receiver's refill.
pub const JITTER_MS: i64 = 1_000;
/// Share of the `KADEMLIA2_REQ` allowance (10/min) kept free by background lookups for user searches and downloads.
pub const FOREGROUND_REQ_RESERVE: u32 = 3;

const BUCKET_MAX_MS: i64 = 60_000;
const METRIC_WINDOW: Duration = Duration::from_secs(60);

/// Whether an outbound Kad request serves interactive user work or background maintenance/publishing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Foreground,
    Background,
}

#[derive(Debug)]
struct Bucket {
    opcode: u8,
    tokens: i64,
    latest: Instant,
    sent: VecDeque<Instant>,
}

#[derive(Debug)]
struct PerIp {
    buckets: Vec<Bucket>,
    full_at: Instant,
    last_sent: Instant,
}

/// Tracks per-destination-IP outbound Kad request buckets.
#[derive(Debug, Default)]
pub struct OutboundGuard {
    ips: HashMap<u32, PerIp>,
}

impl OutboundGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// True when `count` requests of `opcode` to `ip` stay inside the receiver's flood budget at `now`.
    /// Opcodes without a flood limit are always allowed.
    pub fn allows(&self, ip: u32, opcode: u8, priority: Priority, count: u32, now: Instant) -> bool {
        let bucket_op = packet_tracking::bucket_opcode(opcode);
        let Some(cost) = cost_of(bucket_op) else {
            return true;
        };
        if count == 0 {
            return true;
        }
        let mut reserve = JITTER_MS;
        if priority == Priority::Background && bucket_op == kad::REQ {
            reserve = reserve.saturating_add(cost.saturating_mul(i64::from(FOREGROUND_REQ_RESERVE)));
        }
        let tokens = self
            .ips
            .get(&ip)
            .and_then(|per| per.buckets.iter().find(|bucket| bucket.opcode == bucket_op))
            .map_or(BUCKET_MAX_MS, |bucket| tokens_at(bucket, now));
        tokens.saturating_sub(cost.saturating_mul(i64::from(count))) >= reserve
    }

    /// Charges one sent request to `ip` (gated or ungated) and returns how many requests of this bucket were sent to
    /// `ip` in the last 60 seconds (0 for unlimited opcodes).
    pub fn charge(&mut self, ip: u32, opcode: u8, now: Instant) -> u32 {
        let bucket_op = packet_tracking::bucket_opcode(opcode);
        let Some(cost) = cost_of(bucket_op) else {
            return 0;
        };
        let per = self.ips.entry(ip).or_insert_with(|| PerIp { buckets: Vec::new(), full_at: now, last_sent: now });
        let bucket = match per.buckets.iter().position(|bucket| bucket.opcode == bucket_op) {
            Some(index) => per.buckets.get_mut(index),
            None => {
                per.buckets.push(Bucket {
                    opcode: bucket_op,
                    tokens: BUCKET_MAX_MS,
                    latest: now,
                    sent: VecDeque::new(),
                });
                per.buckets.last_mut()
            }
        };
        let Some(bucket) = bucket else {
            return 0;
        };
        bucket.tokens = tokens_at(bucket, now).saturating_sub(cost);
        bucket.latest = now;
        let deficit = u64::try_from(BUCKET_MAX_MS.saturating_sub(bucket.tokens).max(0)).unwrap_or(u64::MAX);
        if let Some(refilled) = now.checked_add(Duration::from_millis(deficit)) {
            per.full_at = per.full_at.max(refilled);
        }
        per.last_sent = now;
        while bucket.sent.front().is_some_and(|sent| now.saturating_duration_since(*sent) >= METRIC_WINDOW) {
            bucket.sent.pop_front();
        }
        bucket.sent.push_back(now);
        u32::try_from(bucket.sent.len()).unwrap_or(u32::MAX)
    }

    /// Drops destination IPs whose buckets have refilled and whose metric window is empty.
    pub fn clean(&mut self, now: Instant) {
        self.ips.retain(|_, per| now < per.full_at || now.saturating_duration_since(per.last_sent) < METRIC_WINDOW);
    }

    pub fn tracked_ips(&self) -> usize {
        self.ips.len()
    }
}

fn cost_of(opcode: u8) -> Option<i64> {
    let per_minute = packet_tracking::requests_per_minute(opcode)?;
    BUCKET_MAX_MS.checked_div(per_minute)
}

fn tokens_at(bucket: &Bucket, now: Instant) -> i64 {
    let elapsed = i64::try_from(now.saturating_duration_since(bucket.latest).as_millis()).unwrap_or(i64::MAX);
    bucket.tokens.saturating_add(elapsed).min(BUCKET_MAX_MS)
}
