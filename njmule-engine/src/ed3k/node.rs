// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our node on the `ed3k` network: the connections with other nodes, opened and accepted, their `Hello` and budgets
//! (`Protocol.md` §4.1, §4.6, §5.5). What the nodes ask for goes to the node's [`Service`].

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use prost::Message;
use quinn::{Connection, ConnectionError, Endpoint, EndpointConfig, Incoming, TokioRuntime, VarInt};
use tokio::task::JoinSet;

use crate::ed3k::exchange::{Exchange, Fault};
use crate::ed3k::identity::{NodeId, NodeKey, RoutingId};
use crate::ed3k::kad::{is_private_ip, is_routable_ip};
use crate::ed3k::lock;
use crate::ed3k::nat::{FamilyNatTracker, NatClass};
use crate::ed3k::obfs::NetworkId;
use crate::ed3k::socket::{Blocked, Counters, ObfsSocket, Opened, Port, Probe, canonical};
use crate::ed3k::tls::{self, Expected, Keeping, Tls};
use crate::ed3k::transport::{BudgetDecision, CloseCode, ConnectionBudget, HostGroup, IDLE_TIMEOUT, SiteGroup};
use crate::ed3k::wire::{ErrorCode, Frame, Hello, caps, decode_endpoint, encode_endpoint, frame_type};
use crate::net::shared_port::GuestPort;
use crate::net::udp_route::UdpRoute;
use crate::util::instants;

/// How long a dial may take, its `Hello` included.
pub const DIAL_TIMEOUT: Duration = Duration::from_secs(10);
// The first exchange must arrive whole within this, as must every request (§4.1, §5.5).
const REQUEST_WAIT: Duration = Duration::from_secs(30);
const MAX_TEXT: usize = 64;
const MAX_MALFORMED_PER_MINUTE: usize = 8;
const MAX_OPEN_PER_HOST: usize = 64;
const MAX_OPEN_PER_SITE: usize = 256;
const MAX_HANDSHAKES: usize = 256;
const BUSY_FIRST: Duration = Duration::from_secs(30);
const BUSY_MOST: Duration = Duration::from_secs(10 * 60);
const BUSY_RESET: Duration = Duration::from_secs(60);
const REAP_INTERVAL: Duration = Duration::from_secs(5);
// A connection that lost to another with the same peer ends once unused, between these (§4.6).
const LOSER_MIN: Duration = Duration::from_secs(5);
const LOSER_MAX: Duration = Duration::from_secs(60);
const PROBE_ALIVE: Duration = Duration::from_secs(5);
// Late datagrams of a closed connection still need its key.
const FORGET_AFTER: Duration = Duration::from_secs(1);

/// What a node is started with.
#[derive(Clone)]
pub struct NodeSettings {
    /// The network we are in, public unless named.
    pub net: NetworkId,
    /// What we call ourselves in `Hello`.
    pub agent: String,
    /// The addresses listened on, one per family at most.
    pub binds: Vec<SocketAddr>,
    /// The operator says other nodes reach us.
    pub declared_open: bool,
}

/// Serves what other nodes ask.
pub trait Service: Send + Sync + 'static {
    /// Our capability bits towards a peer of this family.
    fn capabilities(&self, ipv6: bool) -> u64;

    /// A connection is up and both sides said `Hello`.
    fn greeted(&self, peer: &Arc<Peer>);

    /// An exchange a peer opened, with its first frame.
    fn serve(self: Arc<Self>, frame: Frame, exchange: Exchange) -> BoxFuture<'static, ()>;

    fn probed(&self, probe: Probe);
}

/// What a peer said of itself, and of us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Greeting {
    pub caps: u64,
    pub agent: String,
    pub nat: NatClass,
    /// Our endpoint as the peer sees it.
    pub observed: Option<SocketAddr>,
    /// Where it says it listens, in the family of the connection at the address it was seen at.
    pub ep4: Option<SocketAddr>,
    pub ep6: Option<SocketAddr>,
}

/// A connection with another node.
pub struct Peer {
    pub id: NodeId,
    pub key: [u8; 32],
    pub address: SocketAddr,
    /// Whether we opened it.
    pub outbound: bool,
    connection: Connection,
    opened: Instant,
    greeting: OnceLock<Greeting>,
    holds: AtomicUsize,
    last_used: Mutex<Instant>,
    malformed: Mutex<Vec<Instant>>,
    // Lost to another connection with the same peer: nothing new is opened on it.
    lost: AtomicBool,
}

impl std::fmt::Debug for Peer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Peer({} at {}, outbound {})", self.id, self.address, self.outbound)
    }
}

impl Peer {
    fn new(connection: Connection, key: [u8; 32], address: SocketAddr, outbound: bool) -> Arc<Self> {
        let now = Instant::now();
        Arc::new(Self {
            id: NodeId::from_public_key(&key),
            key,
            address,
            outbound,
            connection,
            opened: now,
            greeting: OnceLock::new(),
            holds: AtomicUsize::new(0),
            last_used: Mutex::new(now),
            malformed: Mutex::default(),
            lost: AtomicBool::new(false),
        })
    }

    /// What it said in its `Hello`; a peer handed out has one.
    pub fn greeting(&self) -> Option<&Greeting> {
        self.greeting.get()
    }

    /// Whether it routes and is reachable in the family of this connection (§10.2).
    pub fn is_router(&self) -> bool {
        self.greeting().is_some_and(|hello| hello.caps & caps::ROUTER != 0 && hello.nat.is_open())
    }

    pub fn is_open(&self) -> bool {
        self.connection.close_reason().is_none()
    }

    /// Ends with the connection.
    pub(crate) async fn closed(&self) {
        self.connection.closed().await;
    }

    pub(crate) fn close(&self, code: CloseCode) {
        self.connection.close(VarInt::from_u32(code as u32), b"");
    }

    pub(crate) fn hold(&self) {
        self.holds.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn release(&self) {
        self.used();
        self.holds.fetch_sub(1, Ordering::Relaxed);
    }

    pub(crate) fn used(&self) {
        *lock(&self.last_used) = Instant::now();
    }

    /// How long no byte has come or gone on any exchange.
    pub fn idle_for(&self) -> Duration {
        lock(&self.last_used).elapsed()
    }

    fn in_use(&self) -> bool {
        self.holds.load(Ordering::Relaxed) > 0
    }

    /// Opens an exchange.
    pub async fn open(self: &Arc<Self>) -> Result<Exchange, Fault> {
        let (send, recv) = self.connection.open_bi().await.map_err(|_| Fault::Ended)?;
        Ok(Exchange::new(self, send, recv))
    }

    /// Asks one thing and waits for its one answer.
    pub async fn request<A: Message + Default>(
        self: &Arc<Self>,
        kind: u64,
        message: &impl Message,
        answer: u64,
        within: Duration,
    ) -> Result<A, Fault> {
        let asking = async {
            let mut exchange = self.open().await?;
            exchange.writer.write(kind, message).await?;
            exchange.writer.finish();
            exchange.reader.expect(answer).await
        };
        tokio::time::timeout(within, asking).await.unwrap_or(Err(Fault::TimedOut))
    }

    // Whether the peer still answers on this connection: a reset exchange is acknowledged by a live one.
    async fn answers(self: &Arc<Self>) -> bool {
        let before = self.connection.stats().udp_rx.datagrams;
        let Ok(mut exchange) = self.open().await else {
            return false;
        };
        exchange.writer.reset();
        drop(exchange);
        tokio::time::sleep(PROBE_ALIVE).await;
        self.is_open() && self.connection.stats().udp_rx.datagrams > before
    }

    fn sent_malformed(&self) -> bool {
        let now = Instant::now();
        let mut malformed = lock(&self.malformed);
        malformed.retain(|at| now.saturating_duration_since(*at) < Duration::from_secs(60));
        malformed.push(now);
        malformed.len() > MAX_MALFORMED_PER_MINUTE
    }
}

/// Why there is no connection with a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialError {
    /// Its address, or the node itself, is not one we dial.
    Refused(&'static str),
    /// It closed our last connections for being busy: not before the wait is over.
    Busy(Duration),
    Failed(String),
}

impl std::fmt::Display for DialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(why) => f.write_str(why),
            Self::Busy(wait) => write!(f, "busy for {} s more", wait.as_secs()),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

// One connection per peer and address family.
type PeerKey = (NodeId, bool);
type Dial = Arc<tokio::sync::Mutex<()>>;

/// Our node. It runs on the Tokio runtime it is started on, until closed or dropped.
pub struct Node {
    key: NodeKey,
    id: NodeId,
    settings: NodeSettings,
    tls: Tls,
    port: Port,
    socket: Arc<ObfsSocket>,
    dialling: Endpoint,
    accepting: Endpoint,
    service: OnceLock<Arc<dyn Service>>,
    peers: Mutex<HashMap<PeerKey, Arc<Peer>>>,
    dials: Mutex<HashMap<SocketAddr, Dial>>,
    // Nodes that closed a connection of ours with `BUSY`: until when they are left alone, and how long the wait was.
    busy: Mutex<HashMap<NodeId, (Instant, Duration)>>,
    budget: Mutex<ConnectionBudget>,
    banned_hosts: Mutex<HashMap<HostGroup, Instant>>,
    nat: Mutex<[FamilyNatTracker; 2]>,
    // The number of the port the others know us by.
    known_port: Mutex<Option<u16>>,
    handshakes: AtomicUsize,
    probes: Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Probe>>>,
    tasks: Mutex<JoinSet<()>>,
}

impl Node {
    /// Opens the port. Nothing is accepted until [`Node::serve`].
    pub fn open(key: NodeKey, settings: NodeSettings, blocked: &Blocked) -> io::Result<Arc<Self>> {
        let id = key.node_id();
        let tls = Tls::new(&key)?;
        let Opened { port, socket, dialling, accepting, probes, tasks } =
            ObfsSocket::open(&settings.binds, settings.net, id, blocked)?;
        let runtime = Arc::new(TokioRuntime);
        let dialling = Endpoint::new_with_abstract_socket(EndpointConfig::default(), None, dialling, runtime.clone())?;
        let accepting =
            Endpoint::new_with_abstract_socket(EndpointConfig::default(), Some(tls.server()?), accepting, runtime)?;
        let nat = Mutex::new(unseen(&settings, &socket));
        let known_port = Mutex::new(port_of(&socket));
        Ok(Arc::new(Self {
            key,
            id,
            settings,
            tls,
            port,
            socket,
            dialling,
            accepting,
            service: OnceLock::new(),
            peers: Mutex::default(),
            dials: Mutex::default(),
            busy: Mutex::default(),
            budget: Mutex::default(),
            banned_hosts: Mutex::default(),
            nat,
            known_port,
            handshakes: AtomicUsize::new(0),
            probes: Mutex::new(Some(probes)),
            tasks: Mutex::new(tasks),
        }))
    }

    /// Takes the connections of other nodes, whose requests `service` answers.
    pub fn serve(self: &Arc<Self>, service: Arc<dyn Service>) {
        if self.service.set(service.clone()).is_err() {
            return;
        }
        let mut tasks = lock(&self.tasks);
        tasks.spawn(accept(Arc::downgrade(self), self.accepting.clone()));
        tasks.spawn(reap(Arc::downgrade(self)));
        if let Some(mut probes) = lock(&self.probes).take() {
            tasks.spawn(async move {
                while let Some(probe) = probes.recv().await {
                    service.probed(probe);
                }
            });
        }
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn key(&self) -> &NodeKey {
        &self.key
    }

    pub fn net(&self) -> NetworkId {
        self.settings.net
    }

    pub fn is_named_network(&self) -> bool {
        self.settings.net.0.is_some()
    }

    pub fn local_addr(&self, ipv6: bool) -> Option<SocketAddr> {
        self.socket.local_addr(ipv6)
    }

    /// Whether we are a guest on the port of eD2K and Kad.
    pub fn is_guest(&self) -> bool {
        self.socket.is_guest()
    }

    /// Uses the port of eD2K and Kad from now on; the connections stay up.
    pub fn share(&self, port: GuestPort) {
        self.port.share(port);
        self.moved();
    }

    /// Has the datagrams of a port of its own travel along `route` from now on.
    pub fn set_route(&self, route: UdpRoute) {
        self.socket.set_route(route);
    }

    /// Listens at the addresses it was opened with, at another `port`.
    pub fn listen_at(&self, port: u16) -> io::Result<()> {
        let binds: Vec<SocketAddr> = self.settings.binds.iter().map(|at| SocketAddr::new(at.ip(), port)).collect();
        self.port.open(&binds)?;
        self.moved();
        Ok(())
    }

    /// Stops listening until the node gets a port again; a port of its own is free once this returns.
    pub async fn let_go(&self) {
        self.port.let_go().await;
    }

    /// The number of the port, while there is one.
    pub fn port(&self) -> Option<u16> {
        port_of(&self.socket)
    }

    fn moved(&self) {
        let now = self.port();
        let mut known = lock(&self.known_port);
        if *known != now {
            *known = now;
            // What others saw was the port before.
            *lock(&self.nat) = unseen(&self.settings, &self.socket);
        }
    }

    /// Whether we have a port in the family.
    pub fn speaks(&self, ipv6: bool) -> bool {
        self.socket.speaks(ipv6)
    }

    pub(crate) fn counters(&self) -> &Counters {
        &self.socket.counters
    }

    /// Whether an address is one of a node of our network (§8.2).
    pub fn is_acceptable(&self, address: SocketAddr) -> bool {
        let ip = address.ip();
        address.port() != 0
            && ip.to_canonical() == ip
            && (is_routable_ip(ip) || (self.is_named_network() && is_private_ip(ip) && !is_link_local_v6(ip)))
    }

    pub(crate) fn nat<T>(&self, ipv6: bool, work: impl FnOnce(&mut FamilyNatTracker) -> T) -> T {
        let mut nat = lock(&self.nat);
        let [v4, v6] = &mut *nat;
        work(if ipv6 { v6 } else { v4 })
    }

    pub fn nat_class(&self, ipv6: bool) -> NatClass {
        self.nat(ipv6, |nat| nat.class())
    }

    /// Our endpoint in a family as the network sees it, once it is known for sure.
    pub fn adopted_endpoint(&self, ipv6: bool) -> Option<SocketAddr> {
        self.nat(ipv6, |nat| nat.adopted_endpoint())
    }

    /// The routing ID of a node at `ip` (§6.3).
    pub fn routing_id(&self, id: &NodeId, ip: IpAddr) -> RoutingId {
        id.routing_id(ip, self.is_named_network())
    }

    pub fn peers(&self) -> Vec<Arc<Peer>> {
        lock(&self.peers).values().cloned().collect()
    }

    /// The connection with a node in either family, if one is up.
    pub fn connected(&self, expected: &Expected) -> Option<Arc<Peer>> {
        let peers = lock(&self.peers);
        peers.values().find(|peer| peer.is_open() && expected.matches(&peer.id)).cloned()
    }

    fn connected_in(&self, expected: &Expected, ipv6: bool) -> Option<Arc<Peer>> {
        let peers = lock(&self.peers);
        peers
            .iter()
            .find(|((id, family), peer)| *family == ipv6 && peer.is_open() && expected.matches(id))
            .map(|(_, peer)| peer.clone())
    }

    /// The connection with the node at `address`: the one that is up in this family, else a new one.
    pub async fn connect(self: &Arc<Self>, expected: Expected, address: SocketAddr) -> Result<Arc<Peer>, DialError> {
        self.connect_keeping(expected, address, Keeping::Usual).await
    }

    /// As [`Self::connect`], with an index node, whose connections may be silent for longer.
    pub(crate) async fn connect_to_index(
        self: &Arc<Self>,
        expected: Expected,
        address: SocketAddr,
    ) -> Result<Arc<Peer>, DialError> {
        let pinged = !self.nat_class(address.is_ipv6()).is_open();
        self.connect_keeping(expected, address, Keeping::Index { pinged }).await
    }

    async fn connect_keeping(
        self: &Arc<Self>,
        expected: Expected,
        address: SocketAddr,
        keeping: Keeping,
    ) -> Result<Arc<Peer>, DialError> {
        let ipv6 = address.is_ipv6();
        if let Some(peer) = self.connected_in(&expected, ipv6) {
            return Ok(peer);
        }
        if expected.matches(&self.id) {
            return Err(DialError::Refused("it is our own node"));
        }
        if !self.is_acceptable(address) || !self.speaks(ipv6) {
            return Err(DialError::Refused("not an address we dial"));
        }
        if let Expected::Node(id) = expected {
            let now = Instant::now();
            if lock(&self.budget).is_banned(&id, now) {
                return Err(DialError::Refused("the node is banned"));
            }
            if let Some((until, _)) = lock(&self.busy).get(&id)
                && now < *until
            {
                return Err(DialError::Busy(until.saturating_duration_since(now)));
            }
        }
        // One dial at a time towards an address: another asked meanwhile finds the connection of the first.
        let dial = lock(&self.dials).entry(address).or_default().clone();
        let result = {
            let _first = dial.lock().await;
            match self.connected_in(&expected, ipv6) {
                Some(peer) => Ok(peer),
                None => tokio::time::timeout(DIAL_TIMEOUT, self.dial(expected, address, keeping))
                    .await
                    .unwrap_or_else(|_| Err(DialError::Failed("no answer".to_owned()))),
            }
        };
        let mut dials = lock(&self.dials);
        if Arc::strong_count(&dial) <= 2 {
            dials.remove(&address);
        }
        result
    }

    async fn dial(
        self: &Arc<Self>,
        expected: Expected,
        address: SocketAddr,
        keeping: Keeping,
    ) -> Result<Arc<Peer>, DialError> {
        let failed = |e: &dyn std::fmt::Display| DialError::Failed(e.to_string());
        if !self.socket.expect(address, expected.obf_id()) {
            return Err(DialError::Refused("another node is connected at this address"));
        }
        let forget = Forget { socket: self.socket.clone(), address, done: false };
        let config = self.tls.client(expected, keeping).map_err(|e| failed(&e))?;
        let connecting = self.dialling.connect_with(config, address, tls::SERVER_NAME).map_err(|e| failed(&e))?;
        let connection = connecting.await.map_err(|e| failed(&e))?;
        let Some(key) = tls::peer_key(&connection) else {
            connection.close(VarInt::from_u32(CloseCode::NoKey as u32), b"");
            return Err(DialError::Failed("it showed no key".to_owned()));
        };
        let peer = Peer::new(connection, key, address, true);
        let closing = CloseUnless { peer: peer.clone(), keep: false };
        let hello: Hello = peer
            .request(frame_type::HELLO, &self.hello(address), frame_type::HELLO, REQUEST_WAIT)
            .await
            .map_err(|e| failed(&e))?;
        let greeting = self.greeting(&hello, address).ok_or_else(|| {
            peer.close(CloseCode::Protocol);
            DialError::Failed("its Hello is malformed".to_owned())
        })?;
        closing.kept();
        if let Some(observed) = greeting.observed {
            let now = Instant::now();
            self.nat(address.is_ipv6(), |nat| nat.observe(address.ip(), observed, now));
        }
        let _ = peer.greeting.set(greeting);
        Ok(self.admit(peer, forget))
    }

    // Our `Hello` for a peer seen at `address`.
    fn hello(&self, address: SocketAddr) -> Hello {
        let ipv6 = address.is_ipv6();
        let endpoint = |ipv6| self.advertised(ipv6).map(encode_endpoint).unwrap_or_default();
        Hello {
            caps: self.service.get().map_or(0, |service| service.capabilities(ipv6)),
            agent: self.settings.agent.clone(),
            observed: encode_endpoint(address),
            ep4: endpoint(false),
            ep6: endpoint(true),
            nat: self.nat_class(ipv6) as u32,
            nick: String::new(),
            puzzle: Vec::new(),
            dict: 0,
        }
    }

    /// The endpoint we tell other nodes in a family: the adopted one, else the best known.
    pub fn advertised(&self, ipv6: bool) -> Option<SocketAddr> {
        let port = self.local_addr(ipv6)?.port();
        self.nat(ipv6, |nat| nat.best_endpoint(port)).filter(|at| self.is_acceptable(*at))
    }

    // None for a malformed one (§5.5).
    fn greeting(&self, hello: &Hello, address: SocketAddr) -> Option<Greeting> {
        if hello.agent.len() > MAX_TEXT || hello.nick.len() > MAX_TEXT {
            return None;
        }
        let read = |bytes: &[u8], lengths: &[usize]| match bytes.len() {
            0 => Some(None),
            length if lengths.contains(&length) => {
                Some(decode_endpoint(bytes).filter(|endpoint| self.is_acceptable(*endpoint)))
            }
            _ => None,
        };
        let observed = read(&hello.observed, &[6, 18])?.filter(|at| at.is_ipv6() == address.is_ipv6());
        // In the connection's family the address is the one seen, whatever it says.
        let seen = |endpoint: SocketAddr| {
            let same = endpoint.is_ipv6() == address.is_ipv6();
            if same { SocketAddr::new(address.ip(), endpoint.port()) } else { endpoint }
        };
        Some(Greeting {
            caps: hello.caps,
            agent: hello.agent.chars().filter(|c| !c.is_control()).collect(),
            nat: NatClass::from_wire(hello.nat),
            observed,
            ep4: read(&hello.ep4, &[6])?.map(seen),
            ep6: read(&hello.ep6, &[18])?.map(seen),
        })
    }

    // Puts a greeted connection among the peers and watches it. Of two with one peer in one family, one is kept.
    fn admit(self: &Arc<Self>, peer: Arc<Peer>, forget: Forget) -> Arc<Peer> {
        let key = (peer.id, peer.address.is_ipv6());
        let now = Instant::now();
        let mut settling = None;
        let kept = {
            let mut peers = lock(&self.peers);
            match peers.get(&key).filter(|old| old.is_open()).cloned() {
                None => {
                    peers.insert(key, peer.clone());
                    peer.clone()
                }
                Some(old)
                    if old.outbound == peer.outbound
                        || (old.outbound && now.saturating_duration_since(old.opened) >= PROBE_ALIVE) =>
                {
                    // The peer may have lost its state: the old connection shows whether it is alive.
                    settling = Some(old);
                    peer.clone()
                }
                Some(old) => {
                    // Both dialled at once: both sides keep the connection its lower node ID opened.
                    let keep_new = peer.outbound == (self.id < peer.id);
                    let (kept, lost) = if keep_new { (peer.clone(), old) } else { (old, peer.clone()) };
                    peers.insert(key, kept.clone());
                    retire(lost);
                    kept
                }
            }
        };
        if let Some(old) = settling {
            tokio::spawn(settle(Arc::downgrade(self), old, peer.clone()));
        }
        tokio::spawn(watch(Arc::downgrade(self), peer.clone(), forget));
        tokio::spawn(serve_exchanges(Arc::downgrade(self), peer.clone()));
        if let Some(service) = self.service.get() {
            service.greeted(&peer);
        }
        kept
    }

    /// Bans a node for sending bad blocks, and the address it is at for an hour.
    pub fn ban(&self, peer: &Peer, how_long: Duration, host: Duration) {
        let now = Instant::now();
        lock(&self.budget).ban(peer.id, how_long, now);
        if !(self.is_named_network() && is_private_ip(peer.address.ip())) {
            lock(&self.banned_hosts).insert(HostGroup::of(peer.address.ip()), instants::later(now, host));
        }
        for other in self.peers() {
            if other.id == peer.id {
                other.close(CloseCode::Denied);
            }
        }
    }

    pub fn is_banned(&self, id: &NodeId) -> bool {
        lock(&self.budget).is_banned(id, Instant::now())
    }

    /// Asks the node starting with `obf_id` nothing, but shows it that a datagram of ours arrives (§9.3).
    pub(crate) fn probe(&self, to: SocketAddr, obf_id: &[u8; 12], nonce: u64) {
        self.socket.probe(to, obf_id, nonce);
    }

    pub(crate) fn has_heard_from(&self, address: SocketAddr) -> bool {
        self.socket.has_heard_from(address)
    }

    pub(crate) fn has_sent_to(&self, ip: IpAddr) -> bool {
        self.socket.has_sent_to(ip)
    }

    /// Closes every connection and the port.
    pub async fn close(&self) {
        let closed = VarInt::from_u32(CloseCode::Closed as u32);
        self.dialling.close(closed, b"");
        self.accepting.close(closed, b"");
        let _ = tokio::time::timeout(Duration::from_millis(500), async {
            self.dialling.wait_idle().await;
            self.accepting.wait_idle().await;
        })
        .await;
        let mut tasks = std::mem::take(&mut *lock(&self.tasks));
        tasks.shutdown().await;
        self.port.let_go().await;
    }

    // Whether the limits on open connections leave room for another from `ip` (§4.6).
    fn has_room(&self, ip: IpAddr) -> bool {
        if self.is_named_network() && is_private_ip(ip) {
            return true;
        }
        let peers = lock(&self.peers);
        let near = |same: &dyn Fn(IpAddr) -> bool| peers.values().filter(|peer| same(peer.address.ip())).count();
        let (host, site) = (HostGroup::of(ip), SiteGroup::of(ip));
        near(&|other| HostGroup::of(other) == host) < MAX_OPEN_PER_HOST
            && near(&|other| SiteGroup::of(other) == site) < MAX_OPEN_PER_SITE
    }

    fn is_host_banned(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut banned = lock(&self.banned_hosts);
        banned.retain(|_, until| now < *until);
        banned.contains_key(&HostGroup::of(ip))
    }

    // A connection another node opened: its budget, then its `Hello`.
    async fn take(self: &Arc<Self>, incoming: Incoming) -> Result<(), String> {
        let connection = incoming.accept().map_err(|e| e.to_string())?.await.map_err(|e| e.to_string())?;
        let address = canonical(connection.remote_address());
        let unasked = self.socket.came_unasked(address);
        self.socket.validated(address);
        let refuse = |code: CloseCode| {
            connection.close(VarInt::from_u32(code as u32), b"");
            Err(format!("{code:?}"))
        };
        let Some(key) = tls::peer_key(&connection) else {
            return refuse(CloseCode::NoKey);
        };
        let id = NodeId::from_public_key(&key);
        let exempt = self.is_named_network() && is_private_ip(address.ip());
        match lock(&self.budget).admit(id, address.ip(), exempt, Instant::now()) {
            BudgetDecision::Admit => {}
            BudgetDecision::RefuseBusy => return refuse(CloseCode::Busy),
            BudgetDecision::BanDenied => return refuse(CloseCode::Denied),
        }
        if id == self.id || !self.has_room(address.ip()) {
            return refuse(CloseCode::Busy);
        }
        let peer = Peer::new(connection.clone(), key, address, false);
        let closing = CloseUnless { peer: peer.clone(), keep: false };
        let greeted = async {
            let (send, recv) = connection.accept_bi().await.map_err(|_| Fault::Ended)?;
            let mut exchange = Exchange::new(&peer, send, recv);
            let hello = match exchange.reader.expect::<Hello>(frame_type::HELLO).await {
                Ok(hello) => hello,
                Err(Fault::Malformed | Fault::Refused(..)) => {
                    exchange.refuse(ErrorCode::Malformed, 0).await;
                    return Err(Fault::Protocol);
                }
                Err(other) => return Err(other),
            };
            let Some(greeting) = self.greeting(&hello, address) else {
                exchange.refuse(ErrorCode::Malformed, 0).await;
                return Err(Fault::Protocol);
            };
            exchange.writer.write(frame_type::HELLO, &self.hello(address)).await?;
            exchange.writer.finish();
            Ok(greeting)
        };
        match tokio::time::timeout(REQUEST_WAIT, greeted).await {
            Ok(Ok(greeting)) => {
                let _ = peer.greeting.set(greeting);
            }
            _ => return refuse(CloseCode::Protocol),
        }
        if unasked {
            self.nat(address.is_ipv6(), |nat| nat.reached_unasked(address.ip(), Instant::now()));
        }
        closing.kept();
        // Nothing to forget: only dials are expected at an address.
        let forget = Forget { socket: self.socket.clone(), address, done: true };
        self.admit(peer, forget);
        Ok(())
    }

    fn closed(&self, peer: &Arc<Peer>, error: &ConnectionError) {
        let key = (peer.id, peer.address.is_ipv6());
        {
            let mut peers = lock(&self.peers);
            if peers.get(&key).is_some_and(|known| Arc::ptr_eq(known, peer)) {
                peers.remove(&key);
            }
        }
        let now = Instant::now();
        let mut busy = lock(&self.busy);
        busy.retain(|_, (until, _)| now.saturating_duration_since(*until) < BUSY_MOST);
        match error {
            ConnectionError::ApplicationClosed(close)
                if peer.outbound && CloseCode::from_wire(close.error_code.into_inner()) == CloseCode::Busy =>
            {
                let wait = busy.get(&peer.id).map_or(BUSY_FIRST, |(_, wait)| wait.saturating_mul(2).min(BUSY_MOST));
                busy.insert(peer.id, (instants::later(now, wait), wait));
            }
            _ if now.saturating_duration_since(peer.opened) >= BUSY_RESET => {
                busy.remove(&peer.id);
            }
            _ => {}
        }
    }
}

fn port_of(socket: &ObfsSocket) -> Option<u16> {
    socket.local_addr(false).or_else(|| socket.local_addr(true)).map(|at| at.port())
}

// How others see us before any of them told.
fn unseen(settings: &NodeSettings, socket: &ObfsSocket) -> [FamilyNatTracker; 2] {
    let mut nat = [FamilyNatTracker::new(), FamilyNatTracker::new()];
    for (ipv6, tracker) in [false, true].into_iter().zip(&mut nat) {
        let Some(own) = socket.local_addr(ipv6) else {
            continue;
        };
        // Where no router can be in front, our address is the socket's (§9.2).
        let plain = !own.ip().is_unspecified()
            && (is_routable_ip(own.ip()) || (settings.net.0.is_some() && is_private_ip(own.ip())));
        if settings.declared_open {
            tracker.declare_open(plain.then_some(own));
        } else if plain && is_private_ip(own.ip()) {
            tracker.adopt(own);
        }
    }
    nat
}

impl Drop for Node {
    fn drop(&mut self) {
        let closed = VarInt::from_u32(CloseCode::Closed as u32);
        self.dialling.close(closed, b"");
        self.accepting.close(closed, b"");
    }
}

fn is_link_local_v6(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(ip) if ip.is_unicast_link_local())
}

// Closes a connection whose greeting is given up halfway.
struct CloseUnless {
    peer: Arc<Peer>,
    keep: bool,
}

impl CloseUnless {
    fn kept(mut self) {
        self.keep = true;
    }
}

impl Drop for CloseUnless {
    fn drop(&mut self) {
        if !self.keep {
            self.peer.close(CloseCode::Closed);
        }
    }
}

// Ends what the socket expects at a dialled address.
struct Forget {
    socket: Arc<ObfsSocket>,
    address: SocketAddr,
    done: bool,
}

impl Drop for Forget {
    fn drop(&mut self) {
        if !self.done {
            self.socket.forget(self.address);
        }
    }
}

// Marks a connection lost to another, closing it once nothing uses it.
fn retire(peer: Arc<Peer>) {
    peer.lost.store(true, Ordering::Relaxed);
    tokio::spawn(async move {
        let since = Instant::now();
        tokio::time::sleep(LOSER_MIN).await;
        while peer.is_open() && peer.in_use() && since.elapsed() < LOSER_MAX {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        peer.close(CloseCode::Closed);
    });
}

// A peer opened another connection while an old one is up: the old one stays if it still answers, its opener not
// needing two; the rule of simultaneous dials decides when each side opened one.
async fn settle(node: Weak<Node>, old: Arc<Peer>, new: Arc<Peer>) {
    let alive = old.answers().await;
    let Some(node) = node.upgrade() else {
        return;
    };
    let keep_old = alive && (old.outbound == new.outbound || old.outbound == (node.id < new.id));
    let (kept, lost) = if keep_old { (old, new) } else { (new, old) };
    lock(&node.peers).insert((kept.id, kept.address.is_ipv6()), kept);
    if alive { retire(lost) } else { lost.close(CloseCode::Closed) }
}

async fn watch(node: Weak<Node>, peer: Arc<Peer>, forget: Forget) {
    let error = peer.connection.closed().await;
    if let Some(node) = node.upgrade() {
        node.closed(&peer, &error);
    }
    tracing::debug!(peer = %peer.id, address = %peer.address, "ed3k connection over: {error}");
    tokio::time::sleep(FORGET_AFTER).await;
    drop(forget);
}

async fn accept(node: Weak<Node>, endpoint: Endpoint) {
    while let Some(incoming) = endpoint.accept().await {
        let Some(node) = node.upgrade() else {
            return;
        };
        let from = canonical(incoming.remote_address());
        if node.is_host_banned(from.ip()) || node.handshakes.load(Ordering::Relaxed) >= MAX_HANDSHAKES {
            incoming.ignore();
            continue;
        }
        node.handshakes.fetch_add(1, Ordering::Relaxed);
        tokio::spawn(async move {
            if let Err(e) = node.take(incoming).await {
                tracing::debug!("No ed3k connection from {from}: {e}");
            }
            node.handshakes.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

// The exchanges a peer opens, each served in a task of its own.
async fn serve_exchanges(node: Weak<Node>, peer: Arc<Peer>) {
    while let Ok((send, recv)) = peer.connection.accept_bi().await {
        let Some(service) = node.upgrade().and_then(|node| node.service.get().cloned()) else {
            return;
        };
        let mut exchange = Exchange::new(&peer, send, recv);
        let peer = peer.clone();
        tokio::spawn(async move {
            match tokio::time::timeout(REQUEST_WAIT, exchange.reader.read()).await {
                // `Hello` is the first exchange alone.
                Ok(Ok(frame)) if frame.frame_type == frame_type::HELLO => {
                    exchange.refuse(ErrorCode::Malformed, 0).await;
                }
                Ok(Ok(frame)) => service.serve(frame, exchange).await,
                Ok(Err(Fault::Malformed)) => {
                    if peer.sent_malformed() {
                        peer.close(CloseCode::Protocol);
                    } else {
                        exchange.refuse(ErrorCode::Malformed, 0).await;
                    }
                }
                Ok(Err(Fault::Unsupported)) => exchange.refuse(ErrorCode::Unsupported, 0).await,
                Ok(Err(_)) | Err(_) => exchange.writer.reset(),
            }
        });
    }
}

// Connections nobody uses end after the idle time: they are kept alive only while an exchange is held.
async fn reap(node: Weak<Node>) {
    loop {
        tokio::time::sleep(REAP_INTERVAL).await;
        let Some(node) = node.upgrade() else {
            return;
        };
        let now = Instant::now();
        for peer in node.peers() {
            let idle = now.saturating_duration_since(*lock(&peer.last_used));
            if !peer.in_use() && idle >= IDLE_TIMEOUT {
                peer.close(CloseCode::Closed);
            }
        }
    }
}
