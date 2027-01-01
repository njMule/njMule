// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for ReachabilityWatch and ServerSession HighID recheck promotion (`RECHECKFIREWALL` / reconnect backoff).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::time::{Duration, Instant};

use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::reachability_watch::{
    HighIdTrigger, KAD_RECHECK_GAP, ReachabilityWatch, STEP_MINUTES, State,
};
use njmule_engine::net::routes::Routes;
use njmule_engine::persist::format::server_met::Server;
use njmule_engine::protocol::ed2k::server_messages::{self, IdChange, LOW_ID_LIMIT, TCP_FIREWALL_RECHECK};
use njmule_engine::protocol::packet::opcodes::server;
use njmule_engine::protocol::packet::{Packet, protocol};
use njmule_engine::server::server_list::ServerList;
use njmule_engine::server::server_session::{
    Context, Notice, Outcome, RECHECK_OPCODE_INTERVAL, RECHECK_RELOGIN_INTERVAL, ServerSession,
};
use tokio::sync::mpsc;

#[test]
fn should_do_nothing_while_disabled_or_in_lan_mode() {
    let mut watch = ReachabilityWatch::new(false);
    let now = Instant::now();
    let low_id = given_low_id_and_kad_firewalled(true);

    assert!(watch.tick(&low_id, now).is_empty());
    assert!(watch.tick(&low_id, now + Duration::from_secs(60 * 60)).is_empty());
    assert!(watch.on_reachable(&low_id, "inbound IPv4 peer", now).is_empty());
    assert!(watch.on_mapped_port_changed(4662).is_empty());
    assert!(watch.on_mapped_port_changed(5555).is_empty());

    watch.set_enabled(true);
    let lan = State { lan_mode: true, ..low_id };
    assert!(watch.tick(&lan, now).is_empty());
    assert!(watch.tick(&lan, now + Duration::from_secs(10 * 60)).is_empty());
    assert!(watch.on_reachable(&lan, "inbound IPv4 peer", now).is_empty());
}

#[test]
fn should_run_progressive_steps_and_stop_once_reachable() {
    let mut watch = ReachabilityWatch::new(true);
    let start = Instant::now();
    let state = given_low_id_and_kad_firewalled(true);

    // Enters watching state without firing immediately.
    assert!(watch.tick(&state, start).is_empty());
    assert_eq!(watch.watching_since(), Some(start));
    assert_eq!(watch.steps_done(), 0);

    // Just before 2 min: nothing yet.
    assert!(watch.tick(&state, start + Duration::from_secs(119)).is_empty());

    // All 4 steps fire at 2, 10, 30 and 60 min.
    for (index, &minutes) in STEP_MINUTES.iter().enumerate() {
        let actions = watch.tick(&state, start + Duration::from_secs(minutes * 60));
        assert!(actions.recheck_kad, "step {index} should recheck Kad");
        assert!(actions.request_high_id.is_some(), "step {index} should ask server");
        assert_eq!(watch.steps_done(), index + 1);
    }

    // No 5th step after 60 min.
    assert!(watch.tick(&state, start + Duration::from_secs(120 * 60)).is_empty());

    // Becoming reachable clears watching state and resets steps.
    let open = State { ed2k_low_id: false, kad_tcp_firewalled: false, ..state };
    assert!(watch.tick(&open, start + Duration::from_secs(121 * 60)).is_empty());
    assert_eq!(watch.watching_since(), None);
    assert_eq!(watch.steps_done(), 0);
}

#[test]
fn should_skip_scheduled_server_recheck_when_reachability_is_not_expected() {
    let mut watch = ReachabilityWatch::new(true);
    let start = Instant::now();
    let never_open = given_low_id_and_kad_firewalled(false);

    assert!(watch.tick(&never_open, start).is_empty());
    let actions = watch.tick(&never_open, start + Duration::from_secs(2 * 60));
    assert!(actions.recheck_kad);
    assert_eq!(actions.request_high_id, None, "must not hammer server when never reachable");

    // Recent HighID counts as expected reachability.
    let recent = State { had_recent_high_id: true, ..never_open };
    let actions = watch.tick(&recent, start + Duration::from_secs(10 * 60));
    assert!(actions.request_high_id.is_some());
}

#[test]
fn should_react_to_kad_udp_opening_and_rate_limit_kad_rechecks() {
    let mut watch = ReachabilityWatch::new(true);
    let start = Instant::now();
    let state = given_low_id_and_kad_firewalled(false);

    assert!(watch.tick(&state, start).is_empty());

    // Kad UDP transitions false -> true: triggers server HighID + Kad recheck immediately.
    let udp_open = State { kad_udp_open: true, ..state };
    let actions = watch.tick(&udp_open, start + Duration::from_secs(15));
    assert_eq!(actions.request_high_id, Some(HighIdTrigger { reason: "Kad UDP check passed", port_changed: false }));
    assert!(actions.recheck_kad);

    // Another evidence 30 s later still asks the server, but Kad recheck respects KAD_RECHECK_GAP.
    let soon = watch.on_reachable(&udp_open, "inbound IPv4 peer", start + Duration::from_secs(45));
    assert_eq!(soon.request_high_id, Some(HighIdTrigger { reason: "inbound IPv4 peer", port_changed: false }));
    assert!(!soon.recheck_kad);

    // Once KAD_RECHECK_GAP passes, Kad recheck is allowed again.
    let later = watch.on_reachable(&udp_open, "port test", start + Duration::from_secs(15) + KAD_RECHECK_GAP);
    assert!(later.recheck_kad);
}

#[test]
fn should_restart_steps_and_notify_server_when_mapped_port_changes() {
    let mut watch = ReachabilityWatch::new(true);
    let start = Instant::now();
    let state = given_low_id_and_kad_firewalled(true);

    watch.tick(&state, start);
    watch.tick(&state, start + Duration::from_secs(2 * 60));
    assert_eq!(watch.steps_done(), 1);

    // First grant records the port without treating it as a change; 0 and same port are ignored.
    assert!(watch.on_mapped_port_changed(4662).is_empty());
    assert!(watch.on_mapped_port_changed(0).is_empty());
    assert!(watch.on_mapped_port_changed(4662).is_empty());

    // A new external port resets steps and notifies the server with port_changed = true.
    let actions = watch.on_mapped_port_changed(54321);
    assert_eq!(actions.request_high_id, Some(HighIdTrigger { reason: "mapped port changed", port_changed: true }));
    assert_eq!(watch.steps_done(), 0);
    assert_eq!(watch.watching_since(), None);
}

#[tokio::test]
async fn should_send_recheck_firewall_opcode_and_apply_exponential_backoff() {
    let (mut session, mut sent, mut servers, routes) = given_logged_in_session(12345, TCP_FIREWALL_RECHECK).await;
    let preferences = Preferences::default();
    let t0 = Instant::now();

    // First recheck sends OP_RECHECKFIREWALL (0x27) with our listen port.
    let asked = when_recheck_is_requested(&mut session, "port test", false, t0, &mut servers, &preferences, &routes);
    assert!(asked);
    assert!(session.is_recheck_pending());
    let packet = sent.try_recv().expect("RECHECKFIREWALL packet sent");
    assert_eq!(packet.protocol(), protocol::EDONKEY);
    assert_eq!(packet.opcode(), server::RECHECKFIREWALL);
    assert_eq!(packet.payload(), &4662_u16.to_le_bytes());

    // While pending, a second request is ignored.
    assert!(!when_recheck_is_requested(
        &mut session,
        "inbound IPv4 peer",
        false,
        t0 + Duration::from_secs(5),
        &mut servers,
        &preferences,
        &routes
    ));

    // Server answers with LowID again: clears pending and doubles backoff (streak = 1 -> 2x = 4 min).
    let low_id_reply = IdChange { client_id: 12346, server_flags: TCP_FIREWALL_RECHECK, reported_ip: 0 }.encode();
    let notices = when_server_sends(&mut session, low_id_reply, &mut servers, &preferences, &routes);
    assert!(!session.is_recheck_pending());
    assert!(notices.iter().any(|n| matches!(n, Notice::IdChanged { id, .. } if id.client_id == 12346)));

    // At 2 min (base interval), still blocked by doubled backoff.
    assert!(!when_recheck_is_requested(
        &mut session,
        "scheduled",
        false,
        t0 + RECHECK_OPCODE_INTERVAL,
        &mut servers,
        &preferences,
        &routes
    ));

    // At 4 min (2x interval), allowed again.
    let t1 = t0 + RECHECK_OPCODE_INTERVAL * 2;
    assert!(when_recheck_is_requested(&mut session, "scheduled", false, t1, &mut servers, &preferences, &routes));
    assert_eq!(sent.try_recv().unwrap().opcode(), server::RECHECKFIREWALL);

    // Server answers with HighID: resets streak and emits IdChanged.
    let high_id = LOW_ID_LIMIT + 42;
    let high_reply = IdChange { client_id: high_id, server_flags: TCP_FIREWALL_RECHECK, reported_ip: 0 }.encode();
    let notices = when_server_sends(&mut session, high_reply, &mut servers, &preferences, &routes);
    assert!(!session.is_low_id());
    assert!(notices.iter().any(|n| matches!(n, Notice::IdChanged { id, .. } if id.client_id == high_id)));

    // Already HighID without port change -> ignored.
    assert!(!when_recheck_is_requested(
        &mut session,
        "scheduled",
        false,
        t1 + Duration::from_secs(3600),
        &mut servers,
        &preferences,
        &routes
    ));

    // Port changed while HighID -> allowed once base interval passed (streak was reset to 0).
    assert!(when_recheck_is_requested(
        &mut session,
        "mapped port changed",
        true,
        t1 + RECHECK_OPCODE_INTERVAL,
        &mut servers,
        &preferences,
        &routes
    ));
}

#[tokio::test]
async fn should_reconnect_classic_server_with_relogin_backoff() {
    let (mut session, _sent, mut servers, routes) = given_logged_in_session(999, 0).await;
    let preferences = Preferences::default();
    let t0 = Instant::now();

    // Classic server without TCP_FIREWALL_RECHECK reconnects instead of sending 0x27.
    let mut notices = Vec::new();
    let mut ctx = make_ctx(&mut servers, &preferences, &routes, &mut notices);
    assert!(session.request_high_id_recheck_at("port test", false, t0, &mut ctx));
    assert!(!session.is_connected(), "classic recheck drops live session to re-login");

    // Re-login lands with LowID again (attempt #1) -> streak increases.
    let (tx, _rx) = mpsc::unbounded_channel();
    let mut ctx = make_ctx(&mut servers, &preferences, &routes, &mut notices);
    // Drive the newly created attempt (number 1) into connected LowID state.
    session.handle(Outcome::Opened { attempt: 1, packets: tx, obfuscated: false }, &mut ctx);
    let low_reply = IdChange { client_id: 1000, server_flags: 0, reported_ip: 0 }.encode();
    session.handle(Outcome::Received { attempt: 1, packet: low_reply }, &mut ctx);
    assert!(session.is_connected() && session.is_low_id());

    // Blocked at base RECHECK_RELOGIN_INTERVAL (10 min) because streak doubled it to 20 min.
    let mut ctx = make_ctx(&mut servers, &preferences, &routes, &mut notices);
    assert!(!session.request_high_id_recheck_at("scheduled", false, t0 + RECHECK_RELOGIN_INTERVAL, &mut ctx));

    // Allowed at 2x RECHECK_RELOGIN_INTERVAL (20 min).
    assert!(session.request_high_id_recheck_at("scheduled", false, t0 + RECHECK_RELOGIN_INTERVAL * 2, &mut ctx));
}

#[test]
fn should_encode_recheck_firewall_packet_with_little_endian_port() {
    let packet = server_messages::recheck_firewall(4662);
    assert_eq!(packet.protocol(), protocol::EDONKEY);
    assert_eq!(packet.opcode(), server::RECHECKFIREWALL);
    assert_eq!(packet.payload(), &4662_u16.to_le_bytes());
}

fn given_low_id_and_kad_firewalled(port_mapped: bool) -> State {
    State {
        ed2k_low_id: true,
        kad_running: true,
        kad_tcp_firewalled: true,
        kad_udp_open: false,
        lan_mode: false,
        port_mapped,
        had_recent_high_id: false,
    }
}

async fn given_logged_in_session(
    client_id: u32,
    server_flags: u32,
) -> (ServerSession, mpsc::UnboundedReceiver<Packet>, ServerList, Routes) {
    let (outcomes_tx, _outcomes_rx) = mpsc::unbounded_channel();
    let mut session = ServerSession::new(outcomes_tx);
    let mut servers = ServerList::default();
    let server = Server { ip: u32::from_be_bytes([198, 51, 100, 10]), port: 4661, tags: Vec::new() };
    servers.add(server.clone());
    let routes = Routes::direct();
    let preferences = Preferences::default();
    let mut notices = Vec::new();
    let (packets_tx, mut packets_rx) = mpsc::unbounded_channel();

    {
        let mut ctx = make_ctx(&mut servers, &preferences, &routes, &mut notices);
        session.connect(Some(server), &mut ctx);
        session.handle(Outcome::Opened { attempt: 0, packets: packets_tx, obfuscated: false }, &mut ctx);
        let id = IdChange { client_id, server_flags, reported_ip: 0 }.encode();
        session.handle(Outcome::Received { attempt: 0, packet: id }, &mut ctx);
    }
    // Drain the initial LOGINREQUEST packet.
    let _ = packets_rx.try_recv();
    assert!(session.is_connected());
    (session, packets_rx, servers, routes)
}

fn make_ctx<'a>(
    servers: &'a mut ServerList,
    preferences: &'a Preferences,
    routes: &'a Routes,
    notices: &'a mut Vec<Notice>,
) -> Context<'a> {
    Context {
        servers,
        preferences,
        routes,
        user_hash: [0xAB; 16],
        listen_port: 4662,
        traversal_port: 0,
        keep_connected: true,
        notices,
    }
}

fn when_recheck_is_requested(
    session: &mut ServerSession,
    reason: &str,
    port_changed: bool,
    now: Instant,
    servers: &mut ServerList,
    preferences: &Preferences,
    routes: &Routes,
) -> bool {
    let mut notices = Vec::new();
    let mut ctx = make_ctx(servers, preferences, routes, &mut notices);
    session.request_high_id_recheck_at(reason, port_changed, now, &mut ctx)
}

fn when_server_sends(
    session: &mut ServerSession,
    packet: Packet,
    servers: &mut ServerList,
    preferences: &Preferences,
    routes: &Routes,
) -> Vec<Notice> {
    let mut notices = Vec::new();
    let mut ctx = make_ctx(servers, preferences, routes, &mut notices);
    session.handle(Outcome::Received { attempt: 0, packet }, &mut ctx);
    notices
}
