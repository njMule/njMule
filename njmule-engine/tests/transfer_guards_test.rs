// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Behavioral transfer guards: [`FruitlessSessionLedger`] for fruitless download slots and [`RepeatChunkGuard`] for
//! repeated full part uploads.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::panic
)]

use crate::download_lab;
use crate::scripted_source;

use std::time::{Duration, Instant};

use download_lab::Downloads;
use njmule_engine::api::download_info::SourceState;
use njmule_engine::download::fruitless_ledger::{
    EVENTS_TO_QUARANTINE, FruitlessSessionLedger, PAUSE, QUARANTINE, Verdict, WINDOW as LEDGER_WINDOW,
};
use njmule_engine::files::hash::ed2k::{self, EMBLOCKSIZE, PARTSIZE};
use njmule_engine::protocol::ed2k::client_messages::FileStatus;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::{Packet, protocol};
use njmule_engine::upload::repeat_chunk_guard::{
    MAX_DELIVERIES, MAX_ENTRIES, PRUNE_INTERVAL, RepeatChunkGuard, WINDOW as CHUNK_WINDOW,
};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use scripted_source::ScriptedSource;

const PEER_A: [u8; 16] = [0x11; 16];
const PEER_B: [u8; 16] = [0x22; 16];
const FILE_A: [u8; 16] = [0xAA; 16];
const OUR_ID: u32 = u32::from_le_bytes([198, 51, 100, 11]);

struct LedgerScenario {
    ledger: FruitlessSessionLedger,
    now: Instant,
    verdict: Verdict,
}

impl LedgerScenario {
    fn new() -> Self {
        Self { ledger: FruitlessSessionLedger::new(), now: Instant::now(), verdict: Verdict::Noted }
    }

    fn when_peer_ends_a_fruitless_session(&mut self, peer: [u8; 16]) {
        self.verdict = self.ledger.note_fruitless_session(peer, self.now);
    }

    fn when_an_accept_is_declined(&mut self, peer: [u8; 16]) {
        self.verdict = self.ledger.note_declined_accept(peer, self.now);
    }

    fn when_peer_completes_a_productive_session(&mut self, peer: [u8; 16]) {
        self.ledger.note_productive_session(&peer);
    }

    fn when_time_passes(&mut self, by: Duration) {
        self.now += by;
    }

    fn then_verdict_is(&self, expected: Verdict) {
        assert_eq!(self.verdict, expected);
    }

    fn then_held_back_for_is(&self, peer: [u8; 16], expected: Duration) {
        assert_eq!(self.ledger.held_back_for(&peer, self.now), expected);
    }

    fn then_quarantined_is(&self, peer: [u8; 16], expected: bool) {
        assert_eq!(self.ledger.is_quarantined(&peer, self.now), expected);
    }
}

struct ChunkScenario {
    guard: RepeatChunkGuard,
    now: Instant,
}

impl ChunkScenario {
    fn new() -> Self {
        Self { guard: RepeatChunkGuard::new(), now: Instant::now() }
    }

    fn when_range_is_sent(&mut self, peer: [u8; 16], file: [u8; 16], file_size: u64, start: u64, end: u64) {
        self.guard.note_sent(peer, file, file_size, start, end, self.now);
    }

    fn when_part_is_sent_in_blocks(&mut self, peer: [u8; 16], file: [u8; 16], file_size: u64, part: u64) {
        let part_start = part * PARTSIZE;
        let part_end = (part_start + PARTSIZE).min(file_size);
        let mut cursor = part_start;
        while cursor < part_end {
            let end = (cursor + EMBLOCKSIZE).min(part_end);
            self.guard.note_sent(peer, file, file_size, cursor, end, self.now);
            cursor = end;
        }
    }

    fn when_time_passes(&mut self, by: Duration) {
        self.now += by;
    }

    fn when_pruned(&mut self) {
        self.guard.prune(self.now);
    }

    fn then_deliveries_at(&self, peer: [u8; 16], file: [u8; 16], offset: u64, expected: u32) {
        assert_eq!(self.guard.deliveries(&peer, &file, offset, self.now), expected);
    }
}

#[test]
fn should_pause_after_two_fruitless_sessions_and_quarantine_after_two_pauses() {
    let mut s = LedgerScenario::new();

    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Noted);
    s.then_held_back_for_is(PEER_A, Duration::ZERO);

    s.when_time_passes(Duration::from_secs(60));
    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Paused);
    s.then_held_back_for_is(PEER_A, PAUSE);
    s.then_quarantined_is(PEER_A, false);

    // Another peer (e.g. sharing the same CGNAT IP) is completely unaffected.
    s.then_held_back_for_is(PEER_B, Duration::ZERO);

    // After the first pause expires, two more fruitless sessions escalate to quarantine.
    s.when_time_passes(PAUSE + Duration::from_secs(1));
    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Noted);
    s.when_time_passes(Duration::from_secs(30));
    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Quarantined);
    s.then_held_back_for_is(PEER_A, QUARANTINE);
    s.then_quarantined_is(PEER_A, true);

    // Once quarantine is served, the peer starts clean again.
    s.when_time_passes(QUARANTINE + Duration::from_secs(1));
    s.then_quarantined_is(PEER_A, false);
    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Noted);
}

#[test]
fn should_reset_fruitless_counters_on_a_productive_session_and_quarantine_rapid_declines() {
    let mut s = LedgerScenario::new();

    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.when_peer_completes_a_productive_session(PEER_A);
    // Counter was reset, so the next fruitless session is only the first again.
    s.when_peer_ends_a_fruitless_session(PEER_A);
    s.then_verdict_is(Verdict::Noted);

    // A burst of events reaching EVENTS_TO_QUARANTINE within WINDOW triggers immediate quarantine.
    for _ in 1..EVENTS_TO_QUARANTINE {
        s.when_an_accept_is_declined(PEER_A);
    }
    s.then_verdict_is(Verdict::Quarantined);
    s.then_quarantined_is(PEER_A, true);

    // Outside the window, a single fruitless event on another peer never accumulates to a pause.
    s.when_peer_ends_a_fruitless_session(PEER_B);
    s.when_time_passes(LEDGER_WINDOW + Duration::from_secs(1));
    s.when_peer_ends_a_fruitless_session(PEER_B);
    s.then_verdict_is(Verdict::Noted);
}

#[test]
fn should_count_full_part_deliveries_across_merged_ranges_and_expire_them_after_window() {
    let mut s = ChunkScenario::new();
    let file_size = PARTSIZE + 500_000; // two parts: full part 0 and shorter part 1

    // Partial/overlapping resends do not count until every byte of the part has been sent.
    s.when_range_is_sent(PEER_A, FILE_A, file_size, 0, EMBLOCKSIZE);
    s.when_range_is_sent(PEER_A, FILE_A, file_size, 0, EMBLOCKSIZE);
    s.then_deliveries_at(PEER_A, FILE_A, 0, 0);

    // Full delivery of part 0 in blocks, plus a cross-boundary range into part 1.
    s.when_part_is_sent_in_blocks(PEER_A, FILE_A, file_size, 0);
    s.then_deliveries_at(PEER_A, FILE_A, 0, 1);
    assert!(!s.guard.has_exceeded(&PEER_A, &FILE_A, 0, EMBLOCKSIZE, s.now));

    // Second full delivery (e.g. repair) reaches MAX_DELIVERIES.
    s.when_part_is_sent_in_blocks(PEER_A, FILE_A, file_size, 0);
    s.then_deliveries_at(PEER_A, FILE_A, 0, MAX_DELIVERIES);
    assert!(s.guard.has_exceeded(&PEER_A, &FILE_A, 0, EMBLOCKSIZE, s.now));
    assert_eq!(s.guard.last_delivery(&PEER_A, &FILE_A, 0, s.now), Some(s.now));
    // Part 1 and another peer remain untouched.
    s.then_deliveries_at(PEER_A, FILE_A, PARTSIZE, 0);
    s.then_deliveries_at(PEER_B, FILE_A, 0, 0);

    // Part 1 (shorter tail part) completes at its own length.
    s.when_range_is_sent(PEER_A, FILE_A, file_size, PARTSIZE, file_size);
    s.then_deliveries_at(PEER_A, FILE_A, PARTSIZE, 1);

    // After WINDOW, deliveries expire and prune removes the idle pair.
    s.when_time_passes(CHUNK_WINDOW + PRUNE_INTERVAL);
    s.then_deliveries_at(PEER_A, FILE_A, 0, 0);
    s.when_pruned();
    assert!(s.guard.is_empty());
}

#[test]
fn should_evict_the_least_recently_used_pair_when_repeat_chunk_guard_is_full() {
    let mut s = ChunkScenario::new();
    let file_size = 100_000;
    let first_peer = [0u8; 16];
    for idx in 0..=MAX_ENTRIES {
        let mut peer = [0u8; 16];
        let bytes = (idx as u64).to_be_bytes();
        peer[8..16].copy_from_slice(&bytes);
        s.when_range_is_sent(peer, FILE_A, file_size, 0, file_size);
    }
    assert_eq!(s.guard.len(), MAX_ENTRIES);
    s.then_deliveries_at(first_peer, FILE_A, 0, 0);
}

#[tokio::test]
async fn should_decline_an_upload_accept_from_a_peer_paused_after_two_fruitless_slots() {
    let mut data = vec![0u8; 2 * EMBLOCKSIZE as usize];
    StdRng::seed_from_u64(0xF201_71E5).fill(&mut data[..]);
    let hash = ed2k::md4(&data);
    let source = ScriptedSource::new(PEER_A, 0, 0).await;
    let downloads = Downloads::start([0xab; 16], OUR_ID, Downloads::settings());
    downloads.add(source.link("fruitless.bin", data.len() as u64, hash)).await;

    let mut link = source.accept().await;
    link.until(protocol::EDONKEY, client::SETREQFILEID).await;
    link.send(&FileStatus { file: hash, part_count: 0, parts: Vec::new() }.encode().unwrap()).await;
    link.until(protocol::EDONKEY, client::STARTUPLOADREQ).await;

    // Two consecutive slots ended by the peer with zero payload trigger the fruitless pause.
    for _ in 0..2 {
        link.send(&Packet::empty(protocol::EDONKEY, client::ACCEPTUPLOADREQ)).await;
        link.until(protocol::EDONKEY, client::REQUESTPARTS).await;
        link.send(&Packet::empty(protocol::EDONKEY, client::OUTOFPARTREQS)).await;
        downloads
            .wait_for("source returned to queue", move |lab| {
                lab.manager.sources().iter().any(|s| s.file == hash && s.state == SourceState::Queued)
            })
            .await;
    }

    // A third immediate accept while paused is declined with CANCELTRANSFER and never enters Downloading.
    link.send(&Packet::empty(protocol::EDONKEY, client::ACCEPTUPLOADREQ)).await;
    link.until(protocol::EDONKEY, client::CANCELTRANSFER).await;
    assert!(downloads.sources().await.iter().all(|s| s.state != SourceState::Downloading));
}
