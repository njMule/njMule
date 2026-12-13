// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Echoing `KADEMLIA2_RES` responder UDP keys on lookup-owned contacts and requiring valid UDP verify keys on
//! `FIREWALLED2_REQ`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use crate::kad_lab::{KadLab, PORT, Sent, ip};

use std::sync::Arc;
use std::time::{Duration, Instant};

use njmule_engine::kad::kad_contact::KadContact;
use njmule_engine::kad::kad_identity::KadIdentity;
use njmule_engine::kad::kad_node::{KadNode, Settings};
use njmule_engine::kad::lookup::{Kind, Lookup, Requested, Requests};
use njmule_engine::kad::response_times::ResponseTimes;
use njmule_engine::kad::routing_table::RoutingTable;
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::persist::format::nodes_dat::{self, UdpKey};
use njmule_engine::protocol::kad::kad_messages::{self, Answer, Contact, FirewallCheck, Hello, Sender};
use njmule_engine::protocol::packet::opcodes::kad;
use rand::RngExt;

const USER: [u8; 16] = [4; 16];
const PUBLIC_IP: u32 = ip(80, 1, 1, 1);
const PUBLIC_IP_NEW: u32 = ip(81, 2, 2, 2);
const SEED_A: u32 = ip(30, 1, 1, 1);
const SEED_B: u32 = ip(31, 1, 1, 1);
const TARGET_PEER: u32 = ip(40, 1, 1, 1);
const HELLO_PEER: u32 = ip(50, 1, 1, 1);

struct KeyLab {
    lab: KadLab,
    identity: KadIdentity,
    node: KadNode,
    file_hash: [u8; 16],
    target: UInt128,
    target_contact: Contact,
}

impl KeyLab {
    fn new() -> Self {
        let mut lab = KadLab::new();
        let identity = KadIdentity::load_or_create(lab.dir.path(), &mut lab.random).unwrap();
        let node = lab.node(Settings::new(4662, USER, 3, Arc::new(|_| false), Arc::new(|_| false)));
        let file_hash: [u8; 16] = lab.random.random();
        let target = UInt128::from_big_endian(file_hash);
        let target_contact = Contact { id: target, ip: TARGET_PEER, udp_port: PORT, tcp_port: 4662, version: 8 };
        Self { lab, identity, node, file_hash, target, target_contact }
    }

    // Steps.

    fn given_our_public_ip_is_unknown(&self) {
        assert_eq!(self.node.public_ip(), 0);
    }

    fn given_the_node_knows_its_public_ip_and_is_open(&mut self) {
        for helper in [ip(21, 1, 1, 1), ip(22, 1, 1, 1)] {
            let hello = Hello { sender: Sender { id: self.random_id(), tcp_port: 4662, version: 8 }, tags: Vec::new() };
            self.node.received(helper, PORT, &hello.encode(false).unwrap(), 0, 0x1111);
            self.node.received(helper, PORT, &kad_messages::firewall_answer(PUBLIC_IP), 0, 0x1111);
            self.node.reachable_confirmed(helper);
        }
        assert_eq!(self.node.public_ip(), PUBLIC_IP);
        assert!(!self.node.is_firewalled());
        self.lab.take_sent();
    }

    fn given_two_seed_contacts_far_from_the_file(&mut self) {
        for seed in [SEED_A, SEED_B] {
            let id = self.target ^ UInt128(u128::from(0x8000_0000u32) << 96 | u128::from(seed));
            self.node.add_contacts(&contents(record(id, seed)));
        }
    }

    fn given_a_table_contact_at_the_file_without_a_udp_key(&mut self) {
        self.node.add_contacts(&contents(record(self.target, TARGET_PEER)));
    }

    fn given_a_source_publish_started(&mut self) {
        assert!(self.node.publish_source(self.file_hash, 5000));
    }

    fn when_both_seeds_refer_the_target_and_the_target_answers_with_sender_key(&mut self, sender_key: u32) {
        let referral = Answer { target: self.target, contacts: vec![self.target_contact] }.encode().unwrap();
        self.node.received(SEED_A, PORT, &referral, 0, 0x2001);
        self.node.received(SEED_B, PORT, &referral, 0, 0x2002);
        let empty = Answer { target: self.target, contacts: Vec::new() }.encode().unwrap();
        self.node.received(TARGET_PEER, PORT, &empty, 0, sender_key);
        self.lab.advance(Duration::from_secs(4));
        self.node.tick();
    }

    fn when_the_table_contact_answers_the_lookup_with_sender_key(&mut self, sender_key: u32) {
        let empty = Answer { target: self.target, contacts: Vec::new() }.encode().unwrap();
        self.node.received(TARGET_PEER, PORT, &empty, 0, sender_key);
        self.lab.advance(Duration::from_secs(4));
        self.node.tick();
    }

    fn when_a_firewall_check_comes_from(&mut self, from: u32, receiver_key: u32, sender_key: u32) {
        let check = FirewallCheck { tcp_port: 5000, user_hash: self.random_id(), connect_options: 1 }.encode();
        self.node.received(from, PORT, &check, receiver_key, sender_key);
    }

    fn when_a_node_says_hello(&mut self, from: u32, sender_key: u32) {
        let hello = Hello { sender: Sender { id: self.random_id(), tcp_port: 4662, version: 8 }, tags: Vec::new() };
        self.node.received(from, PORT, &hello.encode(false).unwrap(), 0, sender_key);
    }

    fn then_the_source_publish_to_has_receiver_key(&self, dest: u32, expected_key: u32) {
        let sent = self.last_sent(dest, kad::PUBLISH_SOURCE_REQ).expect("PUBLISH_SOURCE_REQ sent");
        assert_eq!(sent.receiver_key, expected_key);
    }

    fn then_the_routing_table_contact_for_the_target_has_no_udp_key(&self) {
        if let Some(contact) = self.node.table().get(&self.target) {
            assert_eq!(contact.udp_key(), UdpKey::default(), "KADEMLIA2_RES must not mutate routing table keys");
            assert!(!contact.is_verified(), "KADEMLIA2_RES must not mark routing table contacts verified");
        }
    }

    fn then_no_firewall_answer_or_tcp_check_was_triggered(&self) {
        assert!(
            self.lab.sent().iter().all(|sent| sent.packet.opcode() != kad::FIREWALLED_RES),
            "unkeyed FIREWALLED2_REQ must not be answered"
        );
        assert!(self.lab.checks.reaches.lock().unwrap().is_empty(), "unkeyed FIREWALLED2_REQ must not dial TCP");
    }

    fn then_no_firewall_check_was_sent_to(&self, dest: u32) {
        assert!(self.last_sent(dest, kad::FIREWALLED2_REQ).is_none());
        assert!(!self.node.awaits_connection_from(dest));
    }

    fn then_the_firewall_check_to_echoes_receiver_key(&self, dest: u32, expected_key: u32) {
        let sent = self.last_sent(dest, kad::FIREWALLED2_REQ).expect("FIREWALLED2_REQ sent");
        assert_eq!(sent.receiver_key, expected_key);
        assert!(self.node.awaits_connection_from(dest));
    }

    // Helpers.

    fn last_sent(&self, dest: u32, opcode: u8) -> Option<Sent> {
        self.lab.sent().into_iter().rev().find(|sent| sent.ip == dest && sent.packet.opcode() == opcode)
    }

    fn random_id(&mut self) -> UInt128 {
        UInt128::random(&mut self.lab.random)
    }
}

struct RecordingRequests {
    keys: Vec<(UInt128, UdpKey)>,
}

impl Requests for RecordingRequests {
    fn ask(&mut self, _: UInt128, _: Kind, _: &Contact, _: u8) {}

    fn request(&mut self, _: UInt128, _: Kind, _: &Contact) -> Requested {
        Requested::Sent
    }

    fn request_with_key(&mut self, _: UInt128, _: Kind, contact: &Contact, responder_key: UdpKey) -> Requested {
        self.keys.push((contact.id, responder_key));
        Requested::Sent
    }
}

struct LookupKeyScenario {
    now: Instant,
    seed: Contact,
    closer: Contact,
    lookup: Lookup,
    times: ResponseTimes,
    requests: RecordingRequests,
}

impl LookupKeyScenario {
    fn new() -> Self {
        let now = Instant::now();
        let own = UInt128(1);
        let target = UInt128(0x1000);
        let seed_id = target ^ UInt128(0x0200_0000u128 << 96);
        let closer_id = target ^ UInt128(1);
        let mut table = RoutingTable::new(own, |_| false);
        let mut seed_contact = KadContact::new(seed_id, SEED_A, PORT, 4662, 8, now);
        seed_contact.set_verified(true);
        table.add(seed_contact, false, UdpKey::default(), PUBLIC_IP, now);
        let mut lookup = Lookup::new(target, Kind::StoreSource, Arc::new(|_| false), now);
        let mut requests = RecordingRequests { keys: Vec::new() };
        lookup.start(&table, &mut requests);
        let seed = Contact { id: seed_id, ip: SEED_A, udp_port: PORT, tcp_port: 4662, version: 8 };
        let closer = Contact { id: closer_id, ip: TARGET_PEER, udp_port: PORT, tcp_port: 4662, version: 8 };
        Self { now, seed, closer, lookup, times: ResponseTimes::new(), requests }
    }

    fn given_the_seed_referred_the_closer_contact(&mut self) {
        self.now += Duration::from_secs(1);
        self.lookup.answered_with_key(
            self.seed.ip,
            self.seed.udp_port,
            &[self.closer],
            UdpKey { key: 0x9999, ip: PUBLIC_IP },
            self.now,
            &mut self.times,
            &mut self.requests,
        );
    }

    fn when_the_closer_contact_answers_with(&mut self, key: UdpKey) {
        self.now += Duration::from_secs(1);
        self.lookup.answered_with_key(
            self.closer.ip,
            self.closer.udp_port,
            &[],
            key,
            self.now,
            &mut self.times,
            &mut self.requests,
        );
    }

    fn when_the_lookup_finishes_sending(&mut self) {
        self.now += Duration::from_secs(125);
        self.lookup.tick(self.now, &self.times, &mut self.requests);
    }

    fn then_the_seed_has_no_responder_key(&self) {
        assert_eq!(self.lookup.responder_key(self.seed.id), UdpKey::default());
    }

    fn then_the_closer_contact_has_responder_key(&self, expected: UdpKey) {
        assert_eq!(self.lookup.responder_key(self.closer.id), expected);
    }

    fn then_the_request_to_the_closer_contact_carried(&self, expected: UdpKey) {
        let carried = self.requests.keys.iter().find(|(id, _)| *id == self.closer.id).map(|(_, k)| *k);
        assert_eq!(carried, Some(expected));
    }
}

fn record(id: UInt128, addr: u32) -> nodes_dat::Contact {
    nodes_dat::Contact {
        id,
        ip: addr,
        udp_port: PORT,
        tcp_port: 4662,
        version: 8,
        contact_type: 0,
        udp_key: UdpKey::default(),
        verified: true,
    }
}

fn contents(contact: nodes_dat::Contact) -> nodes_dat::Contents {
    nodes_dat::Contents { file_version: 2, bootstrap: false, contacts: vec![contact] }
}

#[test]
fn should_echo_the_lookup_responder_udp_key_on_source_publish_for_a_lookup_owned_contact() {
    let mut lab = KeyLab::new();
    lab.given_the_node_knows_its_public_ip_and_is_open();
    lab.given_two_seed_contacts_far_from_the_file();
    lab.given_a_source_publish_started();

    lab.when_both_seeds_refer_the_target_and_the_target_answers_with_sender_key(0xDEAD_BEEF);

    lab.then_the_source_publish_to_has_receiver_key(TARGET_PEER, 0xDEAD_BEEF);
    lab.then_the_routing_table_contact_for_the_target_has_no_udp_key();
}

#[test]
fn should_not_attach_a_res_key_to_a_contact_borrowed_from_the_routing_table() {
    let mut lab = KeyLab::new();
    lab.given_the_node_knows_its_public_ip_and_is_open();
    lab.given_a_table_contact_at_the_file_without_a_udp_key();
    lab.given_a_source_publish_started();

    lab.when_the_table_contact_answers_the_lookup_with_sender_key(0xCAFE_BABE);

    lab.then_the_source_publish_to_has_receiver_key(TARGET_PEER, 0);
}

#[test]
fn should_keep_the_first_responder_key_and_replace_a_stale_key_after_a_public_ip_change() {
    let mut scenario = LookupKeyScenario::new();
    scenario.given_the_seed_referred_the_closer_contact();
    scenario.then_the_seed_has_no_responder_key();

    scenario.when_the_closer_contact_answers_with(UdpKey { key: 0x1111, ip: PUBLIC_IP });
    scenario.when_the_closer_contact_answers_with(UdpKey { key: 0x2222, ip: PUBLIC_IP });
    scenario.then_the_closer_contact_has_responder_key(UdpKey { key: 0x1111, ip: PUBLIC_IP });

    scenario.when_the_closer_contact_answers_with(UdpKey::default());
    scenario.then_the_closer_contact_has_responder_key(UdpKey { key: 0x1111, ip: PUBLIC_IP });

    scenario.when_the_closer_contact_answers_with(UdpKey { key: 0x3333, ip: PUBLIC_IP_NEW });
    scenario.then_the_closer_contact_has_responder_key(UdpKey { key: 0x3333, ip: PUBLIC_IP_NEW });

    scenario.when_the_lookup_finishes_sending();
    scenario.then_the_request_to_the_closer_contact_carried(UdpKey { key: 0x3333, ip: PUBLIC_IP_NEW });
}

#[test]
fn should_drop_a_firewall_check_without_a_valid_receiver_key() {
    let mut lab = KeyLab::new();
    let wrong_key = lab.identity.verify_key(ip(62, 1, 1, 1)).wrapping_add(1).max(1);

    lab.when_a_firewall_check_comes_from(ip(60, 1, 1, 1), 0, 0);
    lab.when_a_firewall_check_comes_from(ip(61, 1, 1, 1), 0, 0x1234);
    lab.when_a_firewall_check_comes_from(ip(62, 1, 1, 1), wrong_key, 0x1234);

    lab.then_no_firewall_answer_or_tcp_check_was_triggered();
}

#[test]
fn should_skip_sending_a_firewall_check_when_a_hello_carries_no_udp_key() {
    let mut lab = KeyLab::new();

    lab.when_a_node_says_hello(HELLO_PEER, 0);

    lab.then_no_firewall_check_was_sent_to(HELLO_PEER);
}

#[test]
fn should_echo_the_hello_sender_key_on_a_firewall_check_even_before_our_public_ip_is_known() {
    let mut lab = KeyLab::new();
    lab.given_our_public_ip_is_unknown();

    lab.when_a_node_says_hello(HELLO_PEER, 0xBEEF_CAFE);

    lab.then_the_firewall_check_to_echoes_receiver_key(HELLO_PEER, 0xBEEF_CAFE);
}
