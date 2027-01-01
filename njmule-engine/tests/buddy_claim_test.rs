// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A firewalled client claims the buddy slot an open one offers, over the connection between them: the buddy links of
//! both, a TCP connection and a clock the test moves.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use njmule_engine::kad::kad_node::{Buddies, BuddyState};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::net::tcp_connection::TcpConnection;
use njmule_engine::peer::buddy_link::{BuddyAction, BuddyLink, CLAIM_WAIT, FAILED_CANDIDATE_COOLDOWN, Relay};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle, Side};
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::ed2k::low_id_messages::Callback;
use njmule_engine::protocol::ed2k::nat_traversal_messages::{FAIL_NO_SUCH_BUDDY, FailureFrame, Rendezvous};
use njmule_engine::protocol::ed2k::server_nat_messages::{BuddyClaim, BuddyRefuseReason};
use njmule_engine::protocol::packet::{Packet, frame_limits};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

const BUDDY_ID: [u8; 16] = [0x77; 16];
const LOOPBACK: u32 = u32::from_be_bytes([127, 0, 0, 1]);
const KAD_PORT: u16 = 4675;
const WAIT: Duration = Duration::from_secs(20);

#[tokio::test]
async fn should_make_buddies_of_two_connected_clients() {
    let mut both = Connected::new().await;

    both.when_the_slot_offered_is_claimed().await;

    both.then_the_claim_is_answered(BuddyClaim::Accept);
    both.then_they_are(BuddyState::Connected, BuddyState::Serving);
    both.then_the_buddy_is_at(LOOPBACK, KAD_PORT);
}

#[tokio::test]
async fn should_relay_callbacks_over_the_connection_claimed() {
    let mut both = Connected::new().await;
    both.given_they_are_buddies().await;

    both.when_a_callback_for_the_firewalled_one_arrives();

    both.then_the_firewalled_one_hears_it().await;
}

#[tokio::test]
async fn should_keep_the_connection_past_the_transfers_on_it() {
    let mut both = Connected::new().await;
    both.given_they_are_buddies().await;

    both.when_a_transfer_ends_on_both_sides();

    both.then_the_connection_stays_open().await;
}

#[tokio::test]
async fn should_close_the_connection_once_no_buddy_is_needed() {
    let mut both = Connected::new().await;
    both.given_they_are_buddies().await;

    both.when_the_firewalled_one_needs_no_buddy();

    both.then_the_connection_closes().await;
}

#[tokio::test]
async fn should_refuse_a_claim_and_say_why() {
    let cases: [(BuddyRefuseReason, Given); 3] = [
        (BuddyRefuseReason::NotEligible, |both| both.eligible = false),
        (BuddyRefuseReason::Busy, |both| both.open.offered(0x0102_0304, 4662, 4672, [0x31; 16], 0)),
        (BuddyRefuseReason::AlreadyServed, |both| {
            let link = both.at_open.clone();
            assert_eq!(both.open.claimed(&link, BUDDY_ID, true), BuddyClaim::Accept);
            both.earlier_answers = 1;
        }),
    ];
    for (reason, given) in cases {
        let mut both = Connected::new().await;
        given(&mut both);

        both.when_the_slot_offered_is_claimed().await;

        both.then_the_claim_is_answered(BuddyClaim::Refuse(reason));
    }
}

#[tokio::test]
async fn should_leave_a_client_that_refused_alone_for_an_hour() {
    let mut both = Connected::new().await;
    both.given_a_claim_was_refused().await;

    for (passed, claims) in [(Duration::ZERO, false), (FAILED_CANDIDATE_COOLDOWN, true)] {
        both.when_time_passes(passed);

        both.then_an_offer_is_claimed(claims);
    }
}

#[tokio::test]
async fn should_give_up_a_claim_nobody_answers() {
    for (passed, state) in
        [(CLAIM_WAIT - Duration::from_secs(1), BuddyState::Connecting), (CLAIM_WAIT, BuddyState::None)]
    {
        let mut both = Connected::new().await;
        both.given_a_claim_without_an_answer();

        both.when_time_passes(passed);

        both.then_they_are(state, BuddyState::None);
    }
}

#[tokio::test]
async fn should_forget_a_claim_when_the_connection_closes() {
    let mut both = Connected::new().await;
    both.given_a_claim_without_an_answer();

    both.when_the_connection_closes();

    both.then_they_are(BuddyState::None, BuddyState::None);
}

#[tokio::test]
async fn should_claim_one_slot_only() {
    let mut both = Connected::new().await;
    both.given_they_are_buddies().await;

    both.when_time_passes(Duration::from_secs(1));

    both.then_an_offer_is_claimed(false);
}

#[tokio::test]
async fn should_tell_who_asks_to_meet_a_client_we_do_not_serve() {
    let mut both = Connected::new().await;

    both.when_a_client_asks_to_meet([0x55; 16]);

    both.then_the_relay_is(&Relay::Refused(FailureFrame { id: [0x55; 16], reason: FAIL_NO_SUCH_BUDDY }));
}

#[tokio::test]
async fn should_not_refuse_who_asks_again_to_meet_a_client_we_serve() {
    let mut both = Connected::new().await;
    both.given_they_are_buddies().await;

    for relay in [Relay::Passed, Relay::Dropped] {
        both.when_a_client_asks_to_meet(BUDDY_ID);

        both.then_the_relay_is(&relay);
    }
}

type Given = fn(&mut Connected);

/// The buddy links of a firewalled client and of an open one, and the connection between them as each has it.
struct Connected {
    firewalled: BuddyLink,
    open: BuddyLink,
    at_firewalled: LinkHandle,
    at_open: LinkHandle,
    to_firewalled: mpsc::UnboundedReceiver<LinkEvent>,
    to_open: mpsc::UnboundedReceiver<LinkEvent>,
    passed: Arc<AtomicU64>,
    eligible: bool,
    // Answers on their way already.
    earlier_answers: usize,
    answer: Option<BuddyClaim>,
    relay: Option<Relay>,
}

impl Connected {
    async fn new() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let (one, other) = tokio::join!(TcpStream::connect(listener.local_addr().unwrap()), listener.accept());
        let (at_firewalled, to_firewalled) = link(one.unwrap());
        let (at_open, to_open) = link(other.unwrap().0);
        let passed = Arc::new(AtomicU64::new(0));
        let buddies = || {
            let (start, passed) = (Instant::now(), Arc::clone(&passed));
            let clock = move || start + Duration::from_secs(passed.load(Ordering::Relaxed));
            BuddyLink::new(Box::new(clock), Box::new(|_| false))
        };
        let (firewalled, open) = (buddies(), buddies());
        Self {
            firewalled,
            open,
            at_firewalled,
            at_open,
            to_firewalled,
            to_open,
            passed,
            eligible: true,
            earlier_answers: 0,
            answer: None,
            relay: None,
        }
    }

    async fn given_they_are_buddies(&mut self) {
        self.when_the_slot_offered_is_claimed().await;
        self.then_the_claim_is_answered(BuddyClaim::Accept);
    }

    async fn given_a_claim_was_refused(&mut self) {
        self.eligible = false;
        self.when_the_slot_offered_is_claimed().await;
    }

    fn given_a_claim_without_an_answer(&mut self) {
        self.then_an_offer_is_claimed(true);
    }

    async fn when_the_slot_offered_is_claimed(&mut self) {
        self.then_an_offer_is_claimed(true);
        let BuddyClaim::Claim(id) = claim_in(&mut self.to_open).await else {
            panic!("a claim first");
        };
        self.open.claimed(&self.at_open, id, self.eligible);
        for _ in 0..self.earlier_answers {
            claim_in(&mut self.to_firewalled).await;
        }
        let answer = claim_in(&mut self.to_firewalled).await;
        self.firewalled.claim_answered(self.at_firewalled.id(), answer == BuddyClaim::Accept);
        self.answer = Some(answer);
    }

    fn when_a_callback_for_the_firewalled_one_arrives(&mut self) {
        assert!(self.open.relay(UInt128::from_big_endian(BUDDY_ID), UInt128::ZERO, 0x0506_0708, 4711));
    }

    fn when_a_transfer_ends_on_both_sides(&self) {
        for link in [&self.at_firewalled, &self.at_open] {
            link.set_timeout(Duration::from_millis(50));
            link.done();
        }
    }

    fn when_the_firewalled_one_needs_no_buddy(&mut self) {
        self.firewalled.release();
    }

    fn when_time_passes(&mut self, by: Duration) {
        self.passed.fetch_add(by.as_secs(), Ordering::Relaxed);
        self.firewalled.tick();
        self.open.tick();
    }

    fn when_the_connection_closes(&mut self) {
        self.firewalled.closed(self.at_firewalled.id(), None);
    }

    fn when_a_client_asks_to_meet(&mut self, buddy_id: [u8; 16]) {
        let rendezvous = Rendezvous {
            requester: [0xab; 16],
            options: 0x80,
            file: [0; 16],
            requester_ip: 0,
            requester_port: 0,
            transport: 0,
        };
        self.relay = Some(self.open.relay_reask(0x0102_0304, 4672, &rendezvous.encode_through_buddy(&buddy_id)));
    }

    fn then_the_claim_is_answered(&self, answer: BuddyClaim) {
        assert_eq!(self.answer, Some(answer));
    }

    fn then_they_are(&self, firewalled: BuddyState, open: BuddyState) {
        assert_eq!((self.firewalled.state(), self.open.state()), (firewalled, open));
    }

    fn then_the_buddy_is_at(&self, ip: u32, port: u16) {
        assert_eq!((self.firewalled.buddy_ip(), self.firewalled.buddy_udp_port()), (ip, port));
    }

    fn then_an_offer_is_claimed(&mut self, claimed: bool) {
        let ours = Ours { nick: "open", udp_port: KAD_PORT, kad_port: KAD_PORT, misc_options1: 0, misc_options2: 0 };
        let hello = Hello::of([0x42; 16], 0x0A0B_0C0D, 4662, &ours, 0, 0);
        assert_eq!(self.firewalled.claim(&self.at_firewalled, &hello, KAD_PORT, BUDDY_ID), claimed);
    }

    async fn then_the_firewalled_one_hears_it(&mut self) {
        let packet = packet_in(&mut self.to_firewalled).await;
        self.firewalled.received(self.at_firewalled.id(), &packet);
        let called = Callback {
            buddy_id: UInt128::from_big_endian(BUDDY_ID),
            file: UInt128::ZERO,
            requester_ip: 0x0506_0708,
            requester_port: 4711,
        };
        assert!(self.firewalled.take_actions().contains(&BuddyAction::CallBack(called)));
    }

    async fn then_the_connection_stays_open(&mut self) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(self.at_firewalled.is_open() && self.at_open.is_open());
    }

    async fn then_the_connection_closes(&mut self) {
        let closed = tokio::time::timeout(WAIT, async {
            while !matches!(self.to_open.recv().await, Some(LinkEvent::Closed(..)) | None) {}
        });
        closed.await.expect("closed in time");
    }

    fn then_the_relay_is(&self, relay: &Relay) {
        assert_eq!(self.relay.as_ref(), Some(relay));
    }
}

fn link(stream: TcpStream) -> (LinkHandle, mpsc::UnboundedReceiver<LinkEvent>) {
    let remote = stream.peer_addr().unwrap();
    let (input, output) = stream.into_split();
    let (events, received) = mpsc::unbounded_channel();
    let connection = TcpConnection::over(input, output, remote, None, frame_limits::client);
    (peer_link::start(1, connection, events), received)
}

async fn packet_in(events: &mut mpsc::UnboundedReceiver<LinkEvent>) -> Packet {
    match tokio::time::timeout(WAIT, events.recv()).await.expect("a packet in time") {
        Some(LinkEvent::Packet(_, packet)) => packet,
        other => panic!("not a packet: {other:?}"),
    }
}

async fn claim_in(events: &mut mpsc::UnboundedReceiver<LinkEvent>) -> BuddyClaim {
    let packet = packet_in(events).await;
    assert_eq!(peer_link::side_of(&packet), Side::Buddy);
    BuddyClaim::decode(&packet).unwrap()
}
