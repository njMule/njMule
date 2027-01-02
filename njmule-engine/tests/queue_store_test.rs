// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The clients with a slot when njMule stops, called again when it is back.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::protocol::ed2k::client_messages;
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::protocol;
use njmule_engine::server::server_list::Address;
use njmule_engine::upload::queue_store::{self, FILE_NAME, SavedSlot, WINDOW};
use tempfile::TempDir;
use tokio::net::TcpListener;

use crate::flow_lab::{self, FakeServer, Recorder, ServerConfig};
use crate::free_port;
use crate::scripted_source::{Link, ScriptedSource};

const NOW: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(30);

#[test]
fn should_give_back_the_clients_saved_within_half_an_hour_and_only_once() {
    for (later, kept) in [(0, true), (WINDOW.as_secs(), true), (WINDOW.as_secs() + 1, false)] {
        let dir = TempDir::new().unwrap();
        let slots = vec![slot("192.0.2.7:4662"), slot("[2001:db8::7]:4663")];
        queue_store::save(dir.path(), &slots, NOW).unwrap();

        let taken = queue_store::take(dir.path(), NOW + later);

        assert_eq!(taken, if kept { slots } else { Vec::new() }, "{later} s later");
        assert!(!dir.path().join(FILE_NAME).exists());
    }
}

#[test]
fn should_forget_the_clients_saved_earlier_when_none_has_a_slot() {
    let dir = TempDir::new().unwrap();
    queue_store::save(dir.path(), &[slot("192.0.2.7:4662")], NOW).unwrap();

    queue_store::save(dir.path(), &[], NOW).unwrap();

    assert!(queue_store::take(dir.path(), NOW).is_empty());
}

#[test]
fn should_take_nothing_from_a_damaged_file() {
    let dir = TempDir::new().unwrap();
    queue_store::save(dir.path(), &[slot("192.0.2.7:4662")], NOW).unwrap();
    let saved = fs::read(dir.path().join(FILE_NAME)).unwrap();

    for data in [&saved[..saved.len() - 1], &b"NJUQ"[..], &b"something else"[..], &[][..]] {
        fs::write(dir.path().join(FILE_NAME), data).unwrap();

        assert!(queue_store::take(dir.path(), NOW).is_empty());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_call_a_client_that_was_downloading_when_njmule_stopped_once_it_is_connected_again() {
    let Some(lan) = flow_lab::lan_address() else {
        return;
    };
    let mut restarted = Restarted::new(lan).await;
    restarted.given_a_client_downloading().await;

    restarted.when_njmule_starts_again().await;

    restarted.then_the_client_gets_a_slot().await;
}

/// An engine with one shared file, stopped and started again, its server, and a client that listens.
struct Restarted {
    address: Ipv4Addr,
    server: FakeServer,
    profile: TempDir,
    engine: Engine,
    listener: TcpListener,
}

impl Restarted {
    async fn new(address: Ipv4Addr) -> Self {
        let config =
            ServerConfig { client_id: flow_lab::high_id(address), welcome: String::new(), results: Vec::new() };
        let server = FakeServer::start(address, config, &mut Recorder::default()).await;
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        fs::create_dir_all(&dirs.downloads).unwrap();
        fs::write(dirs.downloads.join("wanted.bin"), vec![0x42u8; 300_000]).unwrap();
        let port = free_port::free_port();
        let preferences = format!("net.tcpPort={port}\nsecurity.filterLan=false\nnet.kad.enabled=false\n");
        fs::write(dirs.config.join("njmule.properties"), preferences).unwrap();
        // Saved long ago: nobody of it is called.
        queue_store::save(&dirs.config, &[slot("192.0.2.7:4662")], 0).unwrap();
        let engine = Self::start(dirs, address, &server).await;
        // Clients of these tests connect from the loopback address, and so are called there.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        Self { address, server, profile, engine, listener }
    }

    async fn start(dirs: AppDirectories, address: Ipv4Addr, server: &FakeServer) -> Engine {
        let engine = Engine::start_with(dirs, Switches::QUIET).await.unwrap();
        engine.connect_server(Some(Address::new(u32::from(address), server.port()))).await.unwrap();
        let deadline = tokio::time::Instant::now() + WAIT;
        while engine.shared_files().await.is_empty() {
            assert!(tokio::time::Instant::now() < deadline, "the file is shared");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        engine
    }

    async fn given_a_client_downloading(&mut self) {
        let file = self.engine.shared_files().await[0].hash;
        // Nothing is saved before njMule, once a network is there, took what the file held.
        let saved = self.profile_dirs().config.join(FILE_NAME);
        flow_lab::wait_until(WAIT, || !saved.exists(), "the saved slots are taken").await;
        let port = self.listener.local_addr().unwrap().port();
        let mut link = ScriptedSource::call(self.engine.listen_port(), &hello(port)).await;
        link.send(&client_messages::for_file(client::SETREQFILEID, &file)).await;
        link.send(&client_messages::for_file(client::STARTUPLOADREQ, &file)).await;
        link.until(protocol::EDONKEY, client::ACCEPTUPLOADREQ).await;
        self.engine.clone().stop().await;
    }

    async fn when_njmule_starts_again(&mut self) {
        self.engine = Self::start(self.profile_dirs(), self.address, &self.server).await;
    }

    fn profile_dirs(&self) -> AppDirectories {
        AppDirectories::under_root(self.profile.path()).unwrap()
    }

    async fn then_the_client_gets_a_slot(&self) {
        let called = tokio::time::timeout(WAIT, self.listener.accept()).await.expect("called in time").unwrap().0;
        let mut link = Link::over(called);
        assert_eq!(link.next().await.opcode(), client::HELLO);
        let port = self.listener.local_addr().unwrap().port();
        link.send(&hello(port).encode(true).unwrap()).await;
        link.until(protocol::EDONKEY, client::ACCEPTUPLOADREQ).await;
    }
}

fn hello(port: u16) -> Hello {
    let ours = Ours { nick: "downloader", udp_port: 4672, kad_port: 0, misc_options1: 0, misc_options2: 0 };
    Hello::of([0x5A; 16], 0x0A0B_0C0D, port, &ours, 0, 0)
}

fn slot(address: &str) -> SavedSlot {
    let address: SocketAddr = address.parse().unwrap();
    SavedSlot { address, file: [0x61; 16], hello: hello(address.port()) }
}
