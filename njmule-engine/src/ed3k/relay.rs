// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Relays (`Protocol.md` §9.4): nodes that pass the signals of a hole punch on to those nobody reaches. We hold places at
//! some while we are not reached ourselves, and give places to others while we are.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand::seq::SliceRandom;

use crate::ed3k::dht::Dht;
use crate::ed3k::exchange::{Fault, Hold};
use crate::ed3k::identity::NodeId;
use crate::ed3k::kad::is_private_ip;
use crate::ed3k::limit::PerMinute;
use crate::ed3k::lock;
use crate::ed3k::nat::NatClass;
use crate::ed3k::node::{Node, Peer};
use crate::ed3k::tls::Expected;
use crate::ed3k::transport::{BlockGroup, HostGroup, IDLE_TIMEOUT, SiteGroup};
use crate::ed3k::wire::{
    ErrorCode, Punch, Relay, caps, decode_endpoint, encode_compact_node, encode_endpoint, frame_type,
};
use crate::util::instants;

/// Relays a node lists in a family, and holds places at.
pub const RELAYS: usize = 2;
const CHECK_EVERY: Duration = Duration::from_secs(5);
const ANSWER_WAIT: Duration = Duration::from_secs(5);
const BUSY_PAUSE: Duration = Duration::from_secs(30 * 60);
// Routers dialled in one round of the search for a relay.
const TRIES: usize = 4;

const PLACES: usize = 16;
const PER_HOST: usize = 2;
const PER_SITE: usize = 4;
const PER_BLOCK: usize = PLACES / 2;
const FORWARD_WAIT: Duration = Duration::from_secs(5);
const FORWARDS_PER_LEAF: usize = 30;
const FORWARDS_PER_ASKER: usize = 3;

/// The bit of `Punch.seen` for a family.
pub fn seen_bit(ipv6: bool) -> u32 {
    if ipv6 { 2 } else { 1 }
}

/// A refusal: the code and the seconds to wait before asking again.
pub type Refusal = (ErrorCode, u32);

// What we passed on within a minute: to each leaf, and for each host that asked for it.
#[derive(Default)]
struct Forwarded {
    to_leaf: PerMinute<NodeId>,
    by_asker: PerMinute<(HostGroup, NodeId)>,
}

/// The places we hold and give.
pub struct Relays {
    node: Arc<Node>,
    dht: Arc<Dht>,
    // How long we wait to learn whether others reach us before we take relays without knowing.
    patience: Duration,
    started: Instant,
    ours: Mutex<Vec<Hold>>,
    // Relays without a free place, left alone for a while.
    busy: Mutex<HashMap<NodeId, Instant>>,
    // The connections of each leaf with a place here, the one that reserved last at the end.
    leaves: Mutex<HashMap<NodeId, Vec<Hold>>>,
    forwarded: Mutex<Forwarded>,
}

impl Relays {
    pub fn new(node: Arc<Node>, dht: Arc<Dht>, patience: Duration) -> Self {
        Self {
            node,
            dht,
            patience,
            started: Instant::now(),
            ours: Mutex::default(),
            busy: Mutex::default(),
            leaves: Mutex::default(),
            forwarded: Mutex::default(),
        }
    }

    // ---- as a leaf

    /// Keeps places at relays while we need them, for as long as it is polled.
    pub async fn run(self: Arc<Self>) {
        loop {
            for ipv6 in [false, true] {
                self.keep(ipv6).await;
            }
            lock(&self.leaves).retain(|_, held| {
                held.retain(|hold| hold.peer().is_open());
                !held.is_empty()
            });
            tokio::time::sleep(CHECK_EVERY).await;
        }
    }

    fn is_closed(&self, ipv6: bool) -> bool {
        let known = self.node.advertised(ipv6).is_some();
        known
            && match self.node.nat_class(ipv6) {
                NatClass::Open => false,
                NatClass::Unknown => {
                    self.node.nat(ipv6, |nat| nat.is_proven_closed()) || self.started.elapsed() >= self.patience
                }
                NatClass::Cone | NatClass::Symmetric => true,
            }
    }

    // Two relays in a family that is closed; one is enough in IPv6 when IPv4 is closed too.
    fn wanted(&self, ipv6: bool) -> usize {
        match (self.is_closed(ipv6), ipv6 && self.is_closed(false)) {
            (false, _) => 0,
            (true, false) => RELAYS,
            (true, true) => 1,
        }
    }

    async fn keep(&self, ipv6: bool) {
        let wanted = self.wanted(ipv6);
        let (held, spare) = {
            let mut ours = lock(&self.ours);
            ours.retain(|hold| hold.peer().is_open());
            let in_family = |hold: &Hold| hold.peer().address.is_ipv6() == ipv6;
            let held = ours.iter().filter(|hold| in_family(hold)).count();
            let spare = (held > wanted).then(|| ours.iter().position(in_family)).flatten().map(|at| ours.remove(at));
            (held, spare)
        };
        if let Some(spare) = &spare {
            let _ = ask(spare.peer(), false).await;
        }
        for _ in held..wanted {
            if !self.find(ipv6).await {
                break;
            }
        }
    }

    // Takes one more place, at a node of another network than those we hold.
    async fn find(&self, ipv6: bool) -> bool {
        let now = Instant::now();
        let held: Vec<(NodeId, SocketAddr)> = self.ours().iter().map(|peer| (peer.id, peer.address)).collect();
        let free = |id: &NodeId, address: SocketAddr| {
            let site = SiteGroup::of(address.ip());
            // A relay may hold our place in the other family too.
            let apart = |other: &NodeId, at: &SocketAddr| match other == id {
                true => *at != address,
                false => self.node.is_named_network() || SiteGroup::of(at.ip()) != site,
            };
            held.iter().all(|(other, at)| apart(other, at))
                && lock(&self.busy).get(id).is_none_or(|until| now >= *until)
        };
        let offers =
            |peer: &Peer| peer.greeting().is_some_and(|hello| hello.caps & caps::RELAY != 0 && hello.nat.is_open());
        let mut connected = self.node.peers();
        connected.retain(|peer| peer.outbound && peer.address.is_ipv6() == ipv6 && peer.is_open() && offers(peer));
        for peer in connected {
            if free(&peer.id, peer.address) && self.take(&peer).await {
                return true;
            }
        }
        let mut routers = self.dht.routers(ipv6);
        routers.retain(|(id, address)| free(id, *address));
        routers.shuffle(&mut rand::rng());
        for (id, address) in routers.into_iter().take(TRIES) {
            if let Ok(peer) = self.node.connect(Expected::Node(id), address).await
                && offers(&peer)
                && self.take(&peer).await
            {
                return true;
            }
        }
        false
    }

    async fn take(&self, peer: &Arc<Peer>) -> bool {
        // The connection is held from before the answer: nothing else may keep it up.
        let hold = Hold::of(peer);
        match ask(peer, true).await {
            Ok(_) => {
                lock(&self.ours).push(hold);
                true
            }
            Err(_) => {
                let mut busy = lock(&self.busy);
                let now = Instant::now();
                busy.retain(|_, until| now < *until);
                busy.insert(peer.id, instants::later(now, BUSY_PAUSE));
                false
            }
        }
    }

    /// The relays we hold places at, newest last.
    pub fn ours(&self) -> Vec<Arc<Peer>> {
        lock(&self.ours).iter().map(Hold::peer).filter(|peer| peer.is_open()).cloned().collect()
    }

    /// Whether `peer` is the connection of a place we hold.
    pub fn is_ours(&self, peer: &Arc<Peer>) -> bool {
        lock(&self.ours).iter().any(|hold| Arc::ptr_eq(hold.peer(), peer))
    }

    /// The relays others reach us through, as records list them: over IPv4, then over IPv6.
    pub fn lists(&self) -> [Vec<u8>; 2] {
        let ours = self.ours();
        [false, true].map(|ipv6| {
            let family = ours.iter().rev().filter(|peer| peer.address.is_ipv6() == ipv6).take(RELAYS);
            family.flat_map(|peer| encode_compact_node(&peer.id.0, peer.address)).collect()
        })
    }

    // ---- as a relay

    /// Whether we give places.
    pub fn is_offered(&self) -> bool {
        self.is_reached() && self.leaves() < PLACES
    }

    fn is_reached(&self) -> bool {
        [false, true].into_iter().any(|ipv6| self.node.nat_class(ipv6).is_open())
    }

    /// The leaves with a place here.
    pub fn leaves(&self) -> usize {
        lock(&self.leaves).values().filter(|held| held.iter().any(|hold| hold.peer().is_open())).count()
    }

    /// Gives a place, or takes it back.
    pub fn answer(&self, peer: &Arc<Peer>, request: &Relay) -> Result<Relay, Refusal> {
        let mut leaves = lock(&self.leaves);
        leaves.retain(|_, held| {
            held.retain(|hold| hold.peer().is_open() && (request.reserve || !Arc::ptr_eq(hold.peer(), peer)));
            !held.is_empty()
        });
        if !request.reserve {
            return Ok(Relay::default());
        }
        if !self.is_reached() {
            return Err((ErrorCode::Unsupported, 0));
        }
        let ip = peer.address.ip();
        let same = |known: &Peer| HostGroup::of(known.address.ip()) == HostGroup::of(ip);
        let known = leaves.get(&peer.id);
        // The same place, over the connection that stays of two between us.
        let moves = known.is_some_and(|held| held.iter().any(|hold| same(hold.peer())));
        if known.is_none() && leaves.len() >= PLACES {
            return Err((ErrorCode::Busy, 0));
        }
        if !moves {
            let near = |is: &dyn Fn(&Peer) -> bool| leaves.values().flatten().filter(|hold| is(hold.peer())).count();
            let alone = self.node.is_named_network() && is_private_ip(ip);
            let (site, block) = (SiteGroup::of(ip), BlockGroup::of(ip));
            if near(&same) >= PER_HOST
                || (!alone && near(&|other| SiteGroup::of(other.address.ip()) == site) >= PER_SITE)
                || (!alone && near(&|other| BlockGroup::of(other.address.ip()) == block) >= PER_BLOCK)
            {
                return Err((ErrorCode::Busy, 0));
            }
        }
        let held = leaves.entry(peer.id).or_default();
        held.retain(|hold| !Arc::ptr_eq(hold.peer(), peer));
        held.push(Hold::of(peer));
        Ok(Relay { ttl: u32::try_from(IDLE_TIMEOUT.as_secs()).unwrap_or(u32::MAX), ..Relay::default() })
    }

    /// Passes the `Punch` of `asker` on to the leaf it names, and gives its answer back.
    pub async fn forward(&self, asker: &Arc<Peer>, punch: &Punch) -> Result<Punch, Refusal> {
        let leaf = NodeId(punch.peer_id.as_slice().try_into().map_err(|_| (ErrorCode::Malformed, 0))?);
        if ![(&punch.ep4, 6), (&punch.ep6, 18)].iter().all(|(bytes, length)| is_endpoint(bytes, *length)) {
            return Err((ErrorCode::Malformed, 0));
        }
        let mut ways: Vec<Arc<Peer>> = lock(&self.leaves)
            .get(&leaf)
            .map(|held| held.iter().map(Hold::peer).filter(|peer| peer.is_open()).cloned().collect())
            .unwrap_or_default();
        if ways.is_empty() {
            let code = if self.is_reached() { ErrorCode::NotFound } else { ErrorCode::Unsupported };
            return Err((code, 0));
        }
        {
            let now = Instant::now();
            let asker = (HostGroup::of(asker.address.ip()), leaf);
            let mut forwarded = lock(&self.forwarded);
            let waits = [
                forwarded.to_leaf.wait(&leaf, FORWARDS_PER_LEAF, now),
                forwarded.by_asker.wait(&asker, FORWARDS_PER_ASKER, now),
            ];
            if let Some(wait) = waits.into_iter().flatten().max() {
                return Err((ErrorCode::Busy, u32::try_from(wait.as_secs()).unwrap_or(60).saturating_add(1)));
            }
            forwarded.to_leaf.count(leaf, now);
            forwarded.by_asker.count(asker, now);
        }
        let forwarded = as_seen(punch, asker);
        while let Some(way) = ways.pop() {
            match way.request::<Punch>(frame_type::PUNCH, &forwarded, frame_type::PUNCH, FORWARD_WAIT).await {
                Ok(answer) => return Ok(as_seen(&answer, &way)),
                Err(Fault::Refused(code, wait)) => return Err((code, wait)),
                Err(Fault::TimedOut) => break,
                Err(_) => {}
            }
        }
        Err((ErrorCode::Busy, 0))
    }
}

fn is_endpoint(bytes: &[u8], length: usize) -> bool {
    bytes.is_empty() || (bytes.len() == length && decode_endpoint(bytes).is_some())
}

// What `sender` says of itself as we tell it on: it, at the endpoint we see it at, unless it left that family out.
fn as_seen(punch: &Punch, sender: &Peer) -> Punch {
    let ipv6 = sender.address.is_ipv6();
    let mut told = Punch { peer_id: sender.id.0.to_vec(), seen: seen_bit(ipv6), ..punch.clone() };
    let seen = if ipv6 { &mut told.ep6 } else { &mut told.ep4 };
    if !seen.is_empty() {
        *seen = encode_endpoint(sender.address);
    }
    told
}

async fn ask(peer: &Arc<Peer>, reserve: bool) -> Result<Relay, Fault> {
    let request = Relay { reserve, ..Relay::default() };
    peer.request(frame_type::RELAY, &request, frame_type::RELAY, ANSWER_WAIT).await
}
