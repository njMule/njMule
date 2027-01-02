// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hole punching (`Protocol.md` §9.5): a node nobody reaches is asked through one of its relays to send to us, which opens
//! its router for our handshake.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand::RngExt;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};

use crate::ed3k::exchange::Fault;
use crate::ed3k::identity::NodeId;
use crate::ed3k::limit::PerMinute;
use crate::ed3k::lock;
use crate::ed3k::nat::NatClass;
use crate::ed3k::node::{DialError, Node, Peer};
use crate::ed3k::relay::{Refusal, Relays, seen_bit};
use crate::ed3k::socket::Probe;
use crate::ed3k::tls::Expected;
use crate::ed3k::transport::HostGroup;
use crate::ed3k::wire::{ErrorCode, Punch, decode_endpoint, encode_endpoint, frame_type};
use crate::util::instants;

// A direct dial has this long before a relay is asked.
const HEAD_START: Duration = Duration::from_secs(2);
const BEHIND_IPV6: Duration = Duration::from_millis(250);
const RELAY_WAIT: Duration = Duration::from_secs(7);
const HANDSHAKE_WAIT: Duration = Duration::from_secs(8);
const TRIES: usize = 3;
const GIVEN_UP: Duration = Duration::from_secs(30 * 60);
const RELAY_BUSY: Duration = Duration::from_secs(60);

const PUNCHES: usize = 30;
const PUNCHES_PER_HOST: usize = 3;
const PROBING: Duration = Duration::from_secs(5);
const PROBES: usize = 50;
// To an endpoint the relay did not see itself: a false claim would aim our probes at somebody else.
const PROBES_UNSEEN: usize = 3;
const PROBES_PER_HOST: usize = 100;

/// Where a node is found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Whereabouts {
    pub endpoints: Vec<SocketAddr>,
    pub relays: Vec<(NodeId, SocketAddr)>,
}

// Our own addresses: a node marked unreachable may be reached from another one.
type Place = [Option<SocketAddr>; 2];

/// Reaches nodes through their relays, and lets others reach us through ours.
pub struct Punching {
    node: Arc<Node>,
    relays: Arc<Relays>,
    // Our punches under way, by their nonce, which the probes of the other side bring.
    awaited: Mutex<HashMap<u64, mpsc::UnboundedSender<SocketAddr>>>,
    given_up: Mutex<HashMap<NodeId, (Instant, Place)>>,
    // When a relay may be asked for a node again.
    waits: Mutex<HashMap<(NodeId, NodeId), Instant>>,
    started: Mutex<PerMinute<Option<HostGroup>>>,
    probed: Mutex<PerMinute<HostGroup>>,
}

// What came of asking a relay.
enum Answered {
    /// The other side sends to us from these endpoints.
    At(Vec<SocketAddr>),
    /// It sees no way for the two of us.
    Declined,
    Failed,
}

// The handshakes with one node, one per address.
struct Dialling {
    node: Arc<Node>,
    target: NodeId,
    dials: JoinSet<(SocketAddr, Result<Arc<Peer>, DialError>)>,
    running: HashMap<SocketAddr, AbortHandle>,
}

impl Dialling {
    fn start(&mut self, address: SocketAddr, after: Duration) {
        let (node, target) = (self.node.clone(), self.target);
        let dial = self.dials.spawn(async move {
            tokio::time::sleep(after).await;
            (address, node.connect(Expected::Node(target), address).await)
        });
        self.running.insert(address, dial);
    }

    // Dials an address the other side has just begun to send from. A dial under way starts over, for its first packets to
    // come while the way is open, unless the other side has answered it already.
    fn start_over(&mut self, address: SocketAddr) {
        if self.running.contains_key(&address) && self.node.has_heard_from(address) {
            return;
        }
        if let Some(dial) = self.running.remove(&address) {
            dial.abort();
        }
        self.start(address, Duration::ZERO);
    }

    // The first connection; none once every dial failed.
    async fn connected(&mut self) -> Option<Arc<Peer>> {
        while let Some(ended) = self.dials.join_next().await {
            match ended {
                Ok((_, Ok(peer))) => return Some(peer),
                Ok((address, Err(e))) => {
                    self.running.remove(&address);
                    tracing::trace!("No ed3k node at {address}: {e}");
                }
                // Started over.
                Err(_) => {}
            }
        }
        None
    }

    // As above, but for as long as it is waited for.
    async fn connected_or_wait(&mut self) -> Arc<Peer> {
        match self.connected().await {
            Some(peer) => peer,
            None => std::future::pending().await,
        }
    }
}

impl Punching {
    pub fn new(node: Arc<Node>, relays: Arc<Relays>) -> Self {
        Self {
            node,
            relays,
            awaited: Mutex::default(),
            given_up: Mutex::default(),
            waits: Mutex::default(),
            started: Mutex::default(),
            probed: Mutex::default(),
        }
    }

    /// The relays we are reached through, as requests list them: over IPv4, then over IPv6.
    pub fn our_relays(&self) -> [Vec<u8>; 2] {
        self.relays.lists()
    }

    fn place(&self) -> Place {
        [false, true].map(|ipv6| self.node.advertised(ipv6))
    }

    // ---- as the one who reaches out

    /// The connection with a node: one that is up, a direct one, or one through the hole its relays have it make.
    pub async fn connect(&self, target: NodeId, at: &Whereabouts) -> Option<Arc<Peer>> {
        if let Some(peer) = self.node.connected(&Expected::Node(target)) {
            return Some(peer);
        }
        let may_dial = |address: &SocketAddr| self.node.is_acceptable(*address) && self.node.speaks(address.is_ipv6());
        let mut dialling = Dialling { node: self.node.clone(), target, dials: JoinSet::new(), running: HashMap::new() };
        let over_ipv6 = at.endpoints.iter().any(|address| address.is_ipv6() && may_dial(address));
        for address in at.endpoints.iter().copied().filter(may_dial).collect::<HashSet<SocketAddr>>() {
            let waits = over_ipv6 && address.is_ipv4();
            dialling.start(address, if waits { BEHIND_IPV6 } else { Duration::ZERO });
        }
        let mut relays = at.relays.clone();
        relays.retain(|(id, address)| *id != self.node.id() && *id != target && may_dial(address));
        if relays.is_empty() || self.is_given_up(&target) {
            return dialling.connected().await;
        }
        if let Ok(Some(peer)) = tokio::time::timeout(HEAD_START, dialling.connected()).await {
            return Some(peer);
        }
        for _ in 0..TRIES {
            let asked = self.try_once(&mut dialling, &relays).await;
            match asked {
                Tried::Connected(peer) => return Some(peer),
                // Every relay has us wait.
                Tried::Nothing => return None,
                Tried::Hopeless => break,
                // Another relay first, the next time.
                Tried::Failed => relays.rotate_left(1),
            }
        }
        let now = Instant::now();
        let mut given_up = lock(&self.given_up);
        given_up.retain(|_, (until, _)| now < *until);
        given_up.insert(target, (instants::later(now, GIVEN_UP), self.place()));
        None
    }

    fn is_given_up(&self, target: &NodeId) -> bool {
        let place = self.place();
        lock(&self.given_up).get(target).is_some_and(|(until, from)| Instant::now() < *until && *from == place)
    }

    async fn try_once(&self, dialling: &mut Dialling, relays: &[(NodeId, SocketAddr)]) -> Tried {
        let target = dialling.target;
        let (mut asked, mut declined) = (0usize, 0usize);
        for (relay, address) in relays {
            let now = Instant::now();
            if lock(&self.waits).get(&(*relay, target)).is_some_and(|until| now < *until) {
                continue;
            }
            asked = asked.saturating_add(1);
            let nonce: u64 = rand::rng().random();
            let (sent_from, mut probes) = mpsc::unbounded_channel();
            let _awaited = Awaited::new(&self.awaited, nonce, sent_from);
            let answered = tokio::select! {
                peer = dialling.connected_or_wait() => return Tried::Connected(peer),
                answered = self.ask(*relay, *address, target, nonce) => answered,
            };
            let endpoints = match answered {
                Answered::At(endpoints) => endpoints,
                Answered::Declined => {
                    declined = declined.saturating_add(1);
                    continue;
                }
                Answered::Failed => continue,
            };
            for endpoint in &endpoints {
                dialling.start_over(*endpoint);
            }
            let over = tokio::time::sleep(HANDSHAKE_WAIT);
            tokio::pin!(over);
            // The probes may leave from another address than the relay saw: one more is dialled in each family.
            let mut probed = [false; 2];
            loop {
                tokio::select! {
                    peer = dialling.connected_or_wait() => return Tried::Connected(peer),
                    Some(from) = probes.recv() => {
                        let [v4, v6] = &mut probed;
                        let taken = if from.is_ipv6() { v6 } else { v4 };
                        if !*taken && !endpoints.contains(&from) && self.node.is_acceptable(from) {
                            *taken = true;
                            dialling.start_over(from);
                        }
                    }
                    () = &mut over => return Tried::Failed,
                }
            }
        }
        match asked {
            0 => Tried::Nothing,
            asked if declined == asked && asked == relays.len() => Tried::Hopeless,
            _ => Tried::Failed,
        }
    }

    async fn ask(&self, relay: NodeId, address: SocketAddr, target: NodeId, nonce: u64) -> Answered {
        let asking = async {
            let relay = self.node.connect(Expected::Node(relay), address).await.map_err(|_| Fault::Ended)?;
            let ipv6 = relay.address.is_ipv6();
            let punch = self.our_side(&relay, Punch { peer_id: target.0.to_vec(), nonce, ..Punch::default() });
            let answer: Punch = relay.request(frame_type::PUNCH, &punch, frame_type::PUNCH, RELAY_WAIT).await?;
            Ok((ipv6, answer))
        };
        match tokio::time::timeout(RELAY_WAIT, asking).await.unwrap_or(Err(Fault::TimedOut)) {
            Ok((_, answer)) => self.read_answer(&target, &answer),
            Err(Fault::Refused(ErrorCode::Busy, wait)) => {
                let wait = if wait == 0 { RELAY_BUSY } else { Duration::from_secs(u64::from(wait)) };
                let now = Instant::now();
                let mut waits = lock(&self.waits);
                waits.retain(|_, until| now < *until);
                waits.insert((relay, target), instants::later(now, wait));
                Answered::Failed
            }
            Err(e) => {
                tracing::debug!("ed3k relay {relay} does not lead to {target}: {e}");
                Answered::Failed
            }
        }
    }

    // `punch` with our endpoints and class as `relay` needs them: in the family it sees us in there is always one.
    fn our_side(&self, relay: &Peer, punch: Punch) -> Punch {
        let [ep4, ep6] =
            [false, true].map(|ipv6| self.our_endpoint(relay, ipv6).map(encode_endpoint).unwrap_or_default());
        Punch { ep4, ep6, nat: self.node.nat_class(relay.address.is_ipv6()) as u32, ..punch }
    }

    fn our_endpoint(&self, relay: &Peer, ipv6: bool) -> Option<SocketAddr> {
        let seen = || relay.greeting().filter(|_| relay.address.is_ipv6() == ipv6).and_then(|hello| hello.observed);
        self.node.advertised(ipv6).or_else(seen)
    }

    fn read_answer(&self, target: &NodeId, answer: &Punch) -> Answered {
        let Some([v4, v6]) = endpoints(answer).filter(|_| answer.peer_id == target.0 && is_seen(answer)) else {
            return Answered::Failed;
        };
        let usable = |at: &SocketAddr| {
            self.node.is_acceptable(*at) && self.node.speaks(at.is_ipv6()) && !self.is_hopeless(answer, at.is_ipv6())
        };
        let endpoints: Vec<SocketAddr> = [v6, v4].into_iter().flatten().filter(usable).collect();
        if endpoints.is_empty() { Answered::Declined } else { Answered::At(endpoints) }
    }

    // Two symmetric routers each give a port the other side cannot know. What the other says holds for one family.
    fn is_hopeless(&self, punch: &Punch, ipv6: bool) -> bool {
        punch.seen == seen_bit(ipv6)
            && NatClass::from_wire(punch.nat) == NatClass::Symmetric
            && self.node.nat_class(ipv6) == NatClass::Symmetric
    }

    /// A probe of the other side of a punch came.
    pub fn probed(&self, probe: &Probe) {
        if let Some(awaited) = lock(&self.awaited).get(&probe.nonce) {
            let _ = awaited.send(probe.from);
        }
    }

    // ---- as the one who is reached

    /// Answers a `Punch` a relay of ours passed on, and sends to its initiator for a while.
    pub fn answer(&self, relay: &Arc<Peer>, punch: &Punch) -> Result<Punch, Refusal> {
        if !is_seen(punch) {
            return Err((ErrorCode::Malformed, 0));
        }
        if !self.relays.is_ours(relay) {
            return Err((ErrorCode::Denied, 0));
        }
        let malformed = (ErrorCode::Malformed, 0);
        let initiator = NodeId(punch.peer_id.as_slice().try_into().map_err(|_| malformed)?);
        let theirs = endpoints(punch).ok_or(malformed)?;
        let mut answer = self.our_side(relay, Punch { peer_id: initiator.0.to_vec(), ..Punch::default() });
        let mut reached = Vec::new();
        for (ipv6, theirs) in [false, true].into_iter().zip(theirs) {
            let ours = if ipv6 { &mut answer.ep6 } else { &mut answer.ep4 };
            let usable = theirs.filter(|at| self.node.is_acceptable(*at) && self.node.speaks(ipv6));
            match usable.filter(|_| !ours.is_empty() && !self.is_hopeless(punch, ipv6)) {
                Some(at) => reached.push((at, punch.seen == seen_bit(ipv6))),
                None => ours.clear(),
            }
        }
        if reached.is_empty() {
            return Ok(answer);
        }
        {
            let now = Instant::now();
            let mut started = lock(&self.started);
            let hosts: HashSet<HostGroup> = reached.iter().map(|(at, _)| HostGroup::of(at.ip())).collect();
            let waits = hosts.iter().map(|host| started.wait(&Some(*host), PUNCHES_PER_HOST, now));
            if waits.collect::<Vec<_>>().iter().any(Option::is_some) || !started.may(None, PUNCHES, now) {
                return Err((ErrorCode::Busy, 60));
            }
            for host in hosts {
                started.count(Some(host), now);
            }
        }
        let share = PROBES.checked_div(reached.len()).unwrap_or(0);
        for (at, seen) in reached {
            let most = if seen { share } else { PROBES_UNSEEN };
            tokio::spawn(probe(self.node.clone(), at, initiator, punch.nonce, self.allowed(at, most)));
        }
        Ok(answer)
    }

    // How many probes may go to a host now, of `most`; they count as sent.
    fn allowed(&self, at: SocketAddr, most: usize) -> usize {
        let (host, now) = (HostGroup::of(at.ip()), Instant::now());
        let mut probed = lock(&self.probed);
        (0..most).take_while(|_| probed.may(host, PROBES_PER_HOST, now)).count()
    }
}

enum Tried {
    Connected(Arc<Peer>),
    Failed,
    /// Every relay says that no punch can work.
    Hopeless,
    Nothing,
}

// A nonce that is awaited while this lives.
struct Awaited<'a> {
    all: &'a Mutex<HashMap<u64, mpsc::UnboundedSender<SocketAddr>>>,
    nonce: u64,
}

impl<'a> Awaited<'a> {
    fn new(
        all: &'a Mutex<HashMap<u64, mpsc::UnboundedSender<SocketAddr>>>,
        nonce: u64,
        sent_from: mpsc::UnboundedSender<SocketAddr>,
    ) -> Self {
        lock(all).insert(nonce, sent_from);
        Self { all, nonce }
    }
}

impl Drop for Awaited<'_> {
    fn drop(&mut self) {
        lock(self.all).remove(&self.nonce);
    }
}

// Whether a relay passed it on, and says which endpoint it saw.
fn is_seen(punch: &Punch) -> bool {
    matches!(punch.seen, 1 | 2)
}

// The endpoints of a `Punch` over IPv4 and IPv6; none for a malformed one.
fn endpoints(punch: &Punch) -> Option<[Option<SocketAddr>; 2]> {
    let read = |bytes: &[u8], length: usize| match bytes.len() {
        0 => Some(None),
        long if long == length => decode_endpoint(bytes).map(Some),
        _ => None,
    };
    Some([read(&punch.ep4, 6)?, read(&punch.ep6, 18)?])
}

async fn probe(node: Arc<Node>, to: SocketAddr, initiator: NodeId, nonce: u64, count: usize) {
    let until = instants::later(Instant::now(), PROBING);
    for _ in 0..count {
        if Instant::now() >= until || node.connected(&Expected::Node(initiator)).is_some() {
            return;
        }
        node.probe(to, &initiator.obf_id(), nonce);
        let pause = rand::rng().random_range(100..=300);
        tokio::time::sleep(Duration::from_millis(pause)).await;
    }
}
