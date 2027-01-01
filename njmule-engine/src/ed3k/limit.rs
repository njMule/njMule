// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bandwidth of `ed3k` transfers: what a limit leaves, taken block by block.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use crate::ed3k::lock;

/// A rate transfers keep to, and the bytes they moved.
pub struct Limit {
    // Bytes per second, 0 for no limit, and when the next bytes may go.
    rate: Mutex<(u64, Instant)>,
    moved: AtomicU64,
    // Of them, those not counted yet in the budget shared with eD2K.
    uncounted: AtomicU64,
}

impl Default for Limit {
    fn default() -> Self {
        Self { rate: Mutex::new((0, Instant::now())), moved: AtomicU64::new(0), uncounted: AtomicU64::new(0) }
    }
}

impl Limit {
    pub fn set(&self, bytes_per_second: u64) {
        lock(&self.rate).0 = bytes_per_second;
    }

    /// Waits for the turn of `bytes`, one caller after the other.
    pub async fn take(&self, bytes: usize) {
        let at = {
            let mut rate = lock(&self.rate);
            let start = rate.1.max(Instant::now());
            let nanos = (bytes as u64).saturating_mul(1_000_000_000).checked_div(rate.0).unwrap_or(0);
            rate.1 = start.checked_add(Duration::from_nanos(nanos)).unwrap_or(start);
            start
        };
        tokio::time::sleep_until(at).await;
    }

    pub fn moved(&self, bytes: usize) {
        self.moved.fetch_add(bytes as u64, Ordering::Relaxed);
        self.uncounted.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub fn total(&self) -> u64 {
        self.moved.load(Ordering::Relaxed)
    }

    /// The bytes moved since this was last asked.
    pub fn take_uncounted(&self) -> u64 {
        self.uncounted.swap(0, Ordering::Relaxed)
    }
}

/// How often each of several things happened within a minute.
pub struct PerMinute<K>(HashMap<K, Vec<std::time::Instant>>);

impl<K> Default for PerMinute<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Eq + Hash> PerMinute<K> {
    const MINUTE: Duration = Duration::from_secs(60);

    /// How long it takes until `key` may happen once more without being more than `most`; none when it may now.
    pub fn wait(&mut self, key: &K, most: usize, now: std::time::Instant) -> Option<Duration> {
        self.0.retain(|_, times| {
            times.retain(|at| now.saturating_duration_since(*at) < Self::MINUTE);
            !times.is_empty()
        });
        let times = self.0.get(key).filter(|times| times.len() >= most)?;
        let first = times.get(times.len().saturating_sub(most))?;
        Some(Self::MINUTE.saturating_sub(now.saturating_duration_since(*first)))
    }

    pub fn count(&mut self, key: K, now: std::time::Instant) {
        self.0.entry(key).or_default().push(now);
    }

    /// Counts `key` once more; false, without counting, beyond `most`.
    pub fn may(&mut self, key: K, most: usize, now: std::time::Instant) -> bool {
        let may = self.wait(&key, most, now).is_none();
        if may {
            self.count(key, now);
        }
        may
    }
}
