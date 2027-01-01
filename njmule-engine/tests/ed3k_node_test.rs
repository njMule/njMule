// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! Connections between `ed3k` nodes over real UDP sockets on this computer: obfuscated QUIC with raw Ed25519 keys,
//! `Hello`, exchanges and the connection rules.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use njmule_engine::ed3k::exchange::{Exchange, Fault};
use njmule_engine::ed3k::identity::NodeKey;
use njmule_engine::ed3k::node::{DialError, Node, NodeSettings, Peer, Service};
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::socket::Probe;
use njmule_engine::ed3k::tls::Expected;
use njmule_engine::ed3k::wire::{ErrorCode, Frame, KadAnswer, KadRequest, caps, frame_type};

const WAIT: Duration = Duration::from_secs(5);

/// Answers every `KadRequest` with one `KadAnswer` whose load is the size of the request.
#[derive(Default)]
struct Answering {
    greeted: Mutex<Vec<Arc<Peer>>>,
}

impl Service for Answering {
    fn capabilities(&self, _ipv6: bool) -> u64 {
        caps::ROUTER
    }

    fn greeted(&self, peer: &Arc<Peer>) {
        self.greeted.lock().unwrap().push(peer.clone());
    }

    fn serve(self: Arc<Self>, frame: Frame, exchange: Exchange) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            if frame.frame_type == frame_type::KAD_REQUEST {
                let load = u32::try_from(frame.body.len()).unwrap();
                exchange.answer(frame_type::KAD_ANSWER, &KadAnswer { load, ..KadAnswer::default() }).await;
            } else {
                exchange.refuse(ErrorCode::Unsupported, 0).await;
            }
        })
    }

    fn probed(&self, _probe: Probe) {}
}

struct Running {
    node: Arc<Node>,
    service: Arc<Answering>,
    address: SocketAddr,
}

#[derive(Default)]
struct NodeTest {
    nodes: Vec<Running>,
    connected: Option<Result<Arc<Peer>, DialError>>,
    answer: Option<Result<KadAnswer, Fault>>,
}

impl NodeTest {
    fn given_a_node_of(&mut self, network: &str, bind: SocketAddr) {
        let settings = NodeSettings {
            net: NetworkId::from_name(network.as_bytes()).unwrap(),
            agent: format!("node {}", self.nodes.len()),
            binds: vec![bind],
            declared_open: true,
        };
        let node = Node::open(NodeKey::generate(), settings, &(Arc::new(|_| false) as _)).unwrap();
        let service = Arc::new(Answering::default());
        node.serve(service.clone());
        let address = node.local_addr(bind.is_ipv6()).unwrap();
        self.nodes.push(Running { node, service, address });
    }

    fn given_two_nodes(&mut self) {
        self.given_a_node_of("njmule test", SocketAddr::from((Ipv4Addr::LOCALHOST, 0)));
        self.given_a_node_of("njmule test", SocketAddr::from((Ipv4Addr::LOCALHOST, 0)));
    }

    async fn given_the_first_connected_to_the_second(&mut self) {
        self.when_the_first_dials_the_second().await;
        self.then_they_are_connected();
    }

    async fn when_the_first_dials_the_second(&mut self) {
        let expected = Expected::Node(self.nodes[1].node.id());
        self.when_the_first_dials(expected).await;
    }

    async fn when_the_first_dials(&mut self, expected: Expected) {
        self.connected = Some(self.nodes[0].node.connect(expected, self.nodes[1].address).await);
    }

    async fn when_both_dial_each_other(&mut self) {
        let (one, two) = (&self.nodes[0], &self.nodes[1]);
        let (a, b) = tokio::join!(
            one.node.connect(Expected::Node(two.node.id()), two.address),
            two.node.connect(Expected::Node(one.node.id()), one.address),
        );
        b.unwrap();
        self.connected = Some(a);
    }

    async fn when_it_asks(&mut self, kind: u64, request: KadRequest) {
        let peer = self.connected.clone().unwrap().unwrap();
        self.answer = Some(peer.request(kind, &request, frame_type::KAD_ANSWER, WAIT).await);
    }

    async fn when_the_second_asks_on_the_same_connection(&mut self) {
        let first = self.nodes[0].node.id();
        let peer = self.nodes[1].node.connected(&Expected::Node(first)).unwrap();
        assert!(!peer.outbound);
        let request = KadRequest { target: vec![1; 16], ..KadRequest::default() };
        self.answer = Some(peer.request(frame_type::KAD_REQUEST, &request, frame_type::KAD_ANSWER, WAIT).await);
    }

    fn then_they_are_connected(&self) {
        let peer = self.connected.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(peer.id, self.nodes[1].node.id());
        assert!(peer.is_open());
    }

    fn then_each_knows_the_other(&self) {
        let (one, two) = (&self.nodes[0], &self.nodes[1]);
        let seen = self.connected.as_ref().unwrap().as_ref().unwrap().greeting().unwrap().clone();
        assert_eq!(seen.agent, "node 1");
        assert_eq!(seen.caps, caps::ROUTER);
        assert!(seen.nat.is_open());
        assert_eq!(seen.observed, Some(one.address));
        let accepted = two.node.connected(&Expected::Node(one.node.id())).unwrap();
        assert_eq!(accepted.greeting().unwrap().agent, "node 0");
        assert_eq!(accepted.address, one.address);
        assert_eq!(two.service.greeted.lock().unwrap().len(), 1);
    }

    fn then_the_dial_failed(&self) {
        assert!(matches!(self.connected, Some(Err(DialError::Failed(_)))), "{:?}", self.connected);
    }

    fn then_the_answer_came(&self, load: u32) {
        assert_eq!(self.answer.as_ref().unwrap().as_ref().unwrap().load, load);
    }

    fn then_the_request_was_refused(&self, fault: &Fault) {
        assert_eq!(self.answer.as_ref().unwrap().as_ref().unwrap_err(), fault);
    }

    async fn then_one_connection_is_left(&self) {
        let (one, two) = (&self.nodes[0], &self.nodes[1]);
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let (a, b) = (one.node.peers(), two.node.peers());
            let opener = if one.node.id() < two.node.id() { &a } else { &b };
            let open =
                |service: &Answering| service.greeted.lock().unwrap().iter().filter(|peer| peer.is_open()).count();
            if open(&one.service) == 1 && open(&two.service) == 1 && a.len() == 1 && b.len() == 1 {
                assert!(opener[0].outbound, "the lower node ID keeps the connection it opened");
                return;
            }
            assert!(Instant::now() < deadline, "{a:?} {b:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

#[tokio::test]
async fn should_connect_two_nodes_that_prove_their_keys_and_say_hello() {
    let mut test = NodeTest::default();
    test.given_two_nodes();

    test.when_the_first_dials_the_second().await;

    test.then_they_are_connected();
    test.then_each_knows_the_other();
}

#[tokio::test]
async fn should_connect_over_ipv6() {
    let mut test = NodeTest::default();
    for _ in 0..2 {
        test.given_a_node_of("njmule test", SocketAddr::from((Ipv6Addr::LOCALHOST, 0)));
    }

    test.when_the_first_dials_the_second().await;

    test.then_they_are_connected();
    test.then_each_knows_the_other();
}

#[tokio::test]
async fn should_connect_to_a_node_known_by_the_start_of_its_id() {
    let mut test = NodeTest::default();
    test.given_two_nodes();

    test.when_the_first_dials(Expected::Prefix(test.nodes[1].node.id().obf_id())).await;

    test.then_they_are_connected();
}

#[tokio::test]
async fn should_not_connect_to_another_node_than_the_one_dialled() {
    let mut test = NodeTest::default();
    test.given_two_nodes();
    // The same first 12 bytes unmask the datagrams: only the key tells the nodes apart.
    let mut other = test.nodes[1].node.id();
    other.0[15] ^= 1;

    test.when_the_first_dials(Expected::Node(other)).await;

    test.then_the_dial_failed();
}

#[tokio::test]
async fn should_not_hear_a_node_of_another_network() {
    let mut test = NodeTest::default();
    test.given_a_node_of("njmule test", SocketAddr::from((Ipv4Addr::LOCALHOST, 0)));
    test.given_a_node_of("another network", SocketAddr::from((Ipv4Addr::LOCALHOST, 0)));

    test.when_the_first_dials_the_second().await;

    test.then_the_dial_failed();
}

#[tokio::test]
async fn should_answer_a_request_on_an_exchange_of_its_own() {
    let mut test = NodeTest::default();
    test.given_two_nodes();
    test.given_the_first_connected_to_the_second().await;

    test.when_it_asks(frame_type::KAD_REQUEST, KadRequest { target: vec![7; 16], ..KadRequest::default() })
        .await;

    test.then_the_answer_came(18);
}

#[tokio::test]
async fn should_carry_requests_of_both_sides_on_one_connection() {
    let mut test = NodeTest::default();
    test.given_two_nodes();
    test.given_the_first_connected_to_the_second().await;

    test.when_the_second_asks_on_the_same_connection().await;

    test.then_the_answer_came(18);
}

#[tokio::test]
async fn should_refuse_what_a_node_does_not_know_and_a_second_hello() {
    for (kind, code) in [(63, ErrorCode::Unsupported), (frame_type::HELLO, ErrorCode::Malformed)] {
        let mut test = NodeTest::default();
        test.given_two_nodes();
        test.given_the_first_connected_to_the_second().await;

        test.when_it_asks(kind, KadRequest::default()).await;

        test.then_the_request_was_refused(&Fault::Refused(code, 0));
    }
}

#[tokio::test]
async fn should_keep_one_connection_when_two_nodes_dial_each_other_at_once() {
    let mut test = NodeTest::default();
    test.given_two_nodes();

    test.when_both_dial_each_other().await;

    test.then_one_connection_is_left().await;
}
