// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells from the engine's ticks, due once a second, when it was held up and when the computer slept.

use std::time::{Duration, Instant, SystemTime};

/// A gap this long between two ticks means that something held the engine up.
pub const STALL: Duration = Duration::from_secs(8);
/// A longer one means that the whole computer stood still.
pub const SLEEP: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beat {
    Steady,
    Stalled(Duration),
    Slept(Duration),
}

#[derive(Debug, Default)]
pub struct Heartbeat {
    last: Option<(Instant, SystemTime)>,
}

impl Heartbeat {
    /// A tick, on both clocks: some systems stop the steady one while they sleep.
    pub fn beat(&mut self, now: Instant, wall: SystemTime) -> Beat {
        let Some((last, last_wall)) = self.last.replace((now, wall)) else {
            return Beat::Steady;
        };
        let gap = now.saturating_duration_since(last).max(wall.duration_since(last_wall).unwrap_or_default());
        if gap >= SLEEP {
            Beat::Slept(gap)
        } else if gap >= STALL {
            Beat::Stalled(gap)
        } else {
            Beat::Steady
        }
    }
}
