// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! `ed3k` nodes that know nobody but an index node: what one shares the other finds and downloads.

use std::fs;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::ed3k::dht::Dht;
use njmule_engine::ed3k::exchange::Exchange;
use njmule_engine::ed3k::host::{BlockSpan, Host, HostRequest, News, Wanted};
use njmule_engine::ed3k::identity::NodeKey;
use njmule_engine::ed3k::index::IndexNodes;
use njmule_engine::ed3k::node::{Node, NodeSettings, Peer, Service};
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::session::{Ed3kSession, Limits, Start};
use njmule_engine::ed3k::shares::SharedEntry;
use njmule_engine::ed3k::socket::Probe;
use njmule_engine::ed3k::wire::{ErrorCode, Frame, KadRequest, caps, frame_type};
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::hash::ed2k;
use njmule_engine::protocol::ed2k::server_messages::ServerIdent;
use njmule_engine::search::search_parser;
use njmule_engine::server::server_list::Address;
use prost::Message;
use tempfile::TempDir;

use crate::scripted_server::{HIGH_ID, ScriptedServer};

const NETWORK: &str = "njmule index test";
const WAIT: Duration = Duration::from_secs(40);
const NAME: &str = "Alpine Glaciers Survey.pdf";

async fn until<F: Future<Output = bool>>(what: &str, mut is: impl FnMut() -> F) {
    let deadline = Instant::now() + WAIT;
    while !is().await {
        assert!(Instant::now() < deadline, "waited too long: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// An index node that holds every record, or refuses everybody.
struct Index {
    capabilities: u64,
    refuses: AtomicBool,
    stores: AtomicUsize,
    dht: OnceLock<Dht>,
}

impl Service for Index {
    fn capabilities(&self, _ipv6: bool) -> u64 {
        self.capabilities
    }

    fn greeted(&self, _peer: &Arc<Peer>) {}

    fn serve(self: Arc<Self>, frame: Frame, exchange: Exchange) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if self.refuses.load(Ordering::Relaxed) || frame.frame_type != frame_type::KAD_REQUEST {
                return exchange.refuse(ErrorCode::Denied, 0).await;
            }
            let request = KadRequest::decode(frame.body.as_slice()).unwrap();
            if request.store.is_some() {
                self.stores.fetch_add(1, Ordering::Relaxed);
            }
            let answer = self.dht.get().unwrap().answer(exchange.peer(), &request).unwrap();
            exchange.answer(frame_type::KAD_ANSWER, &answer).await;
        })
    }

    fn probed(&self, _probe: Probe) {}
}

struct RunningIndex {
    node: Arc<Node>,
    service: Arc<Index>,
}

impl RunningIndex {
    fn start(capabilities: u64) -> Self {
        let settings = NodeSettings {
            net: NetworkId::from_name(NETWORK.as_bytes()).unwrap(),
            agent: "index".to_owned(),
            binds: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            declared_open: true,
        };
        let node = Node::open(NodeKey::generate(), settings, &(Arc::new(|_| false) as _)).unwrap();
        let dht = Dht::new(node.clone(), Arc::new(IndexNodes::new(node.clone())), true);
        let service = Arc::new(Index { capabilities, refuses: false.into(), stores: 0.into(), dht: OnceLock::new() });
        assert!(service.dht.set(dht).is_ok());
        node.serve(service.clone());
        Self { node, service }
    }

    fn link(&self) -> String {
        format!("ed3k:node?id={}&ep={}", self.node.id().to_hex(), self.node.local_addr(false).unwrap())
    }

    fn named(&self) -> Option<String> {
        Some(format!("{}@{}", self.node.id().to_hex(), self.node.local_addr(false).unwrap()))
    }
}

#[derive(Default)]
struct IndexTest {
    indexes: Vec<RunningIndex>,
    sessions: Vec<(Ed3kSession, TempDir)>,
    data: Vec<u8>,
    received: Arc<Mutex<Vec<u8>>>,
    found: Arc<Mutex<Vec<String>>>,
}

impl IndexTest {
    fn given_index_nodes(&mut self, count: usize) {
        self.indexes.extend((0..count).map(|_| RunningIndex::start(caps::INDEX)));
    }

    fn given_a_node_that_is_no_index_node(&mut self) {
        self.indexes.push(RunningIndex::start(caps::ROUTER));
    }

    fn given_the_first_refuses_everybody(&self) {
        self.indexes[0].service.refuses.store(true, Ordering::Relaxed);
    }

    fn start(&mut self, host: Host) {
        let directory = TempDir::new().unwrap();
        let start = Start {
            binds: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            net: NetworkId::from_name(NETWORK.as_bytes()).unwrap(),
            ..Start::public(directory.path(), vec![], host, Arc::new(|_| false), None)
        };
        let session = Ed3kSession::start(start, Limits::default(), 100).unwrap();
        session.set_index_nodes(self.indexes.iter().map(RunningIndex::link).collect());
        self.sessions.push((session, directory));
    }

    fn given_a_session_that_shares_a_file(&mut self) {
        let directory = TempDir::new().unwrap();
        self.data = (0..200_000u32).map(|at| (at % 251) as u8).collect();
        let path = directory.path().join(NAME);
        fs::write(&path, &self.data).unwrap();
        let (hash, size) = (ed2k::md4(&self.data), self.data.len() as u64);
        let entry = SharedEntry { ed2k: hash, size, name: NAME.to_owned(), path, mtime: 1 };
        // The file stays as long as the host that shares it.
        let host = Host::new(move |request| {
            assert!(directory.path().exists());
            if let HostRequest::Shares(answer) = request {
                let _ = answer.send(vec![entry.clone()]);
            }
        });
        self.start(host);
    }

    async fn given_the_file_is_at_the_index_node(&self, at: usize) {
        // Its source, the alias of its eD2K hash and its three words.
        let stores = &self.indexes[at].service.stores;
        until("the file is published", || async { stores.load(Ordering::Relaxed) >= 5 }).await;
    }

    fn when_another_session_wants_it(&mut self) {
        let (hash, size) = (ed2k::md4(&self.data), self.data.len() as u64);
        let (received, reserved) = (self.received.clone(), AtomicBool::new(false));
        let host = Host::new(move |request| match request {
            HostRequest::Wanted(answer) => {
                let wanted = Wanted {
                    ed2k: hash,
                    size,
                    name: NAME.to_owned(),
                    has_hash_set: true,
                    untouched: vec![true],
                    incomplete: vec![true],
                    ..Wanted::default()
                };
                let _ = answer.send(vec![wanted]);
            }
            HostRequest::Reserve { answer, .. } => {
                let block = BlockSpan { offset: 0, length: u32::try_from(size).unwrap() };
                let first = !reserved.swap(true, Ordering::Relaxed);
                let _ = answer.send(if first { vec![block] } else { vec![] });
            }
            HostRequest::Deliver { data, .. } => *received.lock().unwrap() = data,
            _ => {}
        });
        self.start(host);
    }

    async fn when_another_session_searches(&mut self, words: &str) {
        let found = self.found.clone();
        let host = Host::new(move |request| {
            if let HostRequest::Found { results, .. } = request {
                found.lock().unwrap().extend(results.into_iter().map(|result| result.name));
            }
        });
        self.start(host);
        self.then_the_last_session_uses(0).await;
        let expression = search_parser::parse(words).unwrap();
        self.sessions.last().unwrap().0.tell(News::Search { search: 1, expression });
    }

    async fn then_the_last_session_uses(&self, at: usize) {
        let named = self.indexes[at].named();
        let session = &self.sessions.last().unwrap().0;
        until("the index node is in use", || async { session.status(&[0; 16]).index_node == named }).await;
    }

    async fn then_it_has_the_file(&self) {
        until("the file came", || async { *self.received.lock().unwrap() == self.data }).await;
    }

    async fn then_it_finds_the_file(&self) {
        until("the file is found", || async { *self.found.lock().unwrap() == [NAME] }).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_download_a_file_two_nodes_know_only_through_an_index_node() {
    let mut test = IndexTest::default();
    test.given_index_nodes(1);
    test.given_a_session_that_shares_a_file();
    test.given_the_file_is_at_the_index_node(0).await;

    test.when_another_session_wants_it();

    test.then_it_has_the_file().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_search_at_the_index_node_too() {
    let mut test = IndexTest::default();
    test.given_index_nodes(1);
    test.given_a_session_that_shares_a_file();
    test.given_the_file_is_at_the_index_node(0).await;

    test.when_another_session_searches("glaciers survey").await;

    test.then_it_finds_the_file().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_go_on_with_the_next_index_node_when_one_refuses() {
    let mut test = IndexTest::default();
    test.given_index_nodes(2);
    test.given_the_first_refuses_everybody();

    test.given_a_session_that_shares_a_file();

    test.given_the_file_is_at_the_index_node(1).await;
    test.then_the_last_session_uses(1).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_pass_over_a_node_that_is_no_index_node() {
    let mut test = IndexTest::default();
    test.given_a_node_that_is_no_index_node();
    test.given_index_nodes(1);

    test.given_a_session_that_shares_a_file();

    test.then_the_last_session_uses(1).await;
}

// ---- the index node of an eD2K server

/// An engine connected to a server that runs an index node.
struct ServerTest {
    engine: Engine,
    server: ScriptedServer,
    index: RunningIndex,
    _profile: TempDir,
}

impl ServerTest {
    async fn given_an_engine_on_a_server(takes_its_index_node: bool) -> Self {
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        fs::write(
            dirs.config.join("njmule.properties"),
            format!(
                "ed3k.enabled=true\ned3k.serverIndexNode={takes_its_index_node}\nnet.tcpPort=0\nnet.udpPort=0\n\
                 net.kad.enabled=false\nnet.autoConnect=false\n"
            ),
        )
        .unwrap();
        let engine =
            Engine::start_with(dirs, Switches { ed3k_network: Some(NETWORK), ..Switches::QUIET }).await.unwrap();
        until("the ed3k node runs", || async { engine.ed3k_status().await.running }).await;
        let server = ScriptedServer::start(HIGH_ID, 0).await;
        engine.connect_server(Some(Address::new(server.ip(), server.port()))).await.unwrap();
        until("the server took us", || async { engine.status().await.is_some_and(|status| status.server.is_some()) })
            .await;
        Self { engine, server, index: RunningIndex::start(caps::INDEX), _profile: profile }
    }

    async fn when_the_server_names_its_index_node(&self) {
        let ident = ServerIdent {
            hash: [0x33; 16],
            ip: self.server.ip(),
            port: self.server.port(),
            name: None,
            description: None,
            index_node: Some(self.index.link()),
        };
        self.server.send(&[ident.encode().unwrap()]).await;
    }

    async fn when_the_server_hangs_up(&self) {
        self.server.hang_up();
    }

    async fn then_it_uses(&self, index: Option<String>) {
        until("its index node is as expected", || async { self.engine.ed3k_status().await.index_node == index }).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_use_the_index_node_of_the_server_while_connected_to_it() {
    let test = ServerTest::given_an_engine_on_a_server(true).await;

    test.when_the_server_names_its_index_node().await;
    test.then_it_uses(test.index.named()).await;

    test.when_the_server_hangs_up().await;
    test.then_it_uses(None).await;
    test.engine.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_leave_the_index_node_of_the_server_alone_unless_it_is_wanted() {
    let test = ServerTest::given_an_engine_on_a_server(false).await;

    test.when_the_server_names_its_index_node().await;

    tokio::time::sleep(Duration::from_secs(3)).await;
    test.then_it_uses(None).await;
    test.engine.stop().await;
}
