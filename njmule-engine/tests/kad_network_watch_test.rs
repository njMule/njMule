// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Local network outage detection for Kad and contact preservation while offline.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::kad::kad_contact::{self, KadContact};
use njmule_engine::kad::kad_identity::KadIdentity;
use njmule_engine::kad::kad_node::{Host, KadNode, Settings, Transport};
use njmule_engine::kad::network_watch::{NetworkWatch, OFFLINE_REPLY_WAIT, OFFLINE_SILENCE, OFFLINE_SITES, WatchEvent};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::persist::format::nodes_dat::{self, UdpKey};
use njmule_engine::protocol::kad::kad_messages;
use njmule_engine::protocol::packet::Packet;
use njmule_engine::util::ipv4;
use rand::SeedableRng;
use rand::rngs::StdRng;

const PORT: u16 = 4672;
const MINUTE: Duration = Duration::from_secs(60);

struct WatchFixture {
    now: Instant,
    watch: NetworkWatch,
    event: WatchEvent,
}

impl WatchFixture {
    fn new(allow_lan: bool) -> Self {
        let now = Instant::now();
        let trusted: Arc<dyn Fn(u32) -> bool + Send + Sync> = Arc::new(move |ip| allow_lan && ipv4::is_lan(ip));
        Self { now, watch: NetworkWatch::new(trusted, now), event: WatchEvent::None }
    }

    fn given_a_packet_arrived_from(&mut self, ip: u32) {
        self.watch.packet_received(ip, self.now);
    }

    fn given_requests_sent_to(&mut self, ips: &[u32]) {
        for &ip in ips {
            self.watch.request_sent(ip, self.now);
        }
    }

    fn given_time_advances(&mut self, by: Duration) {
        self.now += by;
    }

    fn given_watch_is_offline(&mut self) {
        self.given_a_packet_arrived_from(ipv4::of(20, 1, 0, 1));
        self.given_requests_sent_to(&[
            ipv4::of(20, 2, 0, 1),
            ipv4::of(20, 3, 0, 1),
            ipv4::of(20, 4, 0, 1),
            ipv4::of(20, 5, 0, 1),
        ]);
        self.given_time_advances(OFFLINE_SILENCE);
        self.when_updated();
        self.then_event_is(WatchEvent::WentOffline);
    }

    fn when_updated(&mut self) {
        self.event = self.watch.update(self.now);
    }

    fn when_packet_arrives_from(&mut self, ip: u32) {
        self.event = self.watch.packet_received(ip, self.now);
    }

    fn when_reset(&mut self) {
        self.watch.reset(self.now);
    }

    fn then_event_is(&self, expected: WatchEvent) {
        assert_eq!(self.event, expected);
    }

    fn then_offline_is(&self, expected: bool) {
        assert_eq!(self.watch.is_offline(), expected);
    }

    fn then_evidence_is(&self, expected: bool) {
        assert_eq!(self.watch.has_evidence(), expected);
    }

    fn then_failed_sites_is(&self, expected: usize) {
        assert_eq!(self.watch.failed_sites(self.now), expected);
    }
}

#[test]
fn should_stay_online_while_silence_is_shorter_than_threshold() {
    let mut watch = WatchFixture::new(false);
    watch.given_requests_sent_to(&[
        ipv4::of(20, 1, 0, 1),
        ipv4::of(20, 2, 0, 1),
        ipv4::of(20, 3, 0, 1),
        ipv4::of(20, 4, 0, 1),
    ]);
    watch.given_time_advances(OFFLINE_SILENCE - Duration::from_secs(1));

    watch.when_updated();

    watch.then_event_is(WatchEvent::None);
    watch.then_offline_is(false);
}

#[test]
fn should_stay_online_when_fewer_than_four_networks_went_unanswered() {
    let mut watch = WatchFixture::new(false);
    watch.given_requests_sent_to(&[ipv4::of(20, 1, 0, 1), ipv4::of(20, 2, 0, 1), ipv4::of(20, 3, 0, 1)]);
    watch.given_time_advances(OFFLINE_SILENCE);

    watch.when_updated();

    watch.then_event_is(WatchEvent::None);
    watch.then_offline_is(false);
    watch.then_failed_sites_is(3);
}

#[test]
fn should_count_hosts_in_the_same_slash24_as_one_network() {
    let mut watch = WatchFixture::new(false);
    watch.given_requests_sent_to(&[
        ipv4::of(20, 1, 0, 1),
        ipv4::of(20, 1, 0, 2),
        ipv4::of(20, 1, 0, 3),
        ipv4::of(20, 1, 0, 4),
    ]);
    watch.given_time_advances(OFFLINE_SILENCE);

    watch.when_updated();

    watch.then_event_is(WatchEvent::None);
    watch.then_offline_is(false);
    watch.then_failed_sites_is(1);
}

#[test]
fn should_go_offline_after_silence_and_four_unanswered_networks() {
    let mut watch = WatchFixture::new(false);
    watch.given_requests_sent_to(&[
        ipv4::of(20, 1, 0, 1),
        ipv4::of(20, 2, 0, 1),
        ipv4::of(20, 3, 0, 1),
        ipv4::of(20, 4, 0, 1),
    ]);
    watch.given_time_advances(OFFLINE_SILENCE);

    watch.when_updated();

    watch.then_event_is(WatchEvent::WentOffline);
    watch.then_offline_is(true);
    assert_eq!(OFFLINE_SITES, 4);
}

#[test]
fn should_require_overdue_reply_wait_before_counting_a_network_as_failed() {
    let mut watch = WatchFixture::new(false);
    watch.given_time_advances(OFFLINE_SILENCE);
    watch.given_requests_sent_to(&[
        ipv4::of(20, 1, 0, 1),
        ipv4::of(20, 2, 0, 1),
        ipv4::of(20, 3, 0, 1),
        ipv4::of(20, 4, 0, 1),
    ]);
    watch.given_time_advances(OFFLINE_REPLY_WAIT - Duration::from_secs(1));

    watch.when_updated();

    watch.then_event_is(WatchEvent::None);
    watch.then_offline_is(false);
    watch.then_failed_sites_is(0);
}

#[test]
fn should_return_online_and_keep_evidence_when_a_packet_arrives() {
    let mut watch = WatchFixture::new(false);
    watch.given_watch_is_offline();

    watch.when_packet_arrives_from(ipv4::of(20, 9, 0, 1));

    watch.then_event_is(WatchEvent::BackOnline);
    watch.then_offline_is(false);
    watch.then_evidence_is(true);
}

#[test]
fn should_ignore_lan_addresses_unless_trusted_and_treat_trusted_lan_hosts_as_separate_sites() {
    let mut untrusted = WatchFixture::new(false);
    untrusted.given_requests_sent_to(&[
        ipv4::of(192, 168, 1, 1),
        ipv4::of(192, 168, 1, 2),
        ipv4::of(192, 168, 1, 3),
        ipv4::of(192, 168, 1, 4),
    ]);
    untrusted.given_time_advances(OFFLINE_SILENCE);
    untrusted.when_updated();
    untrusted.then_event_is(WatchEvent::None);
    untrusted.then_offline_is(false);

    let mut trusted = WatchFixture::new(true);
    trusted.given_requests_sent_to(&[
        ipv4::of(192, 168, 1, 1),
        ipv4::of(192, 168, 1, 2),
        ipv4::of(192, 168, 1, 3),
        ipv4::of(192, 168, 1, 4),
    ]);
    trusted.given_time_advances(OFFLINE_SILENCE);
    trusted.when_updated();
    trusted.then_event_is(WatchEvent::WentOffline);
    trusted.then_offline_is(true);
}

#[test]
fn should_reset_silence_window_while_preserving_evidence() {
    let mut watch = WatchFixture::new(false);
    watch.given_watch_is_offline();

    watch.when_reset();

    watch.then_offline_is(false);
    watch.then_evidence_is(true);
}

#[test]
fn should_undo_checks_started_during_silence_but_keep_earlier_failures() {
    let start = Instant::now();
    let mut silent_victim = KadContact::new(UInt128(1), ipv4::of(20, 1, 0, 1), PORT, 4662, 8, start);
    let mut already_failing = KadContact::new(UInt128(2), ipv4::of(20, 2, 0, 1), PORT, 4662, 8, start);
    silent_victim.alive(start);
    already_failing.alive(start);

    // Already failing before silence started.
    already_failing.checking(start + Duration::from_secs(20));
    let silence_since = start + Duration::from_secs(40);
    // Checked only after silence began.
    silent_victim.checking(silence_since + Duration::from_secs(10));
    let now = silence_since + OFFLINE_SILENCE;

    silent_victim.void_checks_since(silence_since, now);
    already_failing.void_checks_since(silence_since, now);

    assert_eq!(silent_victim.contact_type(), 2);
    assert!(silent_victim.is_expired(now));
    assert_eq!(already_failing.contact_type(), 3);
}

struct RecordedSends(Arc<Mutex<Vec<u32>>>);

impl Transport for RecordedSends {
    fn send(&mut self, ip: u32, _: u16, _: &Packet, _: Option<UInt128>, _: u32, _: u32) {
        self.0.lock().unwrap().push(ip);
    }
}

struct NoChecks;

impl Host for NoChecks {
    fn check_reachable(&mut self, _: u32, _: u16, _: [u8; 16], _: u8) {}
}

struct OutageNode {
    _dir: tempfile::TempDir,
    time: Arc<Mutex<Instant>>,
    sent: Arc<Mutex<Vec<u32>>>,
    node: KadNode,
    contact_ids: Vec<(UInt128, u32)>,
}

impl OutageNode {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut random = StdRng::seed_from_u64(42);
        let time = Arc::new(Mutex::new(Instant::now()));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let settings = Settings::new(4662, [0; 16], 0, Arc::new(|_| false), Arc::new(|_| false));
        let clock = Arc::clone(&time);
        let node = KadNode::new(
            KadIdentity::load_or_create(dir.path(), &mut random).unwrap(),
            Box::new(RecordedSends(Arc::clone(&sent))),
            Box::new(NoChecks),
            settings,
            dir.path(),
            Box::new(move || *clock.lock().unwrap()),
        );
        Self { _dir: dir, time, sent, node, contact_ids: Vec::new() }
    }

    fn given_live_contacts(&mut self, ips: &[u32]) {
        let contacts: Vec<nodes_dat::Contact> = ips
            .iter()
            .enumerate()
            .map(|(index, &ip)| {
                let id = UInt128(u128::try_from(index + 1).unwrap() << 120);
                self.contact_ids.push((id, ip));
                nodes_dat::Contact {
                    id,
                    ip,
                    udp_port: PORT,
                    tcp_port: 4662,
                    version: 8,
                    contact_type: 2,
                    udp_key: UdpKey::default(),
                    verified: true,
                }
            })
            .collect();
        self.node.add_contacts(&nodes_dat::Contents { file_version: 2, bootstrap: false, contacts });
        // Mark contacts as heard from by receiving a pong from the first one so evidence is set.
        if let Some(&(_, first_ip)) = self.contact_ids.first() {
            self.node.received(first_ip, PORT, &kad_messages::pong(PORT), 0, 1);
        }
    }

    fn when_outage_lasts(&mut self, minutes: u64) {
        for _ in 0..minutes {
            *self.time.lock().unwrap() += MINUTE;
            self.node.tick();
        }
    }

    fn when_four_bootstrap_requests_go_unanswered(&mut self) {
        for octet in 10..14 {
            self.node.bootstrap(ipv4::of(20, octet, 0, 1), PORT);
        }
        *self.time.lock().unwrap() += OFFLINE_SILENCE;
        self.node.tick();
    }

    fn when_a_packet_arrives_from(&mut self, ip: u32) {
        self.node.received(ip, PORT, &kad_messages::pong(PORT), 0, 1);
    }

    fn then_network_is_offline(&self, expected: bool) {
        assert_eq!(self.node.is_network_offline(), expected);
    }

    fn then_all_contacts_survive_and_none_are_dead(&self) {
        assert_eq!(self.node.contacts(), self.contact_ids.len());
        for &(id, _) in &self.contact_ids {
            let contact = self.node.table().get(&id).expect("contact kept while offline");
            assert!(contact.contact_type() < kad_contact::DEAD, "contact aged to DEAD while offline");
        }
    }

    fn then_probes_kept_going_out(&self, before: usize) {
        assert!(self.sent.lock().unwrap().len() > before, "expected probe packets while offline");
    }
}

#[test]
fn should_preserve_kad_contacts_and_undo_silence_checks_during_a_local_outage() {
    let mut node = OutageNode::new();
    node.given_live_contacts(&[
        ipv4::of(20, 1, 0, 1),
        ipv4::of(20, 2, 0, 1),
        ipv4::of(20, 3, 0, 1),
        ipv4::of(20, 4, 0, 1),
    ]);

    // Trigger local outage detection via unanswered requests across 4 distinct /24s.
    node.when_four_bootstrap_requests_go_unanswered();
    node.then_network_is_offline(true);

    // Run contact checks for 15 minutes of continuous outage: probes still go out, contacts never expire.
    let probes_before = node.sent.lock().unwrap().len();
    node.when_outage_lasts(15);

    node.then_network_is_offline(true);
    node.then_all_contacts_survive_and_none_are_dead();
    node.then_probes_kept_going_out(probes_before);

    // First valid packet ends the offline phase.
    node.when_a_packet_arrives_from(ipv4::of(20, 1, 0, 1));
    node.then_network_is_offline(false);
}
