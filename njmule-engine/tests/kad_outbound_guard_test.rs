// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Per-destination-IP outbound Kad flood guard and foreground lookup reservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::kad::kad_identity::KadIdentity;
use njmule_engine::kad::kad_node::{Host, KadNode, Settings, Transport};
use njmule_engine::kad::outbound_guard::{FOREGROUND_REQ_RESERVE, JITTER_MS, OutboundGuard, Priority};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::persist::format::nodes_dat::{self, UdpKey};
use njmule_engine::protocol::packet::Packet;
use njmule_engine::protocol::packet::opcodes::kad;
use njmule_engine::util::ipv4;
use rand::SeedableRng;
use rand::rngs::StdRng;

const PORT: u16 = 4672;
const PEER: u32 = ipv4::of(20, 1, 0, 1);

struct GuardFixture {
    now: Instant,
    guard: OutboundGuard,
    last_count: u32,
}

impl GuardFixture {
    fn new() -> Self {
        Self { now: Instant::now(), guard: OutboundGuard::new(), last_count: 0 }
    }

    fn given_charged(&mut self, ip: u32, opcode: u8, times: u32) {
        for _ in 0..times {
            self.last_count = self.guard.charge(ip, opcode, self.now);
        }
    }

    fn given_time_advances(&mut self, by: Duration) {
        self.now += by;
    }

    fn when_charged(&mut self, ip: u32, opcode: u8) {
        self.last_count = self.guard.charge(ip, opcode, self.now);
    }

    fn when_cleaned(&mut self) {
        self.guard.clean(self.now);
    }

    fn then_allowed(&self, ip: u32, opcode: u8, priority: Priority, count: u32, expected: bool) {
        assert_eq!(self.guard.allows(ip, opcode, priority, count, self.now), expected);
    }

    fn then_tracked_ips_is(&self, expected: usize) {
        assert_eq!(self.guard.tracked_ips(), expected);
    }

    fn then_last_count_is(&self, expected: u32) {
        assert_eq!(self.last_count, expected);
    }
}

#[test]
fn should_allow_unlimited_opcodes_without_tracking_the_destination() {
    let mut guard = GuardFixture::new();

    guard.when_charged(PEER, kad::RES);

    guard.then_last_count_is(0);
    guard.then_tracked_ips_is(0);
    guard.then_allowed(PEER, kad::RES, Priority::Background, 10, true);
}

#[test]
fn should_hold_back_background_lookups_once_only_foreground_reserve_remains() {
    let mut guard = GuardFixture::new();
    // REQ is 10/min (6 s each); keeping FOREGROUND_REQ_RESERVE (3) + jitter (1 s) leaves 6 background sends.
    guard.given_charged(PEER, kad::REQ, 6);

    guard.then_allowed(PEER, kad::REQ, Priority::Background, 1, false);
    guard.then_allowed(PEER, kad::REQ, Priority::Foreground, 1, true);
    assert_eq!(FOREGROUND_REQ_RESERVE, 3);
    assert_eq!(JITTER_MS, 1_000);
}

#[test]
fn should_let_foreground_lookups_use_the_reserved_req_allowance() {
    let mut guard = GuardFixture::new();
    // 9 REQs leave 6 s; subtracting 6 s leaves 0 < 1 s jitter margin, so 9 fit and the 10th waits.
    guard.given_charged(PEER, kad::REQ, 9);

    guard.then_allowed(PEER, kad::REQ, Priority::Foreground, 1, false);
    guard.given_time_advances(Duration::from_secs(7));
    guard.then_allowed(PEER, kad::REQ, Priority::Foreground, 1, true);
}

#[test]
fn should_share_one_bucket_between_firewalled_and_firewalled2_requests() {
    let mut guard = GuardFixture::new();
    // Firewall checks are 2/min (30 s each); 1 leaves 30 s, so a second would leave 0 < jitter margin.
    guard.given_charged(PEER, kad::FIREWALLED2_REQ, 1);

    guard.then_allowed(PEER, kad::FIREWALLED_REQ, Priority::Foreground, 1, false);
    guard.then_allowed(PEER, kad::FIREWALLED2_REQ, Priority::Foreground, 1, false);
}

#[test]
fn should_gate_multi_packet_publish_batches_against_remaining_budget() {
    let mut guard = GuardFixture::new();
    // PUBLISH_KEY_REQ is 4/min (15 s each): 3 batches fit in a fresh bucket (15 s left >= 1 s jitter).
    guard.then_allowed(PEER, kad::PUBLISH_KEY_REQ, Priority::Background, 3, true);

    guard.given_charged(PEER, kad::PUBLISH_KEY_REQ, 1);
    guard.then_allowed(PEER, kad::PUBLISH_KEY_REQ, Priority::Background, 3, false);
    guard.then_allowed(PEER, kad::PUBLISH_KEY_REQ, Priority::Background, 2, true);
}

#[test]
fn should_refill_tokens_over_time_and_drop_idle_destinations_on_clean() {
    let mut guard = GuardFixture::new();
    guard.given_charged(PEER, kad::PUBLISH_SOURCE_REQ, 2);
    guard.then_tracked_ips_is(1);

    // Still inside the 60 s metric window.
    guard.given_time_advances(Duration::from_secs(45));
    guard.when_cleaned();
    guard.then_tracked_ips_is(1);

    // Bucket refilled and 60 s window elapsed.
    guard.given_time_advances(Duration::from_secs(20));
    guard.when_cleaned();
    guard.then_tracked_ips_is(0);
}

struct RecordedPackets(Arc<Mutex<Vec<(u32, u8)>>>);

impl Transport for RecordedPackets {
    fn send(&mut self, ip: u32, _: u16, packet: &Packet, _: Option<UInt128>, _: u32, _: u32) {
        self.0.lock().unwrap().push((ip, packet.opcode()));
    }
}

struct NoChecks;

impl Host for NoChecks {
    fn check_reachable(&mut self, _: u32, _: u16, _: [u8; 16], _: u8) {}
}

struct GuardedNode {
    _dir: tempfile::TempDir,
    time: Arc<Mutex<Instant>>,
    sent: Arc<Mutex<Vec<(u32, u8)>>>,
    node: KadNode,
}

impl GuardedNode {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut random = StdRng::seed_from_u64(7);
        let time = Arc::new(Mutex::new(Instant::now()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let settings = Settings::new(4662, [0; 16], 0, Arc::new(|_| false), Arc::new(|_| false));
        let clock = Arc::clone(&time);
        let node = KadNode::new(
            KadIdentity::load_or_create(dir.path(), &mut random).unwrap(),
            Box::new(RecordedPackets(Arc::clone(&sent))),
            Box::new(NoChecks),
            settings,
            dir.path(),
            Box::new(move || *clock.lock().unwrap()),
        );
        Self { _dir: dir, time, sent, node }
    }

    fn given_one_verified_contact_at(&mut self, ip: u32) {
        let contact = nodes_dat::Contact {
            id: UInt128(1),
            ip,
            udp_port: PORT,
            tcp_port: 4662,
            version: 8,
            contact_type: 0,
            udp_key: UdpKey::default(),
            verified: true,
        };
        self.node.add_contacts(&nodes_dat::Contents { file_version: 2, bootstrap: false, contacts: vec![contact] });
    }

    fn when_source_publishes_start(&mut self, ids: std::ops::RangeInclusive<u8>) {
        for id in ids {
            let mut hash = [0u8; 16];
            hash[0] = id;
            assert!(self.node.publish_source(hash, 1024));
        }
    }

    fn when_a_foreground_source_search_starts(&mut self) {
        let mut hash = [0xAAu8; 16];
        hash[15] = 1;
        assert!(self.node.find_sources(hash, 1024));
    }

    fn when_time_advances_and_ticks(&mut self, by: Duration) {
        *self.time.lock().unwrap() += by;
        self.node.tick();
    }

    fn req_count_to(&self, ip: u32) -> usize {
        self.sent.lock().unwrap().iter().filter(|&&(dest, opcode)| dest == ip && opcode == kad::REQ).count()
    }
}

#[test]
fn should_hold_back_background_kad_lookups_to_a_saturated_peer_and_resume_after_refill() {
    let mut node = GuardedNode::new();
    node.given_one_verified_contact_at(PEER);

    // 6 background source publishes exhaust the background REQ budget (leaving 3 reserved for foreground).
    node.when_source_publishes_start(1..=6);
    assert_eq!(node.req_count_to(PEER), 6);

    // A 7th background publish starts and stays alive, but holds back its REQ to the saturated peer.
    node.when_source_publishes_start(7..=7);
    assert_eq!(node.req_count_to(PEER), 6);

    // A foreground download source search still uses the reserved foreground REQ budget right away.
    node.when_a_foreground_source_search_starts();
    assert_eq!(node.req_count_to(PEER), 7);

    // At 7 s (exact refill needed for background reserve + one 6 s REQ, before the 10 s zone refresh), the held 7th
    // publish sends its REQ.
    node.when_time_advances_and_ticks(Duration::from_secs(7));
    assert_eq!(node.req_count_to(PEER), 8);
}
