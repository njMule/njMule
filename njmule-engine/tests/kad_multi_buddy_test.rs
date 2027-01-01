// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for multi-buddy Kad serving, parallel offer dialling, relay byte/sender budgets, silent cool-off,
//! requester-side `BuddyRelayBudget`, scaled `PacketTracking` callback slots, and `BuddyStore` (`kadbuddies.dat`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use njmule_engine::kad::buddy_store::{
    ANSWER_WINDOW_SECS, BuddyEntry, BuddyStore, EXPIRE_SECS, MAX_ENTRIES, REASK_SECS, SessionVerdict,
};
use njmule_engine::kad::kad_node::{Buddies as _, BuddyState};
use njmule_engine::kad::packet_tracking::PacketTracking;
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection, read_packet};
use njmule_engine::peer::buddy_link::{
    BuddyAction, BuddyLink, FAILED_CANDIDATE_COOLDOWN, Relay, SILENT_BUDDY_AGE, SILENT_BUDDY_COOL_OFF,
    auto_served_buddies, effective_served_limit,
};
use njmule_engine::peer::buddy_relay_budget::{
    BuddyRelayBudget, CALLBACKS_PER_SENDER_PER_MIN, MAX_REASK_CALLBACK_UDP_SIZE, RELAY_BYTES_PER_MIN,
    RELAYED_CALLBACK_SIZE, RelayRequest, relayed_reask_size,
};
use njmule_engine::peer::peer_link::{self, LinkHandle, LinkId};
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::packet::opcodes::kad;
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

struct Clock {
    origin: Instant,
    elapsed_ms: Arc<AtomicU64>,
}

impl Clock {
    fn new() -> Self {
        Self { origin: Instant::now(), elapsed_ms: Arc::new(AtomicU64::new(0)) }
    }

    fn reader(&self) -> Box<dyn Fn() -> Instant + Send> {
        let origin = self.origin;
        let elapsed = Arc::clone(&self.elapsed_ms);
        Box::new(move || origin + Duration::from_millis(elapsed.load(Ordering::SeqCst)))
    }

    fn advance(&self, delta: Duration) {
        self.elapsed_ms.fetch_add(u64::try_from(delta.as_millis()).unwrap(), Ordering::SeqCst);
    }
}

fn ip(a: u8, b: u8, c: u8, d: u8) -> u32 {
    u32::from_be_bytes([a, b, c, d])
}

async fn fake_link(id: LinkId, addr: u32) -> (LinkHandle, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (client_res, server_res) = tokio::join!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)), listener.accept());
    let local_stream = client_res.unwrap();
    let (remote_stream, _) = server_res.unwrap();
    let (reader, writer) = local_stream.into_split();
    let connection = TcpConnection::new(
        FrameReader::new(reader, None),
        FrameWriter::new(writer, None),
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(addr), 4662)),
        None,
        false,
        frame_limits::client,
    );
    let (events_tx, _events_rx) = mpsc::unbounded_channel();
    let handle = peer_link::start(id, connection, events_tx);
    (handle, remote_stream)
}

fn hello_for(user_hash: [u8; 16], udp_port: u16) -> Hello {
    let ours = Ours { nick: "peer", udp_port, kad_port: udp_port, misc_options1: 0, misc_options2: 0 };
    Hello::of(user_hash, 1, 4662, &ours, 0, 0)
}

#[test]
fn should_tier_auto_served_buddies_by_upload_capacity_and_cap_by_max_connections() {
    assert_eq!(auto_served_buddies(0), 8);
    assert_eq!(auto_served_buddies(200), 4);
    assert_eq!(auto_served_buddies(1_000), 8);
    assert_eq!(auto_served_buddies(5_000), 16);
    assert_eq!(auto_served_buddies(20_000), 32);
    assert_eq!(auto_served_buddies(80_000), 64);
    assert_eq!(auto_served_buddies(200_000), 128);

    // Default 500 max_connections caps auto 128 down to 50.
    assert_eq!(effective_served_limit(0, 200_000, 500), 50);
    // Explicit setting overrides tiers but still honours 1/10 of max_connections.
    assert_eq!(effective_served_limit(20, 100, 100), 10);
    assert_eq!(effective_served_limit(20, 100, 500), 20);
    // Minimum 1 even on tiny max_connections.
    assert_eq!(effective_served_limit(0, 100, 5), 1);
}

#[tokio::test]
async fn should_serve_multiple_firewalled_buddies_and_route_callbacks_by_buddy_id() {
    let clock = Clock::new();
    let mut link = BuddyLink::new(clock.reader(), Box::new(|_| false));
    link.set_served_limit(3);

    let id_a = UInt128(0xAA01);
    let id_b = UInt128(0xBB02);
    let ip_a = ip(198, 51, 100, 1);
    let ip_b = ip(198, 51, 100, 2);
    let hash_a = [0x11; 16];
    let hash_b = [0x22; 16];

    assert!(link.asked(ip_a, 4662, 4672, hash_a, id_a));
    // Second pending claim from same IP is refused.
    assert!(!link.asked(ip_a, 4662, 4672, [0x99; 16], UInt128(0xAA99)));
    assert!(link.asked(ip_b, 4662, 4672, hash_b, id_b));

    let (handle_a, mut peer_a) = fake_link(1, ip_a).await;
    let (handle_b, mut peer_b) = fake_link(2, ip_b).await;
    assert!(link.adopt(&handle_a, &hello_for(hash_a, 4672)));
    assert!(link.adopt(&handle_b, &hello_for(hash_b, 4672)));
    assert_eq!(link.state(), BuddyState::Serving);
    assert_eq!(link.served_count(), 2);
    assert!(link.can_serve_another());

    // Callback for id_b reaches only handle_b.
    assert!(link.relay(id_b, UInt128(0xCAFE), ip(203, 0, 113, 9), 4662));
    let got_b = tokio::time::timeout(Duration::from_secs(2), read_packet(&mut peer_b, &frame_limits::client))
        .await
        .expect("callback on peer_b")
        .unwrap()
        .expect("packet");
    assert_eq!(got_b.protocol(), protocol::EMULE);
    assert!(
        tokio::time::timeout(Duration::from_millis(80), read_packet(&mut peer_a, &frame_limits::client))
            .await
            .is_err()
    );

    // Unknown BuddyID is rejected.
    assert!(!link.relay(UInt128(0xDEAD), UInt128(0xCAFE), ip(203, 0, 113, 9), 4662));

    // Lowering the served limit drops the newest served buddy first.
    clock.advance(Duration::from_secs(5));
    link.set_served_limit(1);
    assert_eq!(link.served_count(), 1);
    assert!(!link.can_serve_another());
}

#[tokio::test]
async fn should_enforce_per_buddy_byte_budget_and_silent_buddy_cool_off() {
    let clock = Clock::new();
    let mut link = BuddyLink::new(clock.reader(), Box::new(|_| false));
    link.set_served_limit(2);

    let buddy_id = UInt128(0x5555);
    let buddy_ip = ip(198, 51, 100, 10);
    let hash = [0x55; 16];
    assert!(link.asked(buddy_ip, 4662, 4672, hash, buddy_id));
    let (handle, mut peer) = fake_link(10, buddy_ip).await;
    let drain = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut peer, &mut tokio::io::sink()).await;
    });
    assert!(link.adopt(&handle, &hello_for(hash, 4672)));

    // Oversized reask (> MAX_REASK_CALLBACK_UDP_SIZE) is rejected immediately.
    let huge = Packet::of(protocol::EMULE, 0x9A, vec![0u8; usize::try_from(MAX_REASK_CALLBACK_UDP_SIZE).unwrap() + 1]);
    assert_eq!(link.relay_reask(ip(203, 0, 113, 1), 4672, &huge), Relay::Dropped);

    // Filling the 64 KiB/min byte budget with callbacks eventually rejects further relays until the minute rolls.
    let max_callbacks = RELAY_BYTES_PER_MIN / RELAYED_CALLBACK_SIZE;
    let mut sent = 0_u32;
    for i in 0..(max_callbacks + 10) {
        let sender = ip(203, 0, u8::try_from((i / 250) % 250).unwrap(), u8::try_from((i % 250) + 1).unwrap());
        if link.relay(buddy_id, UInt128(u128::from(i)), sender, 4662) {
            sent += 1;
        }
        if i % 64 == 63 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }
    drain.abort();
    assert_eq!(sent, max_callbacks);

    // Silent buddy cool-off: second buddy connects and closes after 15 min without ping or relay -> refused for 30 min.
    let silent_id = UInt128(0x6666);
    let silent_ip = ip(198, 51, 100, 11);
    let silent_hash = [0x66; 16];
    assert!(link.asked(silent_ip, 4662, 4672, silent_hash, silent_id));
    let (silent_handle, _peer2) = fake_link(11, silent_ip).await;
    assert!(link.adopt(&silent_handle, &hello_for(silent_hash, 4672)));

    clock.advance(SILENT_BUDDY_AGE + Duration::from_secs(1));
    link.closed(11, Some("timeout"));
    assert!(!link.asked(silent_ip, 4662, 4672, silent_hash, silent_id), "silent IP must be in cool-off");

    clock.advance(SILENT_BUDDY_COOL_OFF);
    assert!(link.asked(silent_ip, 4662, 4672, silent_hash, silent_id), "IP accepted again after cool-off");
}

#[tokio::test]
async fn should_dial_all_offers_in_parallel_and_skip_failed_candidates_for_one_hour() {
    let clock = Clock::new();
    let mut link = BuddyLink::new(clock.reader(), Box::new(|_| false));

    let ip1 = ip(198, 51, 100, 21);
    let ip2 = ip(198, 51, 100, 22);
    let hash1 = [0xA1; 16];
    let hash2 = [0xA2; 16];

    // Both offers trigger parallel Connect actions immediately.
    link.offered(ip1, 4662, 4672, hash1, 0);
    link.offered(ip2, 4662, 4672, hash2, 0);
    let actions = link.take_actions();
    assert_eq!(actions.len(), 2);
    let attempt1 = match actions[0] {
        BuddyAction::Connect { attempt, .. } => Some(attempt),
        _ => None,
    }
    .expect("expected Connect");
    let attempt2 = match actions[1] {
        BuddyAction::Connect { attempt, .. } => Some(attempt),
        _ => None,
    }
    .expect("expected Connect");
    assert_eq!(link.state(), BuddyState::Connecting);

    // First candidate fails -> marked as failed for 1 hour; second stays connecting.
    link.failed(attempt1, "refused");
    assert!(link.is_failed_candidate(ip1));
    assert_eq!(link.state(), BuddyState::Connecting);

    // Re-offering ip1 during the hour is ignored.
    link.offered(ip1, 4662, 4672, hash1, 0);
    assert!(link.take_actions().is_empty());

    // Second candidate opens and greets -> becomes our buddy and emits BuddyConnected.
    let (handle2, _peer2) = fake_link(22, ip2).await;
    assert!(link.opened(attempt2, &handle2));
    link.greeted(22, &hello_for(hash2, 5678));
    assert_eq!(link.state(), BuddyState::Connected);
    assert_eq!(link.buddy_ip(), ip2);
    assert_eq!(link.buddy_udp_port(), 5678);
    assert!(link.take_actions().contains(&BuddyAction::BuddyConnected { ip: ip2, tcp_port: 4662 }));

    // After 1 hour, ip1 is no longer skipped.
    clock.advance(FAILED_CANDIDATE_COOLDOWN);
    assert!(!link.is_failed_candidate(ip1));
}

#[test]
fn should_mirror_relay_limits_in_buddy_relay_budget() {
    let mut budget = BuddyRelayBudget::new();
    let t0 = Instant::now();
    let relay = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 30));

    // One callback per minute per (relay, buddy_id).
    let buddy_a = [0x01; 16];
    assert!(budget.try_charge(relay, buddy_a, RelayRequest::KadCallback, 0, t0));
    assert!(!budget.try_charge(relay, buddy_a, RelayRequest::KadCallback, 0, t0 + Duration::from_secs(10)));
    assert!(budget.try_charge(relay, buddy_a, RelayRequest::KadCallback, 0, t0 + Duration::from_secs(60)));

    // Per-relay bucket allows 8 callbacks across distinct buddies in a burst, then holds the 9th.
    let t1 = t0 + Duration::from_secs(120);
    for i in 0..8_u8 {
        assert!(budget.try_charge(relay, [i + 10; 16], RelayRequest::KadCallback, 0, t1));
    }
    assert!(!budget.try_charge(relay, [99; 16], RelayRequest::KadCallback, 0, t1));

    // Per-buddy 64 KiB/min reask byte cap holds back floods.
    let buddy_flood = [0xFE; 16];
    let reask_udp = 8_000_u32;
    let per_reask = relayed_reask_size(reask_udp, true);
    let fit = RELAY_BYTES_PER_MIN / per_reask;
    for _ in 0..fit {
        assert!(budget.try_charge(relay, buddy_flood, RelayRequest::ReaskCallback, reask_udp, t1));
    }
    assert!(!budget.try_charge(relay, buddy_flood, RelayRequest::ReaskCallback, reask_udp, t1));
    assert_eq!(CALLBACKS_PER_SENDER_PER_MIN, 100);
}

#[test]
fn should_scale_callback_flood_limit_with_served_buddy_slots() {
    let mut tracking = PacketTracking::new();
    let now = Instant::now();
    let caller = ip(203, 0, 113, 77);

    // Default single slot: 1/min.
    assert!(tracking.allow(caller, kad::CALLBACK_REQ, now));
    assert!(!tracking.allow(caller, kad::CALLBACK_REQ, now));

    // Multi-buddy with 8 slots: allows 800/min burst without banning.
    let mut multi = PacketTracking::new();
    multi.set_callback_slots(8);
    for _ in 0..800 {
        assert!(multi.allow(caller, kad::CALLBACK_REQ, now));
    }
    assert!(!multi.allow(caller, kad::CALLBACK_REQ, now));
    assert!(!multi.is_banned(caller, now));
}

#[test]
fn should_persist_order_and_prune_remembered_buddies_in_buddy_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kadbuddies.dat");
    let mut store = BuddyStore::new();
    let base = 1_700_000_000_u64;

    // Insert more than MAX_ENTRIES: oldest offer is evicted.
    for i in 0..(MAX_ENTRIES + 2) {
        let entry = BuddyEntry {
            ip: ip(198, 51, 100, u8::try_from(i + 1).unwrap()),
            udp_port: 4672,
            tcp_port: 4662,
            user_hash: [u8::try_from(i).unwrap(); 16],
            kad_id: UInt128(u128::from(i as u64 + 1)),
            connect_options: 1,
            last_offered: 0,
            last_asked: 0,
            last_connected: 0,
        };
        store.note_offer(entry, base + i as u64 * 10);
    }
    assert_eq!(store.entries().len(), MAX_ENTRIES);

    // Mark one entry connected: it must be picked first by take_due.
    let preferred_ip = ip(198, 51, 100, 5);
    store.note_connected(preferred_ip, 4662, base + 500);
    store.set_last_session_verdict(SessionVerdict::Firewalled);
    store.save(&path, base + 500).unwrap();

    // Round-trip through kadbuddies.dat.
    let mut reloaded = BuddyStore::new();
    reloaded.load(&path, base + 600);
    assert_eq!(reloaded.last_session_verdict(), SessionVerdict::Firewalled);
    assert_eq!(reloaded.entries().len(), MAX_ENTRIES);

    // take_due picks at most 5, preferred connected buddy first, skipping failed IP.
    let skipped = ip(198, 51, 100, 18);
    let due = reloaded.take_due(base + 600, false, |addr| addr == skipped);
    assert_eq!(due.len(), 5);
    assert_eq!(due[0].ip, preferred_ip);
    assert!(due.iter().all(|e| e.ip != skipped));

    // Unanswered ask past ANSWER_WINDOW_SECS drops those 5 entries on next prune.
    reloaded.prune(base + 600 + ANSWER_WINDOW_SECS);
    assert_eq!(reloaded.entries().len(), MAX_ENTRIES - 5);

    // Asking with ignore_reask=false respects REASK_SECS; expired past EXPIRE_SECS drops everything.
    let due2 = reloaded.take_due(base + 600 + ANSWER_WINDOW_SECS + REASK_SECS, false, |_| false);
    assert_eq!(due2.len(), 5);
    reloaded.prune(base + EXPIRE_SECS + 1000);
    assert!(reloaded.entries().is_empty());
}
