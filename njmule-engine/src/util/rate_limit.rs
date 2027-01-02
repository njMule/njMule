// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a limit in KiB/s lets through, by the time that went by.

use std::time::{Duration, Instant};

const MOST_AT_ONCE: Duration = Duration::from_secs(1);

/// Tells at each refill how long ago the one before was: a refill that comes late makes up for the time it took, so
/// that a busy engine does not lose bandwidth.
#[derive(Debug, Default)]
pub struct Refill {
    last: Option<Instant>,
}

impl Refill {
    /// The time since the last refill, and `first` the first time.
    pub fn elapsed(&mut self, now: Instant, first: Duration) -> Duration {
        let elapsed = self.last.map_or(first, |last| now.saturating_duration_since(last));
        self.last = Some(now);
        elapsed
    }
}

/// `left` bytes and those of `elapsed` under `limit_kibps`, up to those of a second.
pub fn refilled(left: i64, limit_kibps: u32, elapsed: Duration) -> i64 {
    let second = i64::from(limit_kibps).saturating_mul(1024);
    let micros = i64::try_from(elapsed.min(MOST_AT_ONCE).as_micros()).unwrap_or(0);
    let earned = second.saturating_mul(micros).checked_div(1_000_000).unwrap_or(0);
    left.saturating_add(earned).min(second)
}
