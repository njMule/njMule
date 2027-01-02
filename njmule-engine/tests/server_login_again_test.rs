// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A second login to our server, to have our port tested again: the session goes on until the new one takes its place.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use njmule_engine::config::obfuscation_mode::ObfuscationMode;
use njmule_engine::net::tcp_connection::{read_packet, write_packet};
use njmule_engine::persist::format::server_met::Server;
use njmule_engine::protocol::ed2k::server_messages::{IdChange, Login};
use njmule_engine::protocol::io::{PacketWriter, StringEncoding};
use njmule_engine::protocol::packet::opcodes::server;
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol};
use njmule_engine::protocol::tag::tag_codec::write_ed2k_list;
use njmule_engine::protocol::tag::{Ed2kTagFormat, Tag, TagName, server_tag};
use njmule_engine::server::server_list;
use njmule_engine::server::server_session::{Notice, RECHECK_RELOGIN_INTERVAL};
use tokio::net::{TcpListener, TcpStream};
use tokio::time;

use crate::scripted_server::{HIGH_ID, Harness, WAIT, connected, disconnected};

const LOW_ID: u32 = 4711;
const TOKEN: [u8; 16] = [0xAC; 16];

#[derive(Debug, Clone, Copy)]
enum Refusal {
    IdZero,
    HangUp,
}

struct Fixture {
    harness: Harness,
    listener: Option<TcpListener>,
    // The connections in the order the server took them.
    links: Vec<TcpStream>,
    logins: Vec<Login>,
}

// Logged in with a LowID to a server that cannot test the port again by itself.
async fn given_a_low_id(token: Option<[u8; 16]>) -> Fixture {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut harness = Harness::new(ObfuscationMode::Disabled);
    harness.keep_connected = true;
    let plain = vec![server_list::int(server_tag::UDPFLAGS, 0)];
    harness.connect(Some(Server { ip: u32::from(Ipv4Addr::LOCALHOST), port, tags: plain }));
    let mut f = Fixture { harness, listener: Some(listener), links: Vec::new(), logins: Vec::new() };
    given_the_login_arrived(&mut f).await;
    if let Some(token) = token {
        send(&mut f, 0, &identity(token)).await;
    }
    send(&mut f, 0, &id(LOW_ID)).await;
    f.harness.until(connected).await;
    f
}

async fn given_a_login_again(f: &mut Fixture) {
    when_the_port_is_to_be_tested_again(f);
    given_the_login_arrived(f).await;
}

async fn given_the_login_arrived(f: &mut Fixture) {
    let listener = f.listener.as_ref().unwrap();
    let taking = time::timeout(WAIT, async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let login = read_packet(&mut stream, &frame_limits::server).await.unwrap().unwrap();
        (stream, Login::decode(&login).unwrap())
    });
    let (stream, login) = f.harness.during(taking).await.expect("the login in time");
    f.links.push(stream);
    f.logins.push(login);
}

fn given_the_server_stopped_listening(f: &mut Fixture) {
    f.listener = None;
}

fn when_the_port_is_to_be_tested_again(f: &mut Fixture) {
    assert!(f.harness.with(|session, ctx| session.request_high_id_recheck("port test", false, ctx)));
}

async fn when_the_server_answers_the_new_login(f: &mut Fixture, client_id: u32) {
    send(f, 1, &id(client_id)).await;
    settle(f).await;
}

async fn when_the_server_refuses_the_new_login(f: &mut Fixture, refusal: Refusal) {
    match refusal {
        Refusal::IdZero => send(f, 1, &id(0)).await,
        Refusal::HangUp => when_the_server_hangs_up(f, 1),
    }
    settle(f).await;
}

fn when_the_server_hangs_up(f: &mut Fixture, link: usize) {
    f.links.remove(link);
}

async fn send(f: &mut Fixture, link: usize, packet: &Packet) {
    write_packet(&mut f.links[link], packet).await.unwrap();
}

async fn settle(f: &mut Fixture) {
    f.harness.run_for(Duration::from_millis(300)).await;
}

fn id(client_id: u32) -> Packet {
    IdChange { client_id, server_flags: 0, reported_ip: 0 }.encode()
}

fn identity(token: [u8; 16]) -> Packet {
    let tags = [Tag::Hash { name: TagName::id(server_tag::NATT_TOKEN), value: token }];
    let mut out = PacketWriter::new();
    out.hash16(&[9; 16]).u32(0).u16(0).count32(tags.len()).unwrap();
    write_ed2k_list(&mut out, &tags, Ed2kTagFormat::New, StringEncoding::Utf8).unwrap();
    Packet::written(protocol::EDONKEY, server::SERVERIDENT, out)
}

fn then_our_id_is(f: &Fixture, client_id: u32) {
    assert_eq!(f.harness.session.id().map(|id| id.client_id), Some(client_id));
}

fn then_the_session_never_ended(f: &Fixture) {
    assert!(!f.harness.seen.iter().any(disconnected), "{:?}", f.harness.seen);
}

fn then_the_engine_hears_of_the_new_session(f: &Fixture, client_id: u32) {
    let told = |notice: &Notice| matches!(notice, Notice::LoggedInAgain { id, .. } if id.client_id == client_id);
    assert!(f.harness.seen.iter().any(told), "{:?}", f.harness.seen);
}

fn then_the_engine_hears_of_the_refusal(f: &Fixture) {
    let told = |notice: &Notice| matches!(notice, Notice::NotLoggedInAgain { .. });
    assert!(f.harness.seen.iter().any(told), "{:?}", f.harness.seen);
}

async fn then_the_first_link_is_still_used(f: &mut Fixture) {
    assert!(f.harness.session.send(Packet::empty(protocol::EDONKEY, server::GETSERVERLIST)));
    let sent = time::timeout(WAIT, read_packet(&mut f.links[0], &frame_limits::server)).await.unwrap();
    assert_eq!(sent.unwrap().unwrap().opcode(), server::GETSERVERLIST);
}

fn then_the_port_is_tested_again_only_after(f: &mut Fixture, wait: Duration) {
    let mut asked_after = |waited: Duration| {
        let at = Instant::now() + waited;
        f.harness.with(|session, ctx| session.request_high_id_recheck_at("port test", false, at, ctx))
    };
    assert!(!asked_after(wait - Duration::from_secs(10)));
    assert!(asked_after(wait));
}

// The session before is closed, and what is sent goes over the new one.
async fn then_the_new_link_is_used(f: &mut Fixture) {
    let ended = time::timeout(WAIT, read_packet(&mut f.links[0], &frame_limits::server)).await.unwrap();
    assert!(ended.is_err() || ended.unwrap().is_none());
    assert!(f.harness.session.send(Packet::empty(protocol::EDONKEY, server::GETSERVERLIST)));
    let sent = time::timeout(WAIT, read_packet(&mut f.links[1], &frame_limits::server)).await.unwrap();
    assert_eq!(sent.unwrap().unwrap().opcode(), server::GETSERVERLIST);
}

fn then_the_new_login_carries(f: &Fixture, token: Option<[u8; 16]>) {
    assert_eq!(f.logins[0].takeover, None);
    assert_eq!(f.logins[1].takeover, token);
}

#[tokio::test]
async fn should_keep_the_session_while_logging_in_again() {
    let mut f = given_a_low_id(None).await;

    given_a_login_again(&mut f).await;

    then_our_id_is(&f, LOW_ID);
    then_the_session_never_ended(&f);
}

#[tokio::test]
async fn should_move_to_the_new_session_without_going_offline() {
    for client_id in [HIGH_ID, LOW_ID + 1] {
        let mut f = given_a_low_id(None).await;
        given_a_login_again(&mut f).await;

        when_the_server_answers_the_new_login(&mut f, client_id).await;

        then_our_id_is(&f, client_id);
        then_the_session_never_ended(&f);
        then_the_engine_hears_of_the_new_session(&f, client_id);
        then_the_new_link_is_used(&mut f).await;
    }
}

#[tokio::test]
async fn should_hand_back_the_token_of_the_session() {
    for token in [Some(TOKEN), None] {
        let mut f = given_a_low_id(token).await;

        given_a_login_again(&mut f).await;

        then_the_new_login_carries(&f, token);
    }
}

#[tokio::test]
async fn should_stay_on_the_session_when_the_server_refuses_the_new_login() {
    for refusal in [Refusal::IdZero, Refusal::HangUp] {
        let mut f = given_a_low_id(None).await;
        given_a_login_again(&mut f).await;

        when_the_server_refuses_the_new_login(&mut f, refusal).await;

        then_our_id_is(&f, LOW_ID);
        then_the_session_never_ended(&f);
        then_the_engine_hears_of_the_refusal(&f);
        then_the_first_link_is_still_used(&mut f).await;
    }
}

#[tokio::test]
async fn should_wait_longer_before_the_next_try_after_a_refusal() {
    let mut f = given_a_low_id(None).await;
    given_a_login_again(&mut f).await;

    when_the_server_refuses_the_new_login(&mut f, Refusal::HangUp).await;

    then_the_port_is_tested_again_only_after(&mut f, RECHECK_RELOGIN_INTERVAL * 2);
}

#[tokio::test]
async fn should_notice_the_end_of_a_session_kept_after_a_refusal() {
    let mut f = given_a_low_id(None).await;
    given_a_login_again(&mut f).await;
    when_the_server_refuses_the_new_login(&mut f, Refusal::HangUp).await;

    when_the_server_hangs_up(&mut f, 0);

    f.harness.until(disconnected).await;
    assert!(!f.harness.session.is_connected());
}

#[tokio::test]
async fn should_stay_on_the_session_when_the_server_takes_no_connection() {
    let mut f = given_a_low_id(None).await;
    given_the_server_stopped_listening(&mut f);

    when_the_port_is_to_be_tested_again(&mut f);

    f.harness.run_for(Duration::from_secs(4)).await;
    then_our_id_is(&f, LOW_ID);
    then_the_session_never_ended(&f);
    assert!(!f.harness.session.is_recheck_pending());
}

#[tokio::test]
async fn should_wait_for_the_new_login_when_the_server_ends_the_session_for_it() {
    let mut f = given_a_low_id(None).await;
    given_a_login_again(&mut f).await;
    when_the_server_hangs_up(&mut f, 0);
    f.harness.until(disconnected).await;

    send(&mut f, 0, &id(HIGH_ID)).await;

    f.harness.until(connected).await;
    then_our_id_is(&f, HIGH_ID);
    assert_eq!(f.logins.len(), 2);
}
