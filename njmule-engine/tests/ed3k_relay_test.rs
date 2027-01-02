// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! `ed3k` nodes behind routers, here the relay of a SOCKS proxy that lets in only whom it was made to write to: they take
//! places at relays and reach each other through the holes these have them make.

use std::fs;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::ed3k::exchange::Fault;
use njmule_engine::ed3k::host::{BlockSpan, Host, HostRequest, Wanted};
use njmule_engine::ed3k::identity::NodeKey;
use njmule_engine::ed3k::node::{Node, NodeSettings, Peer};
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::session::{Ed3kSession, Ed3kStatus, Limits, Start};
use njmule_engine::ed3k::shares::SharedEntry;
use njmule_engine::ed3k::tls::Expected;
use njmule_engine::ed3k::wire::{ErrorCode, Punch, Relay, encode_endpoint, frame_type};
use njmule_engine::files::hash::ed2k;
use njmule_engine::kad::kad_identity::KadIdentity;
use njmule_engine::kad::kad_socket::{KadSocket, Keys};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::net::socks5_udp::Socks5Udp;
use njmule_engine::net::udp_route::UdpRoute;
use tempfile::TempDir;
use tokio::sync::mpsc;

use crate::fake_socks5_proxy::FakeSocks5Proxy;

const NETWORK: &[u8] = b"njmule relay test";
const WAIT: Duration = Duration::from_secs(60);
const NAME: &str = "Alpine Glaciers Survey.pdf";

async fn until<F: Future<Output = bool>>(what: &str, mut is: impl FnMut() -> F) {
    let deadline = Instant::now() + WAIT;
    while !is().await {
        assert!(Instant::now() < deadline, "waited too long: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// What a node behind a router listens through.
struct Router {
    _proxy: FakeSocks5Proxy,
    _port: KadSocket,
}

struct Running {
    session: Ed3kSession,
    _directory: TempDir,
    _router: Option<Router>,
}

impl Running {
    fn status(&self) -> Ed3kStatus {
        self.session.status(&[0; 16])
    }

    fn link(&self) -> String {
        format!("{}@{}", self.session.node_id(), self.session.local_addr().unwrap())
    }
}

fn start(host: Host, open: bool) -> Running {
    start_on(host, open, UdpRoute::Direct)
}

fn start_on(host: Host, open: bool, route: UdpRoute) -> Running {
    let directory = TempDir::new().unwrap();
    let start = Start {
        binds: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        net: NetworkId::from_name(NETWORK).unwrap(),
        router: open,
        declared_open: open,
        enough_contacts: 1,
        relay_patience: Duration::ZERO,
        route,
        ..Start::public(directory.path(), vec![], host, Arc::new(|_| false), None)
    };
    let session = Ed3kSession::start(start, Limits::default(), 100).unwrap();
    Running { session, _directory: directory, _router: None }
}

async fn start_behind_a_router(host: Host) -> Running {
    let mut running = start(host, false);
    let proxy = FakeSocks5Proxy::as_a_router();
    let identity = KadIdentity::new(UInt128::from_wire_bytes(&[9; 16]).unwrap(), 5).unwrap();
    let keys = Keys { user_hash: [7; 16], identity, blocked: Arc::new(|_| false) };
    let port = KadSocket::open(Some(Ipv4Addr::LOCALHOST), 0, keys, mpsc::unbounded_channel().0).unwrap();
    let way = Socks5Udp::associate(&proxy.settings(), None, Duration::from_secs(5)).await.unwrap();
    port.route(UdpRoute::Through(Arc::new(way)));
    running.session.share_port(port.for_guest().unwrap());
    running._router = Some(Router { _proxy: proxy, _port: port });
    running
}

fn idle() -> Host {
    Host::new(|_| {})
}

/// Open nodes that know each other, and others behind routers that know these.
#[derive(Default)]
struct RelayTest {
    open: Vec<Running>,
    behind: Vec<Running>,
    data: Vec<u8>,
    received: Arc<Mutex<Vec<u8>>>,
    shared: Option<TempDir>,
}

impl RelayTest {
    fn given_open_nodes(&mut self, count: usize) {
        self.open = (0..count).map(|_| start(idle(), true)).collect();
        let links: Vec<String> = self.open.iter().map(Running::link).collect();
        for (at, node) in self.open.iter().enumerate() {
            let others: Vec<&str> =
                links.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, link)| link.as_str()).collect();
            if !others.is_empty() {
                node.session.import_nodes(&others.join(" ")).unwrap();
            }
        }
    }

    fn join(&self, node: &Running) {
        let links: Vec<String> = self.open.iter().map(Running::link).collect();
        node.session.import_nodes(&links.join(" ")).unwrap();
    }

    async fn given_a_node_behind_a_router(&mut self) {
        let node = start_behind_a_router(idle()).await;
        self.join(&node);
        self.behind.push(node);
    }

    // One block, which is the whole file.
    async fn given_a_file_shared_behind_a_router(&mut self) {
        let directory = TempDir::new().unwrap();
        self.data = (0..200_000u32).map(|at| (at % 251) as u8).collect();
        let path = directory.path().join(NAME);
        fs::write(&path, &self.data).unwrap();
        let (hash, size) = (ed2k::md4(&self.data), self.data.len() as u64);
        let entry = SharedEntry { ed2k: hash, size, name: NAME.to_owned(), path, mtime: 1 };
        let host = Host::new(move |request| {
            if let HostRequest::Shares(answer) = request {
                let _ = answer.send(vec![entry.clone()]);
            }
        });
        let node = start_behind_a_router(host).await;
        self.join(&node);
        self.behind.push(node);
        self.shared = Some(directory);
    }

    async fn given_it_is_published(&self) {
        until("the file is published", || async {
            let status = self.behind[0].status();
            status.published_items >= 5 && status.items_to_publish == 0
        })
        .await;
    }

    async fn when_another_node_behind_a_router_wants_it(&mut self) {
        let (hash, size) = (ed2k::md4(&self.data), self.data.len() as u64);
        let (received, mut reserved) = (self.received.clone(), false);
        let reserving = Mutex::new(move || !std::mem::replace(&mut reserved, true));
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
                let _ = answer.send(if (reserving.lock().unwrap())() { vec![block] } else { vec![] });
            }
            HostRequest::Deliver { data, .. } => *received.lock().unwrap() = data,
            _ => {}
        });
        let node = start_behind_a_router(host).await;
        self.join(&node);
        self.behind.push(node);
    }

    async fn then_each_has_two_relays(&self) {
        for node in &self.behind {
            until("it holds places at two relays", || async { node.status().relays == 2 }).await;
        }
        let places: usize = self.open.iter().map(|node| node.status().relayed_nodes).sum();
        assert_eq!(places, 2 * self.behind.len());
    }

    async fn then_it_has_the_file(&self) {
        until("the file came", || async { *self.received.lock().unwrap() == self.data }).await;
    }

    async fn stop(self) {
        for node in self.open.into_iter().chain(self.behind) {
            node.session.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_take_places_at_two_relays_while_nobody_reaches_it() {
    let mut test = RelayTest::default();
    test.given_open_nodes(3);

    test.given_a_node_behind_a_router().await;

    test.then_each_has_two_relays().await;
    test.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_from_a_node_behind_a_router_while_behind_another() {
    let mut test = RelayTest::default();
    test.given_open_nodes(3);
    test.given_a_file_shared_behind_a_router().await;
    test.then_each_has_two_relays().await;
    test.given_it_is_published().await;

    test.when_another_node_behind_a_router_wants_it().await;

    test.then_it_has_the_file().await;
    test.stop().await;
}

/// A node on a port of its own, whose datagrams a proxy relays.
struct ProxiedTest {
    open: Running,
    proxied: Running,
    proxy: FakeSocks5Proxy,
}

impl ProxiedTest {
    async fn given_a_node_held_until_its_proxy_answers() -> Self {
        let open = start(idle(), true);
        let proxied = start_on(idle(), false, UdpRoute::Held);
        proxied.session.import_nodes(&open.link()).unwrap();
        Self { open, proxied, proxy: FakeSocks5Proxy::start() }
    }

    async fn given_it_reaches_nobody(&self) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(self.open.status().wire_received, 0);
    }

    async fn when_the_proxy_relays(&self) {
        let way = Socks5Udp::associate(&self.proxy.settings(), None, Duration::from_secs(5)).await.unwrap();
        self.proxied.session.router()(UdpRoute::Through(Arc::new(way)));
        self.proxied.session.import_nodes(&self.open.link()).unwrap();
    }

    async fn then_it_is_connected_through_the_proxy(&self) {
        until("it is connected", || async { self.proxied.status().contacts == 1 }).await;
        let relayed = format!("relay to {}", self.open.session.local_addr().unwrap());
        assert!(self.proxy.seen().contains(&relayed));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_send_nothing_but_through_the_relay_of_its_proxy() {
    let test = ProxiedTest::given_a_node_held_until_its_proxy_answers().await;
    test.given_it_reaches_nobody().await;

    test.when_the_proxy_relays().await;

    test.then_it_is_connected_through_the_proxy().await;
}

// ---- what a relay and a leaf answer

/// A session that is asked by nodes that say what the test has them say.
struct AskedTest {
    asked: Running,
    nodes: Vec<Arc<Node>>,
    answers: Vec<Result<(), Fault>>,
}

impl AskedTest {
    fn given_a_session(open: bool) -> Self {
        Self { asked: start(idle(), open), nodes: Vec::new(), answers: Vec::new() }
    }

    async fn connected(&mut self) -> Arc<Peer> {
        let settings = NodeSettings {
            net: NetworkId::from_name(NETWORK).unwrap(),
            agent: "asking".to_owned(),
            binds: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
            declared_open: true,
        };
        let node = Node::open(NodeKey::generate(), settings, &(Arc::new(|_| false) as _)).unwrap();
        let address = self.asked.session.local_addr().unwrap();
        let peer = node.connect(Expected::Node(self.asked.session.node_id()), address).await.unwrap();
        self.nodes.push(node);
        peer
    }

    async fn given_a_leaf(&mut self) -> Arc<Peer> {
        let peer = self.connected().await;
        self.when_a_place_is_asked_for(&peer, true).await;
        peer
    }

    async fn when_a_place_is_asked_for(&mut self, peer: &Arc<Peer>, reserve: bool) {
        let request = Relay { reserve, ..Relay::default() };
        let answer: Result<Relay, Fault> = peer.request(frame_type::RELAY, &request, frame_type::RELAY, WAIT).await;
        self.answers.push(answer.map(|_| ()));
    }

    async fn when_it_is_sent(&mut self, peer: &Arc<Peer>, punch: Punch) {
        let answer: Result<Punch, Fault> = peer.request(frame_type::PUNCH, &punch, frame_type::PUNCH, WAIT).await;
        self.answers.push(answer.map(|_| ()));
    }

    fn then_answers(&self, expected: &[Option<ErrorCode>]) {
        let answers: Vec<Option<ErrorCode>> = self
            .answers
            .iter()
            .map(|answer| match answer {
                Ok(()) => None,
                Err(Fault::Refused(code, _)) => Some(*code),
                Err(other) => panic!("{other}"),
            })
            .collect();
        assert_eq!(answers, expected);
    }
}

fn punch_to(target: Vec<u8>, seen: u32) -> Punch {
    let ep4 = encode_endpoint(SocketAddr::from((Ipv4Addr::LOCALHOST, 9)));
    Punch { peer_id: target, ep4, nonce: 1, seen, ..Punch::default() }
}

#[tokio::test]
async fn should_give_two_places_to_one_host_and_give_one_returned_to_another() {
    let mut test = AskedTest::given_a_session(true);
    let first = test.given_a_leaf().await;
    test.given_a_leaf().await;
    let third = test.connected().await;

    test.when_a_place_is_asked_for(&third, true).await;
    test.when_a_place_is_asked_for(&first, false).await;
    test.when_a_place_is_asked_for(&third, true).await;

    test.then_answers(&[None, None, Some(ErrorCode::Busy), None, None]);
}

#[tokio::test]
async fn should_give_no_place_while_others_do_not_reach_it() {
    let mut test = AskedTest::given_a_session(false);
    let peer = test.connected().await;

    test.when_a_place_is_asked_for(&peer, true).await;
    test.when_it_is_sent(&peer, punch_to(vec![5; 16], 0)).await;

    test.then_answers(&[Some(ErrorCode::Unsupported); 2]);
}

#[tokio::test]
async fn should_refuse_punches_that_lead_nowhere_or_come_from_no_relay_of_ours() {
    let mut test = AskedTest::given_a_session(true);
    let peer = test.connected().await;

    for punch in [punch_to(vec![5; 16], 0), punch_to(vec![5; 3], 0), punch_to(vec![5; 16], 1), punch_to(vec![5; 16], 3)]
    {
        test.when_it_is_sent(&peer, punch).await;
    }

    let codes = [ErrorCode::NotFound, ErrorCode::Malformed, ErrorCode::Denied, ErrorCode::Malformed];
    test.then_answers(&codes.map(Some));
}
