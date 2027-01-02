// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A whole engine whose port a server tests during the login, over obfuscated connections: some servers take only as
//! much random padding in our answer as their own handshake has, and refuse the login otherwise.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::arithmetic_side_effects)]

use std::fs;
use std::net::Ipv4Addr;

use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::protocol::crypt::stream_obfuscation::{self, MAX_SERVER_PADDING};
use njmule_engine::protocol::packet::opcodes::server;
use njmule_engine::server::server_list::Address;
use rand::SeedableRng;
use rand::rngs::StdRng;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::scripted_server::{ScriptedServer, WAIT};

// Enough that padding of any length would be too long in one of them.
const CONNECTIONS: u64 = 8;
// What precedes the padding: <sync 4><method 1><padding length 1>.
const ANSWER_HEADER: usize = 6;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_answer_a_server_testing_our_port_with_no_more_padding_than_it_takes() {
    let Some(mut test) = PortTested::new().await else {
        return;
    };
    test.given_a_login_the_server_has_not_answered().await;

    test.when_obfuscated_connections_come_from_its_address().await;

    test.then_no_answer_has_more_padding_than_a_server_takes();
    test.stop().await;
}

struct PortTested {
    address: Ipv4Addr,
    server: ScriptedServer,
    engine: Engine,
    port: u16,
    user_hash: [u8; 16],
    paddings: Vec<usize>,
    _profile: TempDir,
}

impl PortTested {
    // None where this computer has no address on a network, as the server list takes none at the loopback.
    async fn new() -> Option<Self> {
        let address = ScriptedServer::lan_address()?;
        let server = ScriptedServer::start_at(address, 0, 0).await;
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        let port = crate::free_port::free_port();
        let preferences = format!("net.tcpPort={port}\nnet.kad.enabled=false\nsecurity.filterLan=false\n");
        fs::write(dirs.config.join("njmule.properties"), preferences).unwrap();
        let engine = Engine::start_with(dirs, Switches::QUIET).await.unwrap();
        let user_hash = engine.user_hash();
        Some(Self { address, server, engine, port, user_hash, paddings: Vec::new(), _profile: profile })
    }

    async fn given_a_login_the_server_has_not_answered(&self) {
        let address = Address::new(self.server.ip(), self.server.port());
        self.engine.add_server(address.clone()).await;
        let _ = self.engine.connect_server(Some(address)).await;
        self.server.next(server::LOGINREQUEST, WAIT).await.expect("the login");
    }

    async fn when_obfuscated_connections_come_from_its_address(&mut self) {
        for seed in 0..CONNECTIONS {
            let mut request = Vec::new();
            let mut random = StdRng::seed_from_u64(seed);
            // Ends as it waits for the answer, which is read below as it comes.
            let _ = stream_obfuscation::connect_to_client(
                &mut tokio::io::empty(),
                &mut request,
                &self.user_hash,
                &mut random,
                0,
            )
            .await;
            let mut stream = TcpStream::connect((self.address, self.port)).await.unwrap();
            stream.write_all(&request).await.unwrap();
            let mut answer = [0; 512];
            let length = tokio::time::timeout(WAIT, stream.read(&mut answer)).await.expect("the answer").unwrap();
            self.paddings.push(length.checked_sub(ANSWER_HEADER).expect("a whole answer"));
        }
    }

    fn then_no_answer_has_more_padding_than_a_server_takes(&self) {
        let most = usize::from(MAX_SERVER_PADDING);
        assert!(self.paddings.iter().all(|padding| *padding <= most), "{:?}", self.paddings);
    }

    async fn stop(self) {
        self.engine.stop().await;
        self.server.close().await;
    }
}
