// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is asked of eD2K servers to meet a firewalled client while we are firewalled too, and what is made of what they
//! say, over each way and from one way to the next.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use njmule_engine::peer::server_nat::{
    Action, CALLER_GAP, CALLER_WAIT, Dials, Home, INTRODUCTION_WAIT, KEEPALIVE, MAX_MEETINGS, Meeting, Now,
    REGISTRY_PORT, REGISTRY_SILENCE, ServerNat, Target, WAY_TIMEOUT,
};
use njmule_engine::protocol::ed2k::server_messages::{
    TCP_LOWID_HOLEPUNCH, TCP_NAT_CALLBACK, TCP_NAT_PR_V4, TCP_NAT_WAKE, TCP_NATT_EXTENSION,
};
use njmule_engine::protocol::ed2k::server_nat_messages::{
    HolePunchFail, HolePunchInfo, HolePunchRequest, HolePunchRole, NatCallbackRequest, NatCallbackRequested, NatWake,
    PrNatMessage, ServerNatTags, ServerNattKeepAlive,
};
use njmule_engine::protocol::packet::opcodes::{server, server_udp};
use njmule_engine::server::server_route::ServerRoute;

const OURS: [u8; 16] = [0x11; 16];
const THEIRS: [u8; 16] = [0x22; 16];
const OTHER: [u8; 16] = [0x33; 16];
const TOKEN: [u8; 16] = [0x44; 16];
const SERVER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 1), 4661);
const ELSEWHERE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(203, 0, 113, 2), 5000);
const PEER: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 7), 40_000);
const OUR_ID: u32 = 1001;
const THEIR_ID: u32 = 2001;
const UDP_PORT: u16 = 4672;
const KEY: u32 = 0x1234_5678;
const SECOND: Duration = Duration::from_secs(1);

#[test]
fn should_ask_a_hole_punching_server_right_after_a_keepalive_until_it_answers() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);

    test.when_the_client_is_asked_for_over_seconds(35);

    test.then_it_was_asked_by_hole_punching(3);
    test.then_each_request_came_right_after_a_keepalive();
}

#[test]
fn should_meet_the_client_where_a_hole_punching_server_says() {
    for (peer_id, hash) in [(Some(THEIR_ID), None), (None, Some(THEIRS)), (None, None)] {
        let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
        test.given_the_client_is_asked_for(hash);

        test.when_the_server_introduces(peer_id, None, HolePunchRole::Initiator);

        test.then_it_is_met(Some(THEIR_ID), Some(THEIRS), Dials::First);
    }
}

#[test]
fn should_open_the_connection_only_when_the_server_rules_so() {
    for (role, dials) in [(HolePunchRole::Initiator, Dials::First), (HolePunchRole::Responder, Dials::Never)] {
        let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH | TCP_NATT_EXTENSION);
        test.given_the_client_is_asked_for(None);

        test.when_the_server_introduces(Some(THEIR_ID), Some(1), role);

        test.then_it_is_met(Some(THEIR_ID), Some(THEIRS), dials);
    }
}

#[test]
fn should_wait_for_a_client_that_asked_for_us() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);

    test.when_the_server_introduces(Some(THEIR_ID), None, HolePunchRole::Responder);

    test.then_it_is_met(None, Some(THEIRS), Dials::Later);
}

#[test]
fn should_give_up_a_client_whose_id_is_another_ones_now() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_client_is_asked_for(Some(OTHER));

    test.when_the_server_introduces(Some(THEIR_ID), None, HolePunchRole::Initiator);

    test.then_nobody_is_met();
    test.then_the_client_is_out_of_reach();
}

#[test]
fn should_send_the_keepalive_the_server_asks_for() {
    let token = ServerNatTags { token: Some(TOKEN), ..ServerNatTags::default() };
    let cases = [
        (ServerNatTags::default(), ServerNattKeepAlive::Plain(OURS)),
        (token, ServerNattKeepAlive::Token { user_hash: OURS, token: TOKEN }),
        (ServerNatTags { proof_required: true, ..token }, ServerNattKeepAlive::proof(OURS, &TOKEN, 1)),
    ];
    for (tags, expected) in cases {
        let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
        test.given_the_server_asks_for(tags);

        test.when_seconds_pass(1);

        test.then_the_keepalives_are(&[expected]);
    }
}

#[test]
fn should_never_prove_itself_twice_with_the_same_number() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_server_asks_for(ServerNatTags { token: Some(TOKEN), proof_required: true, registry_port: None });

    test.when_seconds_pass(2 * KEEPALIVE.as_secs() + 1);

    let proofs: Vec<_> = (1..=3).map(|counter| ServerNattKeepAlive::proof(OURS, &TOKEN, counter)).collect();
    test.then_the_keepalives_are(&proofs);
}

#[test]
fn should_register_until_the_registry_answers_then_keep_the_registration() {
    let mut test = Introduced::at(TCP_NAT_PR_V4);
    test.given_seconds_passed(11);
    test.given_the_registry_says(PrNatMessage::RegisterAckV4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 5559)));
    test.given_the_registry_heard_so_far(&[
        (REGISTRY_PORT, PrNatMessage::Register(OURS)),
        (REGISTRY_PORT, PrNatMessage::Register(OURS)),
        (REGISTRY_PORT, PrNatMessage::Register(OURS)),
    ]);

    test.when_seconds_pass(KEEPALIVE.as_secs());

    test.then_the_registry_heard(&[(5559, PrNatMessage::KeepAlive)]);
}

#[test]
fn should_register_again_with_a_registry_that_fell_silent() {
    let mut test = Introduced::at(TCP_NAT_PR_V4);
    test.given_seconds_passed(1);
    test.given_the_registry_says(PrNatMessage::RegisterAckV4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 5559)));
    test.given_the_registry_heard_so_far(&[(REGISTRY_PORT, PrNatMessage::Register(OURS))]);

    test.when_seconds_pass(REGISTRY_SILENCE.as_secs());

    test.then_the_registry_heard(&[(5559, PrNatMessage::KeepAlive), (REGISTRY_PORT, PrNatMessage::Register(OURS))]);
}

#[test]
fn should_register_with_a_server_that_wakes_us_only_then() {
    let mut test = Introduced::at(TCP_NAT_PR_V4 | TCP_NAT_WAKE);
    test.given_seconds_passed(30);
    test.given_the_registry_heard_so_far(&[]);

    test.when_the_server_wakes_us(NatWake::FAMILY_IPV4);

    test.then_the_registry_heard(&[(REGISTRY_PORT, PrNatMessage::Register(OURS))]);
}

#[test]
fn should_ask_the_registry_at_the_port_the_server_names() {
    let mut test = Introduced::at(TCP_NAT_WAKE);
    test.given_the_server_asks_for(ServerNatTags { registry_port: Some(2100), ..ServerNatTags::default() });

    test.when_the_client_is_asked_for_with(Some(THEIRS));

    let asked = PrNatMessage::Sync2 { our_hash: OURS, conn_ack: 0, peer_hash: THEIRS };
    test.then_the_registry_heard(&[(2100, PrNatMessage::Register(OURS)), (2100, asked)]);
}

#[test]
fn should_meet_the_client_the_registry_names() {
    let (ip, udp_port) = (*PEER.ip(), PEER.port());
    let answers = [
        PrNatMessage::Sync { ip, udp_port, conn_ack: 0, peer_hash: Some(THEIRS) },
        PrNatMessage::Sync { ip, udp_port, conn_ack: 0, peer_hash: None },
        PrNatMessage::SyncEx { ip, udp_port, conn_ack: 0, peer_hash: THEIRS },
    ];
    for answer in answers {
        let mut test = Introduced::at(TCP_NAT_WAKE);
        test.given_the_client_is_asked_for(Some(THEIRS));

        test.when_the_registry_says(answer);

        test.then_it_is_met(Some(THEIR_ID), Some(THEIRS), Dials::First);
    }
}

#[test]
fn should_take_the_registry_only_from_our_server() {
    let mut test = Introduced::at(TCP_NAT_WAKE);
    test.given_the_client_is_asked_for(Some(THEIRS));

    test.when_another_server_says(PrNatMessage::SyncEx {
        ip: *PEER.ip(),
        udp_port: PEER.port(),
        conn_ack: 0,
        peer_hash: THEIRS,
    });

    test.then_nobody_is_met();
}

#[test]
fn should_ask_for_a_callback_once_the_server_gave_its_key() {
    let mut test = Introduced::at(TCP_NAT_CALLBACK);
    test.given_the_server_gave_no_key();
    test.given_the_client_is_asked_for(None);
    test.given_the_key_was_asked_for_once();

    test.when_the_server_gives_its_key_and_seconds_pass(1);

    test.then_the_callbacks_asked_for_are(&[NatCallbackRequest::SameServer { target_id: THEIR_ID, our_id: OUR_ID }]);
}

#[test]
fn should_ask_for_callbacks_only_of_servers_and_clients_that_take_them() {
    let mut short = Introduced::at(TCP_NAT_CALLBACK);
    short.given_the_server_did_not_take_our_callbacks();
    let even = Target { server: SERVER, low_id: THEIR_ID + 1 };

    for (mut test, target) in [(short, TARGET), (Introduced::at(TCP_NAT_CALLBACK), even)] {
        test.when_it_is_asked_for(target);

        test.then_no_way_leads_to_it();
    }
}

#[test]
fn should_meet_the_client_that_answers_our_callback() {
    let mut test = Introduced::at(TCP_NAT_CALLBACK);
    test.given_the_client_is_asked_for(None);

    test.when_the_server_passes_on_a_callback_of(THEIR_ID, Some(THEIRS));

    test.then_it_is_met(Some(THEIR_ID), Some(THEIRS), Dials::First);
}

#[test]
fn should_answer_a_callback_with_one_of_ours() {
    let mut test = Introduced::at(TCP_NAT_CALLBACK);

    test.when_the_server_passes_on_a_callback_of(THEIR_ID, None);

    test.then_it_is_met(None, None, Dials::Later);
    test.then_the_callbacks_asked_for_are(&[NatCallbackRequest::SameServer { target_id: THEIR_ID, our_id: OUR_ID }]);
}

#[test]
fn should_let_an_extended_server_introduce_the_client_before_it_answers_with_a_callback() {
    let flags = TCP_NAT_CALLBACK | TCP_LOWID_HOLEPUNCH | TCP_NATT_EXTENSION;
    let reply = NatCallbackRequest::SameServer { target_id: THEIR_ID, our_id: OUR_ID };
    for (introduced, replies) in [(true, vec![]), (false, vec![reply])] {
        let mut test = Introduced::at(flags);
        test.given_the_server_passed_on_a_callback_of(THEIR_ID);
        if introduced {
            test.given_the_server_introduced_it();
        }

        test.when_seconds_pass(INTRODUCTION_WAIT.as_secs() + 1);

        test.then_the_callbacks_asked_for_are(&replies);
    }
}

#[test]
fn should_tell_an_extended_server_our_port_three_times_once_it_wakes_us() {
    let mut test = Introduced::at(TCP_NAT_CALLBACK | TCP_NATT_EXTENSION);
    test.given_the_server_passed_on_a_callback_of(0);

    test.when_seconds_pass(5);

    test.then_the_keepalives_are(&[ServerNattKeepAlive::Plain(OURS); 3]);
    test.then_the_callbacks_asked_for_are(&[]);
}

#[test]
fn should_ignore_our_own_id_in_a_callback() {
    let mut test = Introduced::at(TCP_NAT_CALLBACK);

    test.when_the_server_passes_on_a_callback_of(OUR_ID, None);

    test.then_nobody_is_met();
}

#[test]
fn should_ask_the_clients_own_server_when_it_takes_requests_from_others() {
    let mut test = Introduced::at(0);
    test.given_the_other_server_takes_requests_from_others();

    test.when_it_is_asked_for(FOREIGN);

    let asked = NatCallbackRequest::Foreign { target_id: THEIR_ID, crypt_options: 1, our_hash: OURS };
    test.then_the_callbacks_asked_for_are(&[asked]);
    test.then_they_went_to(ELSEWHERE);
}

#[test]
fn should_meet_a_client_of_another_server_only_when_that_server_answers() {
    for (from, met) in [(*ELSEWHERE.ip(), 1), (Ipv4Addr::new(203, 0, 113, 99), 0)] {
        let mut test = Introduced::at(0);
        test.given_the_other_server_takes_requests_from_others();
        test.given_it_is_asked_for(FOREIGN);

        test.when_a_server_passes_on_a_callback(from, THEIR_ID, Some(THEIRS));

        test.then_so_many_are_met(met);
    }
}

#[test]
fn should_go_from_one_way_to_the_next_until_none_is_left() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH | TCP_NAT_WAKE | TCP_NAT_CALLBACK);
    test.given_the_client_is_asked_for(Some(THEIRS));
    test.given_the_server_cannot_punch_holes();
    test.given_the_registry_says(PrNatMessage::Failed { reason: 1, peer_hash: THEIRS });
    test.given_it_was_asked_over_all_three_ways();

    test.when_seconds_pass(WAY_TIMEOUT.as_secs());

    test.then_the_client_is_out_of_reach();
    test.then_it_is_not_asked_for_again();
}

#[test]
fn should_try_the_next_way_when_one_stays_silent() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH | TCP_NAT_CALLBACK);
    test.given_the_client_is_asked_for(None);

    test.when_seconds_pass(WAY_TIMEOUT.as_secs());

    test.then_the_callbacks_asked_for_are(&[NatCallbackRequest::SameServer { target_id: THEIR_ID, our_id: OUR_ID }]);
}

#[test]
fn should_not_ask_again_for_a_client_it_could_not_connect_with() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_client_is_asked_for(None);
    test.given_the_server_introduced_it();

    test.when_no_connection_opens();

    test.then_the_client_is_out_of_reach();
    test.then_it_is_not_asked_for_again();
}

#[test]
fn should_ask_again_for_a_client_it_connected_with() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_client_is_asked_for(None);
    test.given_the_server_introduced_it();

    test.when_the_connection_opens();

    test.then_it_is_asked_for_again();
}

#[test]
fn should_take_few_introductions_from_one_address_and_none_twice() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_server_introduced_it();
    test.given_it_is_met_once();

    for (wait, port, hash, met) in [
        // Said again, and another client of the same address too soon, then later.
        (Duration::ZERO, PEER.port(), THEIRS, 0),
        (SECOND, PEER.port() + 1, OTHER, 0),
        (CALLER_GAP, PEER.port() + 1, OTHER, 1),
        (CALLER_WAIT, PEER.port(), THEIRS, 1),
    ] {
        test.when_another_introduction_comes(wait, port, hash);

        test.then_so_many_are_met(met);
    }
}

#[test]
fn should_meet_so_many_clients_at_once_at_most() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);

    test.when_so_many_clients_are_asked_for(MAX_MEETINGS + 1);

    test.then_so_many_were_asked_for(MAX_MEETINGS);
}

#[test]
fn should_forget_its_clients_with_the_session() {
    let mut test = Introduced::at(TCP_LOWID_HOLEPUNCH);
    test.given_the_client_is_asked_for(None);

    test.when_the_session_ends();

    test.then_the_client_is_out_of_reach();
    test.then_nothing_is_sent_any_more();
}

const TARGET: Target = Target { server: SERVER, low_id: THEIR_ID };
const FOREIGN: Target = Target { server: ELSEWHERE, low_id: THEIR_ID };

/// Us with a low ID on a server with some of the ways, and a clock of our own.
struct Introduced {
    nat: ServerNat,
    home: Home,
    at: Instant,
    key: u32,
    foreign: bool,
    actions: Vec<Action>,
    asked: Vec<bool>,
}

impl Introduced {
    fn at(flags: u32) -> Self {
        let at = Instant::now();
        let home = Home { server: SERVER, flags, our_id: OUR_ID, took_callbacks: true };
        let mut nat = ServerNat::new(OURS);
        nat.logged_in(Some(home), at);
        Self { nat, home, at, key: KEY, foreign: false, actions: Vec::new(), asked: Vec::new() }
    }

    fn with<T>(&mut self, work: impl FnOnce(&mut ServerNat, &Now<'_>) -> T) -> T {
        let (key, foreign) = (self.key, self.foreign);
        let now = Now {
            at: self.at,
            udp_port: UDP_PORT,
            crypt_options: 1,
            sealed: &|server| (key != 0).then_some(ServerRoute { target: SocketAddr::V4(server), key }),
            takes_foreign: &|server| foreign && server == ELSEWHERE,
        };
        let done = work(&mut self.nat, &now);
        self.actions.extend(self.nat.take_actions());
        done
    }

    fn given_the_client_is_asked_for(&mut self, hash: Option<[u8; 16]>) {
        assert!(self.with(|nat, now| nat.ask(TARGET, hash, now)));
    }

    fn given_it_is_asked_for(&mut self, target: Target) {
        assert!(self.with(|nat, now| nat.ask(target, None, now)));
    }

    fn given_the_server_asks_for(&mut self, tags: ServerNatTags) {
        self.with(|nat, now| nat.take_tags(tags, now.at));
    }

    fn given_seconds_passed(&mut self, seconds: u64) {
        self.when_seconds_pass(seconds);
    }

    fn given_the_registry_says(&mut self, message: PrNatMessage) {
        self.when_the_registry_says(message);
    }

    fn given_the_registry_heard_so_far(&mut self, expected: &[(u16, PrNatMessage)]) {
        self.then_the_registry_heard(expected);
        self.actions.clear();
    }

    fn given_the_server_gave_no_key(&mut self) {
        self.key = 0;
    }

    fn given_the_key_was_asked_for_once(&mut self) {
        self.when_seconds_pass(3);
        assert_eq!(self.actions, [Action::AskKey(SERVER)]);
        self.actions.clear();
    }

    fn given_the_server_did_not_take_our_callbacks(&mut self) {
        self.home.took_callbacks = false;
        let home = self.home;
        self.with(|nat, now| nat.logged_in(Some(home), now.at));
    }

    fn given_the_other_server_takes_requests_from_others(&mut self) {
        self.foreign = true;
    }

    fn given_the_server_passed_on_a_callback_of(&mut self, id: u32) {
        self.when_the_server_passes_on_a_callback_of(id, None);
    }

    fn given_the_server_introduced_it(&mut self) {
        self.when_the_server_introduces(Some(THEIR_ID), None, HolePunchRole::Initiator);
    }

    fn given_it_is_met_once(&mut self) {
        self.then_so_many_are_met(1);
    }

    fn given_the_server_cannot_punch_holes(&mut self) {
        let failed = HolePunchFail { target_id: THEIR_ID, reason: 5 };
        self.with(|nat, now| nat.hole_punch_failed(&failed, now));
    }

    fn given_it_was_asked_over_all_three_ways(&mut self) {
        self.then_it_was_asked_by_hole_punching(1);
        assert!(self.registry().iter().any(|(_, message)| matches!(message, PrNatMessage::Sync2 { .. })));
        assert_eq!(self.callbacks().len(), 1);
        self.actions.clear();
    }

    fn when_the_client_is_asked_for_over_seconds(&mut self, seconds: u64) {
        self.given_the_client_is_asked_for(None);
        self.when_seconds_pass(seconds);
    }

    fn when_the_client_is_asked_for_with(&mut self, hash: Option<[u8; 16]>) {
        self.given_the_client_is_asked_for(hash);
    }

    fn when_it_is_asked_for(&mut self, target: Target) {
        let asked = self.with(|nat, now| nat.ask(target, None, now));
        self.asked.push(asked);
    }

    fn when_so_many_clients_are_asked_for(&mut self, count: usize) {
        for at in 0..count {
            self.when_it_is_asked_for(Target { server: SERVER, low_id: THEIR_ID + u32::try_from(at).unwrap() });
        }
    }

    // One tick a second, as the engine gives.
    fn when_seconds_pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.with(|nat, now| nat.tick(now));
            self.at += SECOND;
        }
        self.with(|nat, now| nat.tick(now));
    }

    fn when_the_server_gives_its_key_and_seconds_pass(&mut self, seconds: u64) {
        self.key = KEY;
        self.when_seconds_pass(seconds);
    }

    fn when_the_server_introduces(&mut self, peer_id: Option<u32>, peer_crypt: Option<u8>, role: HolePunchRole) {
        let info = HolePunchInfo {
            peer_ip: u32::from(*PEER.ip()),
            peer_tcp_port: 4662,
            peer_udp_port: PEER.port(),
            peer_hash: THEIRS,
            role,
            peer_id,
            peer_crypt,
            own_endpoint: None,
        };
        self.with(|nat, now| nat.hole_punch_info(&info, now));
    }

    fn when_another_introduction_comes(&mut self, wait: Duration, port: u16, hash: [u8; 16]) {
        self.at += wait;
        self.actions.clear();
        let info = HolePunchInfo {
            peer_ip: u32::from(*PEER.ip()),
            peer_tcp_port: 4662,
            peer_udp_port: port,
            peer_hash: hash,
            role: HolePunchRole::Responder,
            peer_id: Some(THEIR_ID + 2),
            peer_crypt: None,
            own_endpoint: None,
        };
        self.with(|nat, now| nat.hole_punch_info(&info, now));
    }

    fn when_the_server_wakes_us(&mut self, families: u8) {
        self.with(|nat, _| nat.wake(NatWake { families }));
    }

    fn when_the_registry_says(&mut self, message: PrNatMessage) {
        let from = SocketAddr::from((*SERVER.ip(), REGISTRY_PORT));
        self.with(|nat, now| nat.registry(from, &message, now));
    }

    fn when_another_server_says(&mut self, message: PrNatMessage) {
        let from = SocketAddr::from((*ELSEWHERE.ip(), REGISTRY_PORT));
        self.with(|nat, now| nat.registry(from, &message, now));
    }

    fn when_the_server_passes_on_a_callback_of(&mut self, id: u32, hash: Option<[u8; 16]>) {
        self.when_a_server_passes_on_a_callback(*SERVER.ip(), id, hash);
    }

    fn when_a_server_passes_on_a_callback(&mut self, from: Ipv4Addr, id: u32, user_hash: Option<[u8; 16]>) {
        let notice = NatCallbackRequested {
            ip: u32::from(*PEER.ip()),
            udp_port: PEER.port(),
            requester_id: id,
            flags: 0,
            user_hash,
        };
        self.with(|nat, now| nat.callback(from, &notice, now));
    }

    fn when_no_connection_opens(&mut self) {
        self.with(|nat, _| nat.met(TARGET, false));
    }

    fn when_the_connection_opens(&mut self) {
        self.with(|nat, _| nat.met(TARGET, true));
    }

    fn when_the_session_ends(&mut self) {
        self.actions.clear();
        self.with(|nat, now| nat.logged_in(None, now.at));
    }

    fn meetings(&self) -> Vec<Meeting> {
        self.actions
            .iter()
            .filter_map(|a| if let Action::Meet(meeting) = a { Some(*meeting) } else { None })
            .collect()
    }

    fn registry(&self) -> Vec<(u16, PrNatMessage)> {
        let sent = |action: &Action| match action {
            Action::Registry(to, message) => Some((to.port(), *message)),
            _ => None,
        };
        self.actions.iter().filter_map(sent).collect()
    }

    // Each obfuscated, and where it went.
    fn callbacks(&self) -> Vec<(SocketAddr, NatCallbackRequest)> {
        let sent = |action: &Action| match action {
            Action::Datagram(route, packet) if packet.opcode() == server_udp::NAT_CALLBACKREQUEST => {
                assert_eq!(route.key, KEY);
                Some((route.target, NatCallbackRequest::decode(packet).unwrap()))
            }
            _ => None,
        };
        self.actions.iter().filter_map(sent).collect()
    }

    fn hole_punches(&self) -> Vec<HolePunchRequest> {
        let sent = |action: &Action| match action {
            Action::Session(packet) if packet.opcode() == server::LOWID_HOLEPUNCH_REQUEST => {
                Some(HolePunchRequest::decode(packet).unwrap())
            }
            _ => None,
        };
        self.actions.iter().filter_map(sent).collect()
    }

    fn then_it_was_asked_by_hole_punching(&self, times: usize) {
        assert_eq!(self.hole_punches(), vec![HolePunchRequest { target_id: THEIR_ID, udp_port: UDP_PORT }; times]);
    }

    fn then_each_request_came_right_after_a_keepalive(&self) {
        for (at, action) in self.actions.iter().enumerate() {
            if matches!(action, Action::Session(_)) {
                assert!(matches!(&self.actions[at - 1], Action::Datagram(route, packet)
                    if packet.opcode() == server_udp::SERVER_NATT_KEEPALIVE && !route.is_obfuscated()));
            }
        }
    }

    fn then_it_is_met(&self, low_id: Option<u32>, user_hash: Option<[u8; 16]>, dials: Dials) {
        let target = low_id.map(|low_id| Target { server: SERVER, low_id });
        assert_eq!(self.meetings(), [Meeting { target, at: SocketAddr::V4(PEER), user_hash, dials }]);
    }

    fn then_nobody_is_met(&self) {
        assert_eq!(self.meetings(), []);
    }

    fn then_so_many_are_met(&self, count: usize) {
        assert_eq!(self.meetings().len(), count, "{:?}", self.meetings());
    }

    fn then_the_client_is_out_of_reach(&self) {
        assert!(self.actions.contains(&Action::Unreachable(TARGET)), "{:?}", self.actions);
    }

    fn then_it_is_not_asked_for_again(&mut self) {
        assert!(!self.with(|nat, now| nat.ask(TARGET, None, now)));
    }

    fn then_it_is_asked_for_again(&mut self) {
        assert!(self.with(|nat, now| nat.ask(TARGET, None, now)));
    }

    fn then_no_way_leads_to_it(&self) {
        assert_eq!(self.asked, [false]);
    }

    fn then_so_many_were_asked_for(&self, count: usize) {
        assert_eq!(self.asked.iter().filter(|asked| **asked).count(), count);
        assert_eq!(self.hole_punches().len(), count);
    }

    fn then_the_keepalives_are(&self, expected: &[ServerNattKeepAlive]) {
        let sent = |action: &Action| match action {
            Action::Datagram(route, packet) if packet.opcode() == server_udp::SERVER_NATT_KEEPALIVE => {
                assert_eq!(route.target, SocketAddr::from((*SERVER.ip(), SERVER.port() + 4)));
                Some(ServerNattKeepAlive::decode(packet).unwrap())
            }
            _ => None,
        };
        assert_eq!(self.actions.iter().filter_map(sent).collect::<Vec<_>>(), expected);
    }

    fn then_the_registry_heard(&self, expected: &[(u16, PrNatMessage)]) {
        assert_eq!(self.registry(), expected);
    }

    fn then_the_callbacks_asked_for_are(&self, expected: &[NatCallbackRequest]) {
        assert_eq!(self.callbacks().into_iter().map(|(_, asked)| asked).collect::<Vec<_>>(), expected);
    }

    fn then_they_went_to(&self, server: SocketAddrV4) {
        assert!(self.callbacks().iter().all(|(to, _)| *to == SocketAddr::V4(server)));
    }

    fn then_nothing_is_sent_any_more(&mut self) {
        self.actions.clear();
        self.when_seconds_pass(2 * KEEPALIVE.as_secs());
        assert_eq!(self.actions, []);
    }
}
