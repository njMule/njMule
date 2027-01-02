// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::arithmetic_side_effects)]

use std::time::{Duration, Instant};

use njmule_engine::util::rate_limit::{self, Refill};

const LIMIT_KIBPS: u32 = 250;
const SECOND: i64 = 250 * 1024;

/// A budget refilled every now and then, all of it spent in between.
struct Spending {
    refill: Refill,
    now: Instant,
    spent: i64,
}

fn given_a_budget() -> Spending {
    let mut refill = Refill::default();
    let now = Instant::now();
    refill.elapsed(now, Duration::ZERO);
    Spending { refill, now, spent: 0 }
}

fn when_it_is_refilled_after(budget: &mut Spending, waits: &[u64]) {
    for wait in waits {
        budget.now += Duration::from_millis(*wait);
        let elapsed = budget.refill.elapsed(budget.now, Duration::ZERO);
        budget.spent += rate_limit::refilled(0, LIMIT_KIBPS, elapsed);
    }
}

fn then_it_gave(budget: &Spending, bytes: i64) {
    assert!((budget.spent - bytes).abs() <= 16, "{} instead of {bytes}", budget.spent);
}

#[test]
fn should_give_the_bytes_of_the_limit_however_late_the_refills_come() {
    for waits in [vec![100; 10], vec![100, 370, 100, 100, 330], vec![1, 999], vec![1_000]] {
        let mut budget = given_a_budget();

        when_it_is_refilled_after(&mut budget, &waits);

        then_it_gave(&budget, SECOND);
    }
}

#[test]
fn should_give_no_more_than_a_second_after_a_long_stop() {
    let mut budget = given_a_budget();

    when_it_is_refilled_after(&mut budget, &[60_000]);

    then_it_gave(&budget, SECOND);
}

#[test]
fn should_keep_no_more_than_a_second_of_what_was_not_spent() {
    for (left, kept) in [(SECOND, SECOND), (SECOND - 10, SECOND), (-SECOND, -SECOND / 2)] {
        let after = rate_limit::refilled(left, LIMIT_KIBPS, Duration::from_millis(500));

        assert_eq!(after, kept);
    }
}
