// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hashing disk load limiter: proportional pausing, cross-file busy accumulation, shared per-volume budget, and
//! immediate stop cancellation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::io::ErrorKind;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::files::disk_load_limiter::{DiskLoadLimiter, Hooks, MAX_PAUSE, MIN_BUSY, StopSignal, VolumeLedgers};
use njmule_engine::files::hash::ed2k;
use njmule_engine::files::hash::file_hasher;

struct LimiterLab {
    clock_ns: Arc<AtomicU64>,
    percent: Arc<AtomicU32>,
    pauses: Arc<Mutex<Vec<Duration>>>,
    ledgers: VolumeLedgers,
    stop: StopSignal,
}

impl LimiterLab {
    fn new(percent: u32) -> Self {
        Self {
            clock_ns: Arc::new(AtomicU64::new(1_000_000_000)),
            percent: Arc::new(AtomicU32::new(percent)),
            pauses: Arc::new(Mutex::new(Vec::new())),
            ledgers: VolumeLedgers::new(),
            stop: StopSignal::new(),
        }
    }

    fn limiter(&self) -> DiskLoadLimiter {
        let clock_for_now = Arc::clone(&self.clock_ns);
        let clock_for_sleep = Arc::clone(&self.clock_ns);
        let pauses = Arc::clone(&self.pauses);
        let percent = Arc::clone(&self.percent);
        DiskLoadLimiter::with_hooks(
            Hooks {
                now_ns: Box::new(move || clock_for_now.load(Ordering::Relaxed)),
                sleep: Box::new(move |duration| {
                    pauses.lock().unwrap().push(duration);
                    clock_for_sleep.fetch_add(u64::try_from(duration.as_nanos()).unwrap(), Ordering::Relaxed);
                }),
                percent: Box::new(move || percent.load(Ordering::Relaxed)),
                ledgers: self.ledgers.clone(),
            },
            self.stop.clone(),
        )
    }

    fn when_a_read_takes(&self, limiter: &mut DiskLoadLimiter, duration: Duration) {
        limiter.begin_read();
        self.clock_ns.fetch_add(u64::try_from(duration.as_nanos()).unwrap(), Ordering::Relaxed);
        limiter.end_read();
    }

    fn then_pauses_are(&self, expected: &[Duration]) {
        assert_eq!(*self.pauses.lock().unwrap(), expected);
    }
}

#[test]
fn should_compute_proportional_pause_and_clamp_at_max_pause() {
    assert_eq!(DiskLoadLimiter::pause_duration(Duration::ZERO, 50), Duration::ZERO);
    assert_eq!(DiskLoadLimiter::pause_duration(Duration::from_millis(100), 100), Duration::ZERO);
    // 50% load -> idle time equals busy time.
    assert_eq!(DiskLoadLimiter::pause_duration(Duration::from_millis(40), 50), Duration::from_millis(40));
    // 80% load -> idle time is 1/4 of busy time.
    assert_eq!(DiskLoadLimiter::pause_duration(Duration::from_millis(80), 80), Duration::from_millis(20));
    // 10% load on a 1 s read would ask for 9 s, clamped to MAX_PAUSE (2 s).
    assert_eq!(DiskLoadLimiter::pause_duration(Duration::from_secs(1), 10), MAX_PAUSE);
}

#[test]
fn should_skip_pauses_below_min_busy_and_when_at_full_speed() {
    let lab = LimiterLab::new(50);
    let mut limiter = lab.limiter();

    lab.when_a_read_takes(&mut limiter, MIN_BUSY - Duration::from_millis(5));
    lab.then_pauses_are(&[]);

    // Switching to 100% disables pausing even once MIN_BUSY is crossed.
    lab.percent.store(100, Ordering::Relaxed);
    lab.when_a_read_takes(&mut limiter, Duration::from_millis(50));
    lab.then_pauses_are(&[]);
}

#[test]
fn should_accumulate_read_time_across_small_files_before_pausing() {
    let lab = LimiterLab::new(50);
    let mut limiter = lab.limiter();

    // Three 8 ms reads sum to 24 ms (>= 20 ms MIN_BUSY) -> one 24 ms pause at 50% load.
    lab.when_a_read_takes(&mut limiter, Duration::from_millis(8));
    lab.when_a_read_takes(&mut limiter, Duration::from_millis(8));
    lab.then_pauses_are(&[]);

    lab.when_a_read_takes(&mut limiter, Duration::from_millis(8));
    lab.then_pauses_are(&[Duration::from_millis(24)]);
}

#[test]
fn should_share_volume_budget_across_limiters_on_the_same_volume() {
    let lab = LimiterLab::new(50);
    let mut first = lab.limiter();
    let mut second = lab.limiter();
    first.set_volume("vol-a");
    second.set_volume("vol-a");

    // Both threads finish a 30 ms read at the same instant: first reserves [t-30, t+30] (waits 30 ms),
    // second queues behind it [t+30, t+90] (waits 60 ms at t, or 90 ms total span for two 30 ms reads).
    let start = lab.clock_ns.load(Ordering::Relaxed);
    first.begin_read();
    second.begin_read();
    lab.clock_ns.store(start + 30_000_000, Ordering::Relaxed);
    first.end_read();
    // Reset clock back to when second finished its overlapping read before end_read() runs.
    lab.clock_ns.store(start + 30_000_000, Ordering::Relaxed);
    second.end_read();

    lab.then_pauses_are(&[Duration::from_millis(30), Duration::from_millis(90)]);
}

#[test]
fn should_wake_a_paused_limiter_immediately_when_stopped() {
    let stop = StopSignal::new();
    let stopper = stop.clone();
    let started = Instant::now();
    let handle = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(25));
        stopper.stop();
    });

    let stopped = stop.wait(Duration::from_secs(5));
    handle.join().unwrap();

    assert!(stopped);
    assert!(started.elapsed() < Duration::from_secs(1), "stop signal must wake wait immediately");
}

#[test]
fn should_hash_a_file_through_the_limited_reader_and_cancel_when_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.bin");
    let data = vec![0x42u8; usize::try_from(ed2k::EMBLOCKSIZE).unwrap() * 2 + 123];
    std::fs::write(&path, &data).unwrap();

    let stop = StopSignal::new();
    let mut limiter = DiskLoadLimiter::new(|| 100, stop.clone());
    let expected = file_hasher::hash_file(&path).unwrap();
    let actual = file_hasher::hash_file_with(&path, &mut limiter).unwrap();
    assert_eq!(actual, expected);

    stop.stop();
    let err = file_hasher::hash_file_with(&path, &mut limiter).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Interrupted);
}
