// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our part in the Kad network (`Protocol.md` §10): the routing table kept fresh, lookups that search or store, and the
//! answers to the requests of others.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::{Rng, RngExt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::ed3k::exchange::Fault;
use crate::ed3k::identity::{NodeId, RoutingId};
use crate::ed3k::index::IndexNodes;
use crate::ed3k::kad::{BUCKET_K, Ed3kRoutingTable, FamilyRoutingTable};
use crate::ed3k::lock;
use crate::ed3k::lookup::{Found, Goal, MAX_CONTACTS, Walk, diverse};
use crate::ed3k::node::{DialError, Node, Peer};
use crate::ed3k::records::{From, MAX_RELAYS, RecordStore};
use crate::ed3k::tls::Expected;
use crate::ed3k::wire::{
    ErrorCode, KadAnswer, KadKind, KadRequest, Query, Store, StoreResult, decode_compact_nodes, encode_compact_node,
    frame_type,
};

const ANSWER_WAIT: Duration = Duration::from_secs(5);
const LOOKUP_WAIT: Duration = Duration::from_secs(60);
// More at once would ask the same few contacts again and again.
const MAX_LOOKUPS: usize = 8;
const MAX_TERMS: usize = 64;
const MAX_LEVEL: u32 = 15;
const MAX_RECORDS: usize = 256;
const MAX_NAME: usize = 255;
/// A contact not proven for this long is dialled again, and a bucket unused for as long looked up (§10.2).
pub const REFRESH: Duration = Duration::from_secs(60 * 60);
const DIALS_AT_ONCE: usize = 16;
// A first contact waits for this many nodes before it looks itself up.
const ENOUGH_TO_LOOK_UP: usize = 4;

/// What a lookup does at the nodes responsible for its target.
#[derive(Debug, Clone)]
pub enum Operation {
    Find,
    Search(KadKind, Query),
    Store(KadKind, Box<Store>),
}

/// A node of the closest set with what it answered.
#[derive(Debug, Clone)]
pub struct Member {
    pub peer: Arc<Peer>,
    pub answer: KadAnswer,
}

/// What a lookup came to in one address family.
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    /// The closest nodes responsible for the target, closest first.
    pub members: Vec<Member>,
    /// How far the furthest of them is, when the set is complete.
    pub reach: Option<[u8; 16]>,
}

/// Unix time in seconds.
pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

pub struct Dht {
    node: Arc<Node>,
    table: Mutex<Ed3kRoutingTable>,
    // The records of a router; a leaf keeps none.
    records: Option<Mutex<RecordStore>>,
    lookups: Semaphore,
    index: Arc<IndexNodes>,
    // Contacts dropped for not answering, for a rejoin of an emptied table.
    dropped: Mutex<Vec<(NodeId, SocketAddr)>>,
}

impl Dht {
    /// `router` keeps records for the network, as its most reachable nodes do.
    pub fn new(node: Arc<Node>, index: Arc<IndexNodes>, router: bool) -> Self {
        let mut secret = [0; 32];
        rand::rng().fill_bytes(&mut secret);
        let table = Ed3kRoutingTable::new(node.id(), node.is_named_network(), Instant::now());
        Self {
            node,
            table: Mutex::new(table),
            records: router.then(|| Mutex::new(RecordStore::new(secret))),
            lookups: Semaphore::new(MAX_LOOKUPS),
            index,
            dropped: Mutex::default(),
        }
    }

    pub fn is_router(&self) -> bool {
        self.records.is_some()
    }

    fn family<T>(&self, ipv6: bool, work: impl FnOnce(&mut FamilyRoutingTable) -> T) -> T {
        let mut table = lock(&self.table);
        work(if ipv6 { &mut table.v6 } else { &mut table.v4 })
    }

    pub fn contacts(&self) -> usize {
        lock(&self.table).total_contacts()
    }

    /// Whether there is anybody to ask for records.
    pub fn can_look_up(&self) -> bool {
        self.contacts() > 0 || self.index.current().is_some()
    }

    /// The routers known in a family.
    pub fn routers(&self, ipv6: bool) -> Vec<(NodeId, SocketAddr)> {
        let contacts = self.family(ipv6, |table| table.all_contacts());
        contacts.into_iter().map(|contact| (contact.node_id, contact.endpoint)).collect()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        lock(&self.table).save_kad_dat(path)
    }

    /// The contacts dropped for not answering, newest last.
    pub fn take_dropped(&self) -> Vec<(NodeId, SocketAddr)> {
        std::mem::take(&mut *lock(&self.dropped))
    }

    /// Learns from a connection: a router reached by a dial of ours enters the table, and our own place in it follows
    /// the endpoint others see.
    pub fn greeted(&self, peer: &Peer) {
        if !peer.outbound {
            return;
        }
        let ipv6 = peer.address.is_ipv6();
        let now = Instant::now();
        let ours = self.node.adopted_endpoint(ipv6);
        let observed = peer.greeting().and_then(|hello| hello.observed);
        self.family(ipv6, |table| {
            let unplaced = table.own_routing_id() == RoutingId(self.node.id().0);
            let place = ours.or(observed.filter(|_| unplaced && peer.is_router()));
            if let Some(place) = place {
                let routing = self.node.routing_id(&self.node.id(), place.ip());
                if routing != table.own_routing_id() {
                    table.rebucket(routing, now);
                }
            }
            if peer.is_router() {
                table.insert_verified(peer.id, peer.address, false, now);
            } else {
                table.note_activity(now);
                table.remove(&peer.id, now);
            }
        });
    }

    fn failed(&self, id: &NodeId, address: SocketAddr) {
        if self.family(address.is_ipv6(), |table| table.record_failure(id, address, Instant::now())) {
            let mut dropped = lock(&self.dropped);
            dropped.push((*id, address));
            let excess = dropped.len().saturating_sub(200);
            dropped.drain(..excess);
        }
    }

    fn families(&self) -> impl Iterator<Item = bool> {
        [false, true].into_iter().filter(|ipv6| self.node.speaks(*ipv6))
    }

    /// Looks `target` up in every family we speak, each on its own (§10.4); `also` are more nodes to start from. A
    /// search goes to the index node in use too.
    pub async fn lookup(
        self: &Arc<Self>,
        target: [u8; 16],
        operation: Operation,
        also: &[(NodeId, SocketAddr)],
    ) -> Vec<Outcome> {
        let walks = self.families().map(|ipv6| self.lookup_in(ipv6, target, &operation, also));
        let indexed = async {
            match operation {
                Operation::Search(..) => self.index.search(&self.request(target, &operation)).await,
                Operation::Find | Operation::Store(..) => None,
            }
        };
        let (mut outcomes, indexed) = tokio::join!(futures_util::future::join_all(walks), indexed);
        outcomes.extend(indexed);
        outcomes
    }

    async fn lookup_in(
        self: &Arc<Self>,
        ipv6: bool,
        target: [u8; 16],
        operation: &Operation,
        also: &[(NodeId, SocketAddr)],
    ) -> Outcome {
        let goal = if matches!(operation, Operation::Store(..)) { Goal::STORE } else { Goal::SEARCH };
        let mut walk = Walk::new(target, goal, self.node.is_named_network());
        let known = self.family(ipv6, |table| table.closest(&target, MAX_CONTACTS));
        let seeds = known.iter().map(|contact| (contact.node_id, contact.endpoint)).chain(also.iter().copied());
        for (id, address) in seeds.filter(|(_, address)| address.is_ipv6() == ipv6) {
            walk.add(self.found(id, address));
        }
        let Ok(_turn) = self.lookups.acquire().await else {
            return Outcome::default();
        };
        let request = self.request(target, operation);
        let mut answers: HashMap<NodeId, Member> = HashMap::new();
        let walking = async {
            let mut asking = JoinSet::new();
            loop {
                while let Some(next) = walk.next_to_ask() {
                    let (dht, request) = (self.clone(), request.clone());
                    asking.spawn(async move { (next, dht.ask(next, &request).await) });
                }
                let Some(Ok((asked, answer))) = asking.join_next().await else {
                    return;
                };
                let Some((peer, answer)) = answer else {
                    walk.failed(&asked.id);
                    continue;
                };
                let Ok(contacts) = self.contacts_of(&peer, &answer, &target) else {
                    self.failed(&asked.id, asked.address);
                    walk.failed(&asked.id);
                    continue;
                };
                for contact in contacts.into_iter().filter(|contact| contact.address.is_ipv6() == ipv6) {
                    walk.add(contact);
                }
                let member = peer.is_router() && (answer.responsible || matches!(operation, Operation::Find));
                walk.answered(&asked.id, member);
                answers.insert(asked.id, Member { peer, answer });
            }
        };
        let _ = tokio::time::timeout(LOOKUP_WAIT, walking).await;
        let members = walk.closest().iter().filter_map(|id| answers.remove(id)).collect();
        Outcome { members, reach: walk.reach() }
    }

    fn found(&self, id: NodeId, address: SocketAddr) -> Found {
        Found { id, address, routing: self.node.routing_id(&id, address.ip()) }
    }

    // The families whose contacts we can dial (§8.2 (3)).
    fn wanted(&self) -> u32 {
        u32::from(self.node.speaks(false)) | (u32::from(self.node.speaks(true)) << 1)
    }

    /// The request for an operation under `target`.
    pub fn request(&self, target: [u8; 16], operation: &Operation) -> KadRequest {
        let (kind, search, store) = match operation {
            Operation::Find => (KadKind::None, None, None),
            Operation::Search(kind, query) => (*kind, Some(query.clone()), None),
            Operation::Store(kind, store) => (*kind, None, Some((**store).clone())),
        };
        KadRequest {
            target: target.to_vec(),
            want: self.wanted(),
            kind: kind as i32,
            search,
            store,
            level: 0,
            hops: false,
        }
    }

    // Asks one node; none when it gives no answer that counts.
    async fn ask(&self, node: Found, request: &KadRequest) -> Option<(Arc<Peer>, KadAnswer)> {
        let asking = async {
            let peer = match self.node.connect(Expected::Node(node.id), node.address).await {
                Ok(peer) => peer,
                Err(DialError::Busy(_) | DialError::Refused(_)) => return Err(false),
                Err(DialError::Failed(_)) => return Err(true),
            };
            match peer.request::<KadAnswer>(frame_type::KAD_REQUEST, request, frame_type::KAD_ANSWER, ANSWER_WAIT).await
            {
                Ok(answer) => Ok((peer, answer)),
                // It did answer: no failed attempt (§10.4).
                Err(Fault::Refused(..)) => Err(false),
                Err(_) => Err(true),
            }
        };
        match tokio::time::timeout(ANSWER_WAIT, asking).await.unwrap_or(Err(true)) {
            Ok(answered) => Some(answered),
            Err(counts) => {
                if counts {
                    self.failed(&node.id, node.address);
                }
                None
            }
        }
    }

    /// Asks a node already connected one thing more, outside of a walk.
    pub async fn ask_again(
        &self,
        peer: &Arc<Peer>,
        target: [u8; 16],
        kind: KadKind,
        store: Store,
    ) -> Option<KadAnswer> {
        let request = KadRequest { want: 0, ..self.request(target, &Operation::Store(kind, Box::new(store))) };
        peer.request(frame_type::KAD_REQUEST, &request, frame_type::KAD_ANSWER, ANSWER_WAIT).await.ok()
    }

    // The contacts of an answer that may be dialled: closer to the target than the answerer, at acceptable addresses,
    // not too many of one network (§10.3). An answer that breaks the form, or names too many, is an error.
    fn contacts_of(&self, peer: &Peer, answer: &KadAnswer, target: &[u8; 16]) -> Result<Vec<Found>, ()> {
        let own = self.node.routing_id(&peer.id, peer.address.ip()).xor_distance(target);
        let mut out = Vec::new();
        for (bytes, ipv6) in [(&answer.nodes4, false), (&answer.nodes6, true)] {
            let nodes = decode_compact_nodes(bytes, ipv6).map_err(|_| ())?;
            if nodes.len() > MAX_CONTACTS {
                return Err(());
            }
            let closer: Vec<Found> = nodes
                .into_iter()
                .filter(|(id, address)| NodeId(*id) != self.node.id() && self.node.is_acceptable(*address))
                .map(|(id, address)| self.found(NodeId(id), address))
                .filter(|contact| contact.routing.xor_distance(target) < own)
                .collect();
            out.extend(if self.node.is_named_network() { closer } else { diverse(closer, peer.address) });
        }
        Ok(out)
    }

    /// Answers a `KadRequest` of `peer` (§10.3).
    pub fn answer(&self, peer: &Peer, request: &KadRequest) -> Result<KadAnswer, ErrorCode> {
        let target: [u8; 16] = request.target.as_slice().try_into().map_err(|_| ErrorCode::Malformed)?;
        let kind = KadKind::try_from(request.kind).ok();
        let terms = request
            .search
            .as_ref()
            .map_or(0, |query| query.all.len().saturating_add(query.none.len()).saturating_add(query.exts.len()));
        if (request.search.is_some() && request.store.is_some()) || terms > MAX_TERMS {
            return Err(ErrorCode::Malformed);
        }
        if let Some(store) = request.store.as_ref().filter(|_| kind == Some(KadKind::Source))
            && !is_source_store(store)
        {
            return Err(ErrorCode::Malformed);
        }
        let ipv6 = peer.address.is_ipv6();
        // What we call ourselves: our own endpoint, else the one the asker sees us at.
        let adopted = self.node.adopted_endpoint(ipv6);
        let place = adopted.or_else(|| peer.greeting().and_then(|hello| hello.observed));
        let mut answer = KadAnswer::default();
        if let Some(place) = place {
            let own = self.node.routing_id(&self.node.id(), place.ip());
            for (wanted, family) in [(request.want & 1 != 0, false), (request.want & 2 != 0, true)] {
                if wanted {
                    let nodes = self.closer_than(&own, place, family, &target, &peer.id);
                    if family { answer.nodes6 = nodes } else { answer.nodes4 = nodes }
                }
            }
        }
        let routes = adopted.is_some() && self.node.nat_class(ipv6).is_open();
        let level_held = kind != Some(KadKind::Keyword) || request.level <= MAX_LEVEL;
        let (Some(records), Some(kind)) = (self.records.as_ref().filter(|_| routes && level_held), kind) else {
            return Ok(answer);
        };
        answer.responsible = place.is_some_and(|place| self.is_responsible(place.ip(), &target));
        if !answer.responsible || !RecordStore::holds(kind) {
            return Ok(answer);
        }
        let now = unix_now();
        let mut records = lock(records);
        if let Some(query) = &request.search {
            search(&records, kind, &target, query, now, &mut answer);
        } else if let Some(store) = &request.store {
            let from = From { id: peer.id, key: peer.key, address: peer.address };
            answer.results = self.store(&mut records, kind, &target, store, &from, now)?;
        }
        (answer.load, answer.spill) = records.load(kind, &target, now);
        Ok(answer)
    }

    // The contacts closer to the target than `own`, closest first, packed; within the limits of an answer.
    fn closer_than(
        &self,
        own: &RoutingId,
        place: SocketAddr,
        ipv6: bool,
        target: &[u8; 16],
        asker: &NodeId,
    ) -> Vec<u8> {
        let distance = own.xor_distance(target);
        let closer = self.family(ipv6, |table| table.closest(target, usize::MAX));
        let closer: Vec<Found> = closer
            .into_iter()
            .take_while(|contact| contact.routing_id.xor_distance(target) < distance)
            .filter(|contact| contact.node_id != *asker)
            .map(|contact| Found { id: contact.node_id, address: contact.endpoint, routing: contact.routing_id })
            .collect();
        let closer = if self.node.is_named_network() { closer } else { diverse(closer, place) };
        closer
            .iter()
            .take(MAX_CONTACTS)
            .flat_map(|contact| encode_compact_node(&contact.id.0, contact.address))
            .collect()
    }

    // Whether fewer than K contacts are closer to the target than we are (§10.3).
    fn is_responsible(&self, own: IpAddr, target: &[u8; 16]) -> bool {
        let distance = self.node.routing_id(&self.node.id(), own).xor_distance(target);
        let closest = self.family(own.is_ipv6(), |table| table.closest(target, BUCKET_K));
        closest.iter().filter(|contact| contact.routing_id.xor_distance(target) < distance).count() < BUCKET_K
    }

    fn store(
        &self,
        records: &mut RecordStore,
        kind: KadKind,
        target: &[u8; 16],
        store: &Store,
        from: &From,
        now: u64,
    ) -> Result<Vec<i32>, ErrorCode> {
        let acceptable = |address| self.node.is_acceptable(address);
        if kind == KadKind::Source {
            let source = store.source.as_ref().ok_or(ErrorCode::Malformed)?;
            let name = |at: usize| store.file_names.get(at).map(String::as_str).filter(|name| !name.is_empty());
            let mut results = vec![records.store_source(target, source, name(0), from, &acceptable, now) as i32];
            for (at, also) in store.also.as_chunks::<16>().0.iter().enumerate() {
                let result = if at >= MAX_RECORDS {
                    StoreResult::Rejected
                } else if self.is_responsible(from.own(&self.node), also) {
                    records.store_source(also, source, name(at.saturating_add(1)), from, &acceptable, now)
                } else {
                    StoreResult::Far
                };
                results.push(result as i32);
            }
            return Ok(results);
        }
        let signer = match store.signer.len() {
            0 => None,
            _ => Some(store.signer.as_slice().try_into().map_err(|_| ErrorCode::Malformed)?),
        };
        let held: Vec<_> = match kind {
            KadKind::Keyword => store.files.iter().collect(),
            KadKind::Alias => store.aliases.iter().collect(),
            _ => store.note.iter().collect(),
        };
        if held.is_empty() {
            return Err(ErrorCode::Malformed);
        }
        let take = |(at, signed)| {
            if at >= MAX_RECORDS {
                return StoreResult::Rejected as i32;
            }
            records.store_signed(kind, target, signed, signer, from, now) as i32
        };
        Ok(held.into_iter().enumerate().map(take).collect())
    }

    /// Dials candidates for a first contact, then looks our own place up once a few answered.
    pub async fn join(self: &Arc<Self>, candidates: Vec<(Expected, SocketAddr)>) -> usize {
        let mut dialling = JoinSet::new();
        let mut waiting = candidates.into_iter();
        let (mut reached, mut looked_up) = (0usize, false);
        loop {
            while dialling.len() < DIALS_AT_ONCE
                && let Some((expected, address)) = waiting.next()
            {
                let node = self.node.clone();
                dialling.spawn(async move { node.connect(expected, address).await });
            }
            let Some(dialled) = dialling.join_next().await else {
                break;
            };
            if matches!(dialled, Ok(Ok(_))) {
                reached = reached.saturating_add(1);
            }
            if reached >= ENOUGH_TO_LOOK_UP && !looked_up {
                looked_up = true;
                self.look_ourselves_up().await;
            }
        }
        if reached > 0 && !looked_up {
            self.look_ourselves_up().await;
        }
        reached
    }

    /// Looks up our own place in each family, and the places that differ in the first and in the second bit.
    pub async fn look_ourselves_up(self: &Arc<Self>) {
        for ipv6 in self.families().collect::<Vec<bool>>() {
            let own = self.family(ipv6, |table| table.own_routing_id());
            for flipped in [0u8, 0x80, 0x40] {
                let mut target = own.0;
                target[0] ^= flipped;
                self.lookup_in(ipv6, target, &Operation::Find, &[]).await;
            }
        }
    }

    /// Dials the contacts not proven for an hour, and looks up a place in each part of the table.
    pub async fn refresh(self: &Arc<Self>, age: Duration) {
        for ipv6 in self.families().collect::<Vec<bool>>() {
            let now = Instant::now();
            for contact in self.family(ipv6, |table| table.unverified_for(age, now)) {
                let found = self.found(contact.node_id, contact.endpoint);
                let request = self.request(contact.routing_id.0, &Operation::Find);
                if let Some((peer, _)) = self.ask(found, &request).await {
                    self.greeted(&peer);
                }
            }
            let (own, buckets) = self.family(ipv6, |table| (table.own_routing_id(), table.buckets_in_use()));
            for bucket in 0..buckets {
                self.lookup_in(ipv6, in_bucket(&own, bucket), &Operation::Find, &[]).await;
            }
        }
    }
}

impl From {
    // Where we are in the family a store came over.
    fn own(&self, node: &Node) -> IpAddr {
        node.adopted_endpoint(self.address.is_ipv6()).map_or(self.address.ip(), |endpoint| endpoint.ip())
    }
}

// A random ID that shares exactly `bucket` leading bits with ours.
fn in_bucket(own: &RoutingId, bucket: usize) -> [u8; 16] {
    let own = u128::from_be_bytes(own.0);
    let bit = (1u128 << 127).checked_shr(u32::try_from(bucket).unwrap_or(127)).unwrap_or(1);
    let below = bit.saturating_sub(1);
    let random: u128 = rand::rng().random();
    (((own ^ bit) & !below) | (random & below)).to_be_bytes()
}

fn is_source_store(store: &Store) -> bool {
    let targets = store.also.len() / 16;
    store.source.is_some()
        && store.also.len().is_multiple_of(16)
        && store.file_names.len() <= targets.saturating_add(1)
        && store.file_names.iter().all(|name| name.len() <= MAX_NAME)
        && store.source.as_ref().is_some_and(|source| {
            source.relays4.len() <= MAX_RELAYS.saturating_mul(22)
                && source.relays6.len() <= MAX_RELAYS.saturating_mul(34)
        })
}

fn search(records: &RecordStore, kind: KadKind, target: &[u8; 16], query: &Query, now: u64, answer: &mut KadAnswer) {
    let page = records.search(kind, target, query, now);
    answer.more = page.more;
    answer.sites = page.sites;
    (answer.sources, answer.file_names) = page.sources.into_iter().unzip();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let signed = page.signed.into_iter().map(|(mut signed, key)| {
        let at = keys.iter().position(|known| known.as_slice() == key).unwrap_or_else(|| {
            keys.push(key.to_vec());
            keys.len().saturating_sub(1)
        });
        signed.key = u32::try_from(at).unwrap_or(u32::MAX);
        signed
    });
    match kind {
        KadKind::Keyword => answer.files = signed.collect(),
        KadKind::Alias => answer.aliases = signed.collect(),
        _ => answer.notes = signed.collect(),
    }
    answer.keys = keys;
}
