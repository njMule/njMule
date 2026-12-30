// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Dynamic TCP send-buffer sizer (`SO_SNDBUF` up to 8 MiB via `socket2::SockRef`) and a lightweight
//! runtime heartbeat watchdog that logs stalls without blocking or terminating the engine.

use std::io;
use std::time::{Duration, Instant};

use socket2::SockRef;
use tokio::net::TcpStream;

/// Minimum target `SO_SNDBUF` (64 KiB).
pub const MIN_SEND_BUFFER: usize = 64 * 1024;
/// Maximum target `SO_SNDBUF` (8 MiB) for high-throughput LAN / fibre links.
pub const MAX_SEND_BUFFER: usize = 8 * 1024 * 1024;
/// Target buffered send window duration (500 ms at the observed rate).
const TARGET_WINDOW_MS: u64 = 500;
/// Default stall threshold for [`HeartbeatWatchdog`].
pub const DEFAULT_STALL_THRESHOLD: Duration = Duration::from_secs(5);

/// Computes a power-of-two `SO_SNDBUF` target in `[MIN_SEND_BUFFER, MAX_SEND_BUFFER]` suitable for
/// a peer link sustaining `bytes_per_second`.
pub fn target_send_buffer(bytes_per_second: u64) -> usize {
    let desired = bytes_per_second.saturating_mul(TARGET_WINDOW_MS) / 1000;
    let clamped = usize::try_from(desired).unwrap_or(MAX_SEND_BUFFER).clamp(MIN_SEND_BUFFER, MAX_SEND_BUFFER);
    clamped.checked_next_power_of_two().unwrap_or(MAX_SEND_BUFFER).min(MAX_SEND_BUFFER)
}

/// Applies `SO_SNDBUF` (clamped to `[MIN_SEND_BUFFER, MAX_SEND_BUFFER]`) on a live Tokio
/// [`TcpStream`] via `socket2::SockRef` (zero `unsafe`).
pub fn apply_send_buffer(stream: &TcpStream, size_bytes: usize) -> io::Result<usize> {
    let target = size_bytes.clamp(MIN_SEND_BUFFER, MAX_SEND_BUFFER);
    let sock = SockRef::from(stream);
    sock.set_send_buffer_size(target)?;
    sock.send_buffer_size()
}

/// Adaptive per-link send-buffer controller that only grows `SO_SNDBUF` when observed throughput
/// crosses the next power-of-two tier, avoiding unnecessary `setsockopt` calls.
#[derive(Debug, Clone, Copy)]
pub struct SendBufferSizer {
    current: usize,
}

impl Default for SendBufferSizer {
    fn default() -> Self {
        Self::new()
    }
}

impl SendBufferSizer {
    pub fn new() -> Self {
        Self { current: MIN_SEND_BUFFER }
    }

    pub fn current(&self) -> usize {
        self.current
    }

    /// Evaluates `bytes_per_second` and returns `Some(new_size)` when `SO_SNDBUF` should be raised.
    pub fn update(&mut self, bytes_per_second: u64) -> Option<usize> {
        let wanted = target_send_buffer(bytes_per_second);
        if wanted > self.current {
            self.current = wanted;
            Some(wanted)
        } else {
            None
        }
    }
}

/// Lightweight heartbeat watchdog for the engine event loop: detects main-loop stalls exceeding
/// `threshold` and returns the stall duration so callers can log a warning without disrupting I/O.
#[derive(Debug, Clone)]
pub struct HeartbeatWatchdog {
    threshold: Duration,
    last_beat: Instant,
    stalls: u64,
    max_gap: Duration,
}

impl HeartbeatWatchdog {
    pub fn new(threshold: Duration, now: Instant) -> Self {
        Self { threshold, last_beat: now, stalls: 0, max_gap: Duration::ZERO }
    }

    /// Records a heartbeat at `now`; returns `Some(gap)` when `gap >= threshold`.
    pub fn beat(&mut self, now: Instant) -> Option<Duration> {
        let gap = now.saturating_duration_since(self.last_beat);
        self.last_beat = now;
        if gap > self.max_gap {
            self.max_gap = gap;
        }
        if gap >= self.threshold {
            self.stalls = self.stalls.saturating_add(1);
            Some(gap)
        } else {
            None
        }
    }

    pub fn stalls(&self) -> u64 {
        self.stalls
    }

    pub fn max_gap(&self) -> Duration {
        self.max_gap
    }
}
