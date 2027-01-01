// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Publishing the shared files on Kad: source records every four hours, keyword and alias records for a week
//! (`Protocol.md` §10.3, §10.4, §10.8).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prost::Message;
use rand::RngExt;

use crate::ed3k::dht::{Dht, Operation, Outcome, unix_now};
use crate::ed3k::identity::{NodeId, RoutingId};
use crate::ed3k::index::{IndexNodes, Stored};
use crate::ed3k::kad::{ed2k_alias_target, file_target, keyword_target, publish_keywords};
use crate::ed3k::lock;
use crate::ed3k::node::{self, Node};
use crate::ed3k::records::{ED2K_SCHEME, SAME, SIGNED_LIFETIME, ed2k_id, sign};
use crate::ed3k::relay::Relays;
use crate::ed3k::shares::{Share, Shares};
use crate::ed3k::wire::{Alias, FileInfo, KadKind, Peer, Record, Store, StoreResult, encode_endpoint};
use crate::persist::atomic_files;

/// Contacts below which nothing is stored: the few there are would be asked by every store at once.
pub const ENOUGH_CONTACTS: usize = 10;
const SOURCE_EVERY: u64 = 4 * 60 * 60;
const SIGNED_EVERY: u64 = SIGNED_LIFETIME - 2 * 60 * 60;
const RETRY_AFTER: u64 = 10 * 60;
// A batch takes along targets not stored for this long.
const BATCHED_AFTER: u64 = 2 * 60 * 60;
const MAX_ALSO: usize = 256;
const MAX_FILES_PER_STORE: usize = 256;
const ENOUGH_STORED: usize = 4;
const ROUND: Duration = Duration::from_secs(5);
const MAX_NAME: usize = 255;
const COMPACT_V4: usize = 22;
const COMPACT_V6: usize = 34;
// Our sources are stored anew, out of turn, once others find us elsewhere: at once, then after waits that double (§10.4).
const ANEW_AGAIN: Duration = Duration::from_secs(10 * 60);
const ANEW_MOST: Duration = Duration::from_secs(4 * 60 * 60);

/// Keeps when each item is due, so that a restart does not store everything again at once.
pub const PUBLISHED_FILE: &str = "published.dat";

#[derive(Clone, PartialEq, Message)]
struct SavedItem {
    #[prost(uint32, tag = "1")]
    kind: u32,
    #[prost(bytes = "vec", tag = "2")]
    target: Vec<u8>,
    #[prost(string, tag = "3")]
    word: String,
    #[prost(uint64, tag = "4")]
    due: u64,
}

#[derive(Clone, PartialEq, Message)]
struct SavedItems {
    #[prost(message, repeated, tag = "1")]
    items: Vec<SavedItem>,
    /// The index node that holds records of ours, and when they are due there.
    #[prost(bytes = "vec", tag = "2")]
    index_node: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    at_index: Vec<SavedItem>,
}

/// What is published, each under one target.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Item {
    Source([u8; 16]),
    Alias([u8; 16]),
    Keyword([u8; 16], String),
}

impl Item {
    fn target(&self) -> [u8; 16] {
        match self {
            Self::Source(target) | Self::Alias(target) | Self::Keyword(target, _) => *target,
        }
    }

    fn saved(&self, due: u64) -> SavedItem {
        let word = if let Self::Keyword(_, word) = self { word.clone() } else { String::new() };
        SavedItem { kind: self.kind() as u32, target: self.target().to_vec(), word, due }
    }

    fn of(saved: SavedItem) -> Option<(Self, u64)> {
        let target = saved.target.try_into().ok()?;
        let item = match KadKind::try_from(i32::try_from(saved.kind).ok()?).ok()? {
            KadKind::Source => Self::Source(target),
            KadKind::Alias => Self::Alias(target),
            KadKind::Keyword => Self::Keyword(target, saved.word),
            _ => return None,
        };
        Some((item, saved.due))
    }

    fn kind(&self) -> KadKind {
        match self {
            Self::Source(_) => KadKind::Source,
            Self::Alias(_) => KadKind::Alias,
            Self::Keyword(..) => KadKind::Keyword,
        }
    }

    fn is_source(&self) -> bool {
        matches!(self, Self::Source(_))
    }

    fn every(&self) -> u64 {
        if self.is_source() { SOURCE_EVERY } else { SIGNED_EVERY }
    }
}

// Where our stored sources say that we are.
struct Told {
    peer: Option<Peer>,
    // Sources waited for somebody to be able to reach us.
    held_back: bool,
    anew: Option<Instant>,
    wait: Duration,
}

// When each item is due, in Unix time; those of the files shared now.
type Due = BTreeMap<Item, u64>;

// What the index node in use holds of us.
#[derive(Default)]
struct AtIndex {
    node: Option<NodeId>,
    due: Due,
    // Kinds of records it does not hold.
    not_held: HashSet<i32>,
}

/// Publishes the shared files.
pub struct Publisher {
    node: Arc<Node>,
    dht: Arc<Dht>,
    relays: Arc<Relays>,
    index: Arc<IndexNodes>,
    shares: Arc<Shares>,
    enough_contacts: usize,
    file: PathBuf,
    due: Mutex<Due>,
    at_index: Mutex<AtIndex>,
    told: Mutex<Told>,
}

impl Publisher {
    /// Publishes while the routing table holds `enough_contacts`, and at the index node in use; what is due is kept in
    /// `directory`.
    pub fn new(
        node: Arc<Node>,
        dht: Arc<Dht>,
        (relays, index): (Arc<Relays>, Arc<IndexNodes>),
        shares: Arc<Shares>,
        enough_contacts: usize,
        directory: &Path,
    ) -> Self {
        let file = directory.join(PUBLISHED_FILE);
        let saved = atomic_files::read(&file, |data| {
            SavedItems::decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        })
        .unwrap_or_default();
        let read = |items: Vec<SavedItem>| items.into_iter().filter_map(Item::of).collect();
        let at_index = AtIndex {
            node: saved.index_node.try_into().ok().map(NodeId),
            due: read(saved.at_index),
            ..AtIndex::default()
        };
        let told = Mutex::new(Told { peer: None, held_back: false, anew: None, wait: ANEW_AGAIN });
        Self {
            node,
            dht,
            relays,
            index,
            shares,
            enough_contacts,
            file,
            due: Mutex::new(read(saved.items)),
            at_index: Mutex::new(at_index),
            told,
        }
    }

    pub fn save(&self) {
        let write = |due: &Due| due.iter().filter(|(_, due)| **due > 0).map(|(item, due)| item.saved(*due)).collect();
        let saved = {
            let at_index = lock(&self.at_index);
            SavedItems {
                items: write(&lock(&self.due)),
                index_node: at_index.node.map(|node| node.0.to_vec()).unwrap_or_default(),
                at_index: write(&at_index.due),
            }
        };
        if let Err(e) = atomic_files::write(&self.file, &saved.encode_to_vec()) {
            tracing::warn!("Cannot save {}: {e}", self.file.display());
        }
    }

    /// Stores what is due, one target after the other, for as long as it is polled.
    pub async fn run(self: Arc<Self>) {
        loop {
            self.take_shares();
            while self.dht.contacts() >= self.enough_contacts {
                self.follow_our_place();
                let Some(item) = self.next_due(unix_now()) else {
                    break;
                };
                self.publish(&item).await;
            }
            let _ = tokio::time::timeout(ROUND, self.shares.changed()).await;
        }
    }

    /// Stores what is due at the index node in use, for as long as it is polled. All of it is, at another node than
    /// the last (§11).
    pub async fn run_at_index(self: Arc<Self>) {
        loop {
            if let Some(peer) = self.index.current() {
                {
                    let mut at_index = lock(&self.at_index);
                    if at_index.node != Some(peer.id) {
                        at_index.due.values_mut().for_each(|at| *at = 0);
                        *at_index = AtIndex {
                            node: Some(peer.id),
                            due: std::mem::take(&mut at_index.due),
                            not_held: HashSet::new(),
                        };
                    }
                }
                while self.index.current().is_some_and(|now| Arc::ptr_eq(&now, &peer))
                    && let Some(items) = self.next_due_at_index(unix_now())
                {
                    if let Some(wait) = self.publish_at_index(&peer, &items).await {
                        tokio::time::sleep(wait).await;
                    }
                }
            }
            tokio::time::sleep(ROUND).await;
        }
    }

    // One item, or sources, which one store takes many of.
    fn next_due_at_index(&self, now: u64) -> Option<Vec<Item>> {
        let at_index = lock(&self.at_index);
        let mut due = at_index
            .due
            .iter()
            .filter(|(item, at)| **at <= now && !at_index.not_held.contains(&(item.kind() as i32)))
            .map(|(item, _)| item);
        let first = due.next()?.clone();
        let more = due.take(MAX_ALSO).take_while(|item| first.is_source() && item.is_source()).cloned();
        Some(std::iter::once(first.clone()).chain(more.collect::<Vec<Item>>()).collect())
    }

    // How long the index node has us wait before the next store.
    async fn publish_at_index(&self, peer: &Arc<node::Peer>, items: &[Item]) -> Option<Duration> {
        let first = items.first()?;
        let mut wait = None;
        let stores = self.stores(first);
        // A source nobody could reach is tried again.
        let unsent = if stores.is_empty() && first.is_source() { StoreResult::Busy } else { StoreResult::Stored };
        let mut results = vec![unsent; items.len()];
        for mut store in stores {
            store.also = items.iter().skip(1).flat_map(Item::target).collect();
            let request = self.dht.request(first.target(), &Operation::Store(first.kind(), Box::new(store)));
            match self.index.store(peer, &request).await {
                Stored::Answered(told) if first.is_source() => {
                    for (at, result) in results.iter_mut().enumerate() {
                        *result = result_at(&told, at);
                    }
                }
                // A file refused for itself does not hold the others back.
                Stored::Answered(_) => {}
                Stored::NotHeld => {
                    lock(&self.at_index).not_held.insert(first.kind() as i32);
                    return None;
                }
                Stored::Busy(longer) => {
                    results.fill(StoreResult::Busy);
                    wait = Some(longer);
                    break;
                }
                Stored::Gone => return None,
            }
        }
        let mut at_index = lock(&self.at_index);
        for (item, result) in items.iter().zip(results) {
            if let Some(at) = at_index.due.get_mut(item) {
                *at = next_time(item, settled(result));
            }
        }
        wait
    }

    /// Items published, and items there are.
    pub fn counts(&self) -> (usize, usize) {
        let now = unix_now();
        let due = lock(&self.due);
        (due.values().filter(|at| **at > now).count(), due.len())
    }

    // New files are due at once, the items of files no longer shared are dropped.
    fn take_shares(&self) {
        let mut wanted = HashSet::new();
        for share in self.shares.all() {
            wanted.insert(Item::Source(file_target(&share.root)));
            wanted.insert(Item::Alias(ed2k_alias_target(&share.entry.ed2k, share.entry.size)));
            for word in publish_keywords(&share.entry.name) {
                wanted.insert(Item::Keyword(keyword_target(0, &word), word));
            }
        }
        let all_hashed = self.shares.counts().1 == 0;
        for due in [&mut *lock(&self.due), &mut lock(&self.at_index).due] {
            // The items of a file about to be hashed keep their time.
            due.retain(|item, _| !all_hashed || wanted.contains(item));
            for item in &wanted {
                due.entry(item.clone()).or_insert(0);
            }
        }
    }

    fn next_due(&self, now: u64) -> Option<Item> {
        let due = lock(&self.due);
        let (item, _) = due.iter().filter(|(_, at)| **at <= now).min_by_key(|(_, at)| **at)?;
        Some(item.clone())
    }

    fn settle(&self, item: &Item, stored: bool) {
        if let Some(at) = lock(&self.due).get_mut(item) {
            *at = next_time(item, stored);
        }
    }

    async fn publish(&self, item: &Item) {
        let stored = if item.is_source() {
            self.publish_source(item, item.target()).await
        } else {
            let mut stored = true;
            for store in self.stores(item) {
                stored &= self.store(item.target(), item.kind(), store).await;
            }
            stored
        };
        self.settle(item, stored);
    }

    // The records of an item as we give them out now; none for a source nobody could reach.
    fn stores(&self, item: &Item) -> Vec<Store> {
        match item {
            Item::Source(_) => {
                let Some(source) = self.source() else {
                    lock(&self.told).held_back = true;
                    return Vec::new();
                };
                lock(&self.told).peer.get_or_insert_with(|| source.clone());
                vec![Store { source: Some(source), ..Store::default() }]
            }
            Item::Alias(target) => {
                let records =
                    self.shared_under(|share| ed2k_alias_target(&share.entry.ed2k, share.entry.size) == *target);
                let aliases = records.iter().map(|share| sign(self.node.key(), KadKind::Alias, target, &alias(share)));
                vec![Store { aliases: aliases.collect(), ..Store::default() }]
            }
            Item::Keyword(target, word) => {
                let records = self.shared_under(|share| publish_keywords(&share.entry.name).contains(word));
                let signed = |share| sign(self.node.key(), KadKind::Keyword, target, &file(share));
                let stores = records
                    .chunks(MAX_FILES_PER_STORE)
                    .map(|files| Store { files: files.iter().map(signed).collect(), ..Store::default() });
                stores.collect()
            }
        }
    }

    fn shared_under(&self, is: impl Fn(&Share) -> bool) -> Vec<Share> {
        let mut shares = self.shares.all();
        shares.retain(is);
        shares
    }

    async fn store(&self, target: [u8; 16], kind: KadKind, store: Store) -> bool {
        let outcomes = self.dht.lookup(target, Operation::Store(kind, Box::new(store)), &[]).await;
        outcomes.iter().any(|outcome| results(outcome).any(settled))
    }

    // Where a searcher reaches us; none when it cannot: a record naming an address nobody reaches only costs failed
    // dials (§10.4).
    fn source(&self) -> Option<Peer> {
        let [relays4, relays6] = self.relays.lists();
        let mut source = Peer { relays4, relays6, ..Peer::default() };
        let mut reached = !source.relays4.is_empty() || !source.relays6.is_empty();
        for ipv6 in [false, true] {
            if self.node.speaks(ipv6) && !self.node.nat(ipv6, |nat| nat.is_proven_closed()) {
                let endpoint = self.node.advertised(ipv6).map(encode_endpoint).unwrap_or_default();
                if ipv6 {
                    source.ep6 = endpoint
                } else {
                    source.ep4 = endpoint
                }
                reached = true;
            }
        }
        reached.then_some(source)
    }

    // Has the sources stored anew when those out name a place we are no longer at, or when they can go out at last.
    fn follow_our_place(&self) {
        let Some(source) = self.source() else {
            return;
        };
        let now = Instant::now();
        let mut told = lock(&self.told);
        if told.anew.is_some_and(|at| now.saturating_duration_since(at) >= ANEW_MOST) {
            (told.anew, told.wait) = (None, ANEW_AGAIN);
        }
        let moved = told.peer.as_ref().is_some_and(|before| is_elsewhere(before, &source));
        if moved && let Some(at) = told.anew {
            if now.saturating_duration_since(at) < told.wait {
                return;
            }
            told.wait = told.wait.saturating_mul(2).min(ANEW_MOST);
        }
        if moved {
            told.anew = Some(now);
            told.peer = Some(source);
        }
        if moved || std::mem::take(&mut told.held_back) {
            let soon = unix_now().saturating_add(RETRY_AFTER);
            for due in [&mut *lock(&self.due), &mut lock(&self.at_index).due] {
                for (_, at) in due.iter_mut().filter(|(item, at)| item.is_source() && (moved || **at <= soon)) {
                    *at = 0;
                }
            }
        }
    }

    // One lookup stores the source under its target; the nodes it found then take the targets that follow near it.
    async fn publish_source(&self, item: &Item, target: [u8; 16]) -> bool {
        let Some(store) = self.stores(item).pop() else {
            return false;
        };
        let source = store.source.clone().unwrap_or_default();
        let outcomes = self.dht.lookup(target, Operation::Store(KadKind::Source, Box::new(store)), &[]).await;
        for outcome in &outcomes {
            self.publish_near(item, target, &source, outcome).await;
        }
        outcomes.iter().any(|outcome| results(outcome).any(|result| result == StoreResult::Stored))
    }

    async fn publish_near(&self, item: &Item, target: [u8; 16], source: &Peer, outcome: &Outcome) {
        let Some(reach) = outcome.reach else {
            return;
        };
        let now = unix_now();
        let fresh = SOURCE_EVERY.saturating_sub(BATCHED_AFTER);
        let near: Vec<(Item, [u8; 16])> = lock(&self.due)
            .range(item.clone()..)
            .skip(1)
            .take_while(|(next, _)| matches!(next, Item::Source(_)))
            .filter(|(_, at)| **at < now.saturating_add(fresh))
            .map(|(next, _)| (next.clone(), next.target()))
            .take_while(|(_, next)| RoutingId(target).xor_distance(next) < reach)
            .take(MAX_ALSO)
            .collect();
        if near.is_empty() {
            return;
        }
        let also: Vec<u8> = near.iter().flat_map(|(_, target)| *target).collect();
        let store = Store { source: Some(source.clone()), also, ..Store::default() };
        let asked = outcome
            .members
            .iter()
            .map(|member| self.dht.ask_again(&member.peer, target, KadKind::Source, store.clone()));
        let answers: Vec<_> = futures_util::future::join_all(asked).await.into_iter().flatten().collect();
        let mut stored: HashMap<usize, usize> = HashMap::new();
        for answer in answers.iter().filter(|answer| answer.responsible) {
            for at in 0..near.len() {
                // The first result is that of the lookup's own target.
                if result_at(&answer.results, at.saturating_add(1)) == StoreResult::Stored {
                    let count = stored.entry(at).or_default();
                    *count = count.saturating_add(1);
                }
            }
        }
        for (at, (item, _)) in near.iter().enumerate() {
            if stored.get(&at).is_some_and(|count| *count >= ENOUGH_STORED.min(outcome.members.len())) {
                self.settle(item, true);
            }
        }
    }
}

// Whether a searcher that has `before` may miss us now: an endpoint changed, or no relay named there holds.
fn is_elsewhere(before: &Peer, now: &Peer) -> bool {
    let gone = |before: &[u8], now: &[u8], length: usize| {
        let held = |relay: &[u8]| now.chunks_exact(length).any(|other| other == relay);
        now.len() >= length && !before.chunks_exact(length).any(held)
    };
    let (relays4, relays6) =
        (gone(&before.relays4, &now.relays4, COMPACT_V4), gone(&before.relays6, &now.relays6, COMPACT_V6));
    before.ep4 != now.ep4 || before.ep6 != now.ep6 || relays4 || relays6
}

// Whether a record needs no store before its time: taken, or refused for what it is.
fn settled(result: StoreResult) -> bool {
    !matches!(result, StoreResult::Busy | StoreResult::Declined)
}

fn next_time(item: &Item, stored: bool) -> u64 {
    // Stores of the same round spread out with time, instead of falling due together for ever.
    let spread = rand::rng().random_range(0..RETRY_AFTER);
    unix_now().saturating_add(if stored { item.every().saturating_sub(spread) } else { RETRY_AFTER })
}

// What each node of the closest set answered for the first record.
fn results(outcome: &Outcome) -> impl Iterator<Item = StoreResult> {
    outcome
        .members
        .iter()
        .filter(|member| member.answer.responsible)
        .map(|member| result_at(&member.answer.results, 0))
}

// A list cut short says `STORED` for the rest; a result we do not know is a refusal.
fn result_at(results: &[i32], at: usize) -> StoreResult {
    results
        .get(at)
        .map_or(StoreResult::Stored, |result| StoreResult::try_from(*result).unwrap_or(StoreResult::Rejected))
}

fn cut(name: &str) -> String {
    let mut end = name.len().min(MAX_NAME);
    while !name.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    name.get(..end).unwrap_or_default().to_owned()
}

fn file(share: &Share) -> Record {
    Record {
        expires: unix_now().saturating_add(SIGNED_LIFETIME),
        file: Some(FileInfo {
            root: share.root.to_vec(),
            size: share.entry.size,
            name: cut(&share.entry.name),
            ed2k: share.entry.ed2k.to_vec(),
            sources: 1,
            ..FileInfo::default()
        }),
        ..Record::default()
    }
}

fn alias(share: &Share) -> Record {
    Record {
        expires: unix_now().saturating_add(SIGNED_LIFETIME),
        alias: Some(Alias {
            scheme: ED2K_SCHEME.to_owned(),
            id: ed2k_id(&share.entry.ed2k, share.entry.size),
            rel: SAME,
            root: share.root.to_vec(),
            size: share.entry.size,
            name: cut(&share.entry.name),
            ..Alias::default()
        }),
        ..Record::default()
    }
}
