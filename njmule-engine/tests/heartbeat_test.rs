// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the gaps between the engine's ticks tell.

#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use std::time::{Duration, Instant, SystemTime};

use njmule_engine::engine::heartbeat::{Beat, Heartbeat, SLEEP, STALL};

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn should_tell_what_held_the_engine_up_by_how_long_it_lasted() {
    for (steady, wall, beat) in [
        (SECOND, SECOND, Beat::Steady),
        (STALL - SECOND, STALL - SECOND, Beat::Steady),
        (STALL, STALL, Beat::Stalled(STALL)),
        (SLEEP, SLEEP, Beat::Slept(SLEEP)),
        // Some systems stop the steady clock while they sleep.
        (SECOND, SLEEP * 60, Beat::Slept(SLEEP * 60)),
    ] {
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut heartbeat = Heartbeat::default();
        heartbeat.beat(now, clock);

        let told = heartbeat.beat(now + steady, clock + wall);

        assert_eq!(told, beat, "{steady:?} later, {wall:?} by the clock");
    }
}

#[test]
fn should_take_no_clock_set_back_for_a_gap() {
    let (now, clock) = (Instant::now(), SystemTime::now());
    let mut heartbeat = Heartbeat::default();
    heartbeat.beat(now, clock);

    assert_eq!(heartbeat.beat(now + SECOND, clock - SLEEP * 60), Beat::Steady);
}
