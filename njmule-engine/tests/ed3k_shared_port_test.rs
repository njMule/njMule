// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! An `ed3k` node on the UDP port of eD2K and Kad: each protocol gets its own datagrams, and the node moves between
//! that port and one of its own while it runs.

use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::ed3k::exchange::{Exchange, Fault};
use njmule_engine::ed3k::identity::NodeKey;
use njmule_engine::ed3k::nat::NatClass;
use njmule_engine::ed3k::node::{Node, NodeSettings, Peer, Service};
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::session::Ed3kStatus;
use njmule_engine::ed3k::socket::Probe;
use njmule_engine::ed3k::tls::Expected;
use njmule_engine::ed3k::wire::{Frame, KadAnswer, KadRequest, caps, frame_type};
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::kad::kad_identity::KadIdentity;
use njmule_engine::kad::kad_socket::{Incoming, KadSocket, Keys};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::protocol::crypt::datagram_obfuscation;
use njmule_engine::protocol::packet::{Packet, protocol, udp_framing};
use tempfile::TempDir;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(5);
const USER_HASH: [u8; 16] = [7; 16];

/// Answers every `KadRequest`.
struct Answering;

impl Service for Answering {
    fn capabilities(&self, _ipv6: bool) -> u64 {
        caps::ROUTER
    }

    fn greeted(&self, _peer: &Arc<Peer>) {}

    fn serve(self: Arc<Self>, _frame: Frame, exchange: Exchange) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            exchange.answer(frame_type::KAD_ANSWER, &KadAnswer { load: 42, ..KadAnswer::default() }).await
        })
    }

    fn probed(&self, _probe: Probe) {}
}

fn a_node(declared_open: bool) -> Arc<Node> {
    let settings = NodeSettings {
        net: NetworkId::from_name(b"njmule shared port test").unwrap(),
        agent: "node".to_owned(),
        binds: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        declared_open,
    };
    let node = Node::open(NodeKey::generate(), settings, &(Arc::new(|_| false) as _)).unwrap();
    node.serve(Arc::new(Answering));
    node
}

/// The port of eD2K and Kad with one `ed3k` node on it, and another elsewhere.
struct PortTest {
    ed2k: Option<KadSocket>,
    heard: mpsc::UnboundedReceiver<Incoming>,
    to_ed2k: mpsc::UnboundedSender<Incoming>,
    guest: Arc<Node>,
    other: Arc<Node>,
    connection: Option<Arc<Peer>>,
    answer: Option<Result<KadAnswer, Fault>>,
}

impl PortTest {
    fn new() -> Self {
        let (to_ed2k, heard) = mpsc::unbounded_channel();
        let (guest, other) = (a_node(false), a_node(true));
        Self { ed2k: None, heard, to_ed2k, guest, other, connection: None, answer: None }
    }

    fn given_ed2k_listens_at(&mut self, port: u16) {
        let identity = KadIdentity::new(UInt128::from_wire_bytes(&[9; 16]).unwrap(), 5).unwrap();
        let keys = Keys { user_hash: USER_HASH, identity, blocked: Arc::new(|_| false) };
        let opened = KadSocket::open(Some(Ipv4Addr::LOCALHOST), port, keys, self.to_ed2k.clone()).unwrap();
        self.ed2k = Some(opened);
    }

    fn given_the_node_shares_its_port(&self) {
        self.guest.share(self.ed2k.as_ref().unwrap().for_guest().unwrap());
    }

    fn address(&self) -> SocketAddr {
        self.guest.local_addr(false).unwrap()
    }

    async fn given_the_other_connected_to_it(&mut self) {
        self.when_the_other_dials_it().await;
    }

    async fn when_the_other_dials_it(&mut self) {
        let dialled = self.other.connect(Expected::Node(self.guest.id()), self.address()).await;
        self.connection = Some(dialled.unwrap());
    }

    async fn when_it_dials_the_other(&mut self) {
        let other = self.other.local_addr(false).unwrap();
        self.connection = Some(self.guest.connect(Expected::Node(self.other.id()), other).await.unwrap());
    }

    async fn when_ed2k_takes_the_port_over(&mut self) {
        let port = self.address().port();
        self.guest.let_go().await;
        self.given_ed2k_listens_at(port);
        self.given_the_node_shares_its_port();
    }

    async fn when_ed2k_leaves_the_port(&mut self) {
        let port = self.address().port();
        self.guest.let_go().await;
        self.ed2k.take().unwrap().close().await;
        self.guest.listen_at(port).unwrap();
    }

    async fn when_client_packets_arrive_plain_and_obfuscated(&self) {
        let plain = udp_framing::encode(&Packet::of(protocol::EMULE, 0x90, vec![1, 2, 3]));
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut rng = rand::rng();
        let sealed = datagram_obfuscation::encrypt_for_client(&plain, &USER_HASH, [127, 0, 0, 1], &mut rng);
        for datagram in [plain, sealed] {
            sender.send_to(&datagram, self.address()).await.unwrap();
        }
    }

    async fn then_they_talk_over_the_connection(&mut self) {
        let request = KadRequest { target: vec![1; 16], ..KadRequest::default() };
        let peer = self.connection.as_ref().unwrap();
        self.answer = Some(peer.request(frame_type::KAD_REQUEST, &request, frame_type::KAD_ANSWER, WAIT).await);
        assert_eq!(self.answer.as_ref().unwrap().as_ref().map(|answer| answer.load), Ok(42));
    }

    fn then_ed2k_heard_nothing(&mut self) {
        assert!(self.heard.try_recv().is_err());
    }

    async fn then_ed2k_hears(&mut self, packets: usize) {
        for _ in 0..packets {
            let heard = tokio::time::timeout(WAIT, self.heard.recv()).await.unwrap().unwrap();
            assert!(matches!(heard, Incoming::Client { .. }), "{heard:?}");
        }
    }
}

#[tokio::test]
async fn should_connect_both_ways_over_the_port_of_ed2k() {
    for dialled_by_the_guest in [false, true] {
        let mut test = PortTest::new();
        test.given_ed2k_listens_at(0);
        test.given_the_node_shares_its_port();

        if dialled_by_the_guest {
            test.when_it_dials_the_other().await
        } else {
            test.when_the_other_dials_it().await
        }

        test.then_they_talk_over_the_connection().await;
        test.then_ed2k_heard_nothing();
    }
}

#[tokio::test]
async fn should_leave_to_ed2k_what_is_its_own() {
    let mut test = PortTest::new();
    test.given_ed2k_listens_at(0);
    test.given_the_node_shares_its_port();
    test.given_the_other_connected_to_it().await;

    test.when_client_packets_arrive_plain_and_obfuscated().await;

    test.then_ed2k_hears(2).await;
    test.then_they_talk_over_the_connection().await;
}

#[tokio::test]
async fn should_keep_its_connections_as_ed2k_takes_the_port_and_leaves_it() {
    let mut test = PortTest::new();
    test.given_the_other_connected_to_it().await;

    test.when_ed2k_takes_the_port_over().await;
    test.then_they_talk_over_the_connection().await;

    test.when_ed2k_leaves_the_port().await;
    test.then_they_talk_over_the_connection().await;
}

#[tokio::test]
async fn should_forget_how_others_saw_it_at_another_port() {
    let mut test = PortTest::new();
    let declared = a_node(true);
    test.given_ed2k_listens_at(0);
    let before = declared.adopted_endpoint(false).unwrap();

    declared.share(test.ed2k.as_ref().unwrap().for_guest().unwrap());

    assert_eq!(declared.nat_class(false), NatClass::Open);
    let after = declared.adopted_endpoint(false).unwrap();
    assert_ne!(after, before);
    assert_eq!(after.port(), test.ed2k.as_ref().unwrap().port());
}

// ---- in a whole engine

/// An engine whose TCP port has the number of its UDP port.
struct EngineTest {
    engine: Engine,
    port: u16,
    _profile: TempDir,
}

impl EngineTest {
    async fn given_an_engine() -> Self {
        let port = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap().local_addr().unwrap().port();
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        fs::write(
            dirs.config.join("njmule.properties"),
            format!("ed3k.enabled=true\nnet.tcpPort={port}\nnet.udpPort={port}\nnet.ed2k.enabled=false\n"),
        )
        .unwrap();
        let switches = Switches { ed3k_network: Some("njmule shared port test"), ..Switches::QUIET };
        let engine = Engine::start_with(dirs, switches).await.unwrap();
        Self { engine, port, _profile: profile }
    }

    async fn when_kad_stops(&self) {
        self.engine.disconnect_kad().await;
    }

    async fn when_kad_starts(&self) {
        self.engine.connect_kad().await;
    }

    async fn then_ed3k_is_at_that_port(&self, shared: bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let Ed3kStatus { udp_port, shares_udp_port, .. } = self.engine.ed3k_status().await;
            if (udp_port, shares_udp_port) == (self.port, shared) {
                return;
            }
            assert!(Instant::now() < deadline, "at {udp_port}, shared {shares_udp_port}, not at {}", self.port);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_follow_kad_on_and_off_the_port_others_look_for_it_at() {
    let test = EngineTest::given_an_engine().await;
    test.then_ed3k_is_at_that_port(true).await;

    test.when_kad_stops().await;
    test.then_ed3k_is_at_that_port(false).await;

    test.when_kad_starts().await;
    test.then_ed3k_is_at_that_port(true).await;
    test.engine.stop().await;
}
