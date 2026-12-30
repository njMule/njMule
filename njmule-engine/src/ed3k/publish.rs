// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Publishing the shared files on Kad: source records every four hours, keyword and alias records for a week
//! (`Protocol.md` §10.3, §10.4, §10.8).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prost::Message;
use rand::RngExt;

use crate::ed3k::dht::{Dht, Operation, Outcome, unix_now};
use crate::ed3k::identity::RoutingId;
use crate::ed3k::kad::{ed2k_alias_target, file_target, keyword_target, publish_keywords};
use crate::ed3k::lock;
use crate::ed3k::node::Node;
use crate::ed3k::records::{ED2K_SCHEME, SAME, SIGNED_LIFETIME, ed2k_id, sign};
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
        let (kind, word) = match self {
            Self::Source(_) => (KadKind::Source, String::new()),
            Self::Alias(_) => (KadKind::Alias, String::new()),
            Self::Keyword(_, word) => (KadKind::Keyword, word.clone()),
        };
        SavedItem { kind: kind as u32, target: self.target().to_vec(), word, due }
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

    fn every(&self) -> u64 {
        if matches!(self, Self::Source(_)) { SOURCE_EVERY } else { SIGNED_EVERY }
    }
}

/// Publishes the shared files.
pub struct Publisher {
    node: Arc<Node>,
    dht: Arc<Dht>,
    shares: Arc<Shares>,
    enough_contacts: usize,
    file: PathBuf,
    // When each item is due, in Unix time; those of the files shared now.
    due: Mutex<BTreeMap<Item, u64>>,
}

impl Publisher {
    /// Publishes while the routing table holds `enough_contacts`; what is due is kept in `directory`.
    pub fn new(node: Arc<Node>, dht: Arc<Dht>, shares: Arc<Shares>, enough_contacts: usize, directory: &Path) -> Self {
        let file = directory.join(PUBLISHED_FILE);
        let saved = atomic_files::read(&file, |data| {
            SavedItems::decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        });
        let due = saved.map(|saved| saved.items).unwrap_or_default().into_iter().filter_map(Item::of).collect();
        Self { node, dht, shares, enough_contacts, file, due: Mutex::new(due) }
    }

    pub fn save(&self) {
        let items = lock(&self.due).iter().filter(|(_, due)| **due > 0).map(|(item, due)| item.saved(*due)).collect();
        if let Err(e) = atomic_files::write(&self.file, &SavedItems { items }.encode_to_vec()) {
            tracing::warn!("Cannot save {}: {e}", self.file.display());
        }
    }

    /// Stores what is due, one target after the other, for as long as it is polled.
    pub async fn run(self: Arc<Self>) {
        loop {
            self.take_shares();
            while self.dht.contacts() >= self.enough_contacts
                && let Some(item) = self.next_due(unix_now())
            {
                self.publish(&item).await;
            }
            let _ = tokio::time::timeout(ROUND, self.shares.changed()).await;
        }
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
        let mut due = lock(&self.due);
        // The items of a file about to be hashed keep their time.
        due.retain(|item, _| !all_hashed || wanted.contains(item));
        for item in wanted {
            due.entry(item).or_insert(0);
        }
    }

    fn next_due(&self, now: u64) -> Option<Item> {
        let due = lock(&self.due);
        let (item, _) = due.iter().filter(|(_, at)| **at <= now).min_by_key(|(_, at)| **at)?;
        Some(item.clone())
    }

    fn settle(&self, item: &Item, stored: bool) {
        // Stores of the same round spread out with time, instead of falling due together for ever.
        let spread = rand::rng().random_range(0..RETRY_AFTER);
        let wait = if stored { item.every().saturating_sub(spread) } else { RETRY_AFTER };
        if let Some(at) = lock(&self.due).get_mut(item) {
            *at = unix_now().saturating_add(wait);
        }
    }

    async fn publish(&self, item: &Item) {
        let stored = match item {
            Item::Source(target) => self.publish_source(item, *target).await,
            Item::Alias(target) => {
                let records =
                    self.shared_under(|share| ed2k_alias_target(&share.entry.ed2k, share.entry.size) == *target);
                let aliases = records.iter().map(|share| sign(self.node.key(), KadKind::Alias, target, &alias(share)));
                let store = Store { aliases: aliases.collect(), ..Store::default() };
                self.store(*target, KadKind::Alias, store).await
            }
            Item::Keyword(target, word) => {
                let records = self.shared_under(|share| publish_keywords(&share.entry.name).contains(word));
                let mut stored = true;
                for files in records.chunks(MAX_FILES_PER_STORE) {
                    let signed =
                        files.iter().map(|share| sign(self.node.key(), KadKind::Keyword, target, &file(share)));
                    let store = Store { files: signed.collect(), ..Store::default() };
                    stored &= self.store(*target, KadKind::Keyword, store).await;
                }
                stored
            }
        };
        self.settle(item, stored);
    }

    fn shared_under(&self, is: impl Fn(&Share) -> bool) -> Vec<Share> {
        let mut shares = self.shares.all();
        shares.retain(is);
        shares
    }

    async fn store(&self, target: [u8; 16], kind: KadKind, store: Store) -> bool {
        let outcomes = self.dht.lookup(target, Operation::Store(kind, Box::new(store)), &[]).await;
        let settled = |result: StoreResult| !matches!(result, StoreResult::Busy | StoreResult::Declined);
        outcomes.iter().any(|outcome| results(outcome).any(settled))
    }

    // Whether a searcher could reach us: a record naming an address nobody reaches only costs failed dials (§10.4).
    fn source(&self) -> Option<Peer> {
        let mut source = Peer::default();
        for ipv6 in [false, true] {
            if self.node.speaks(ipv6) && !self.node.nat(ipv6, |nat| nat.is_proven_closed()) {
                let endpoint = self.node.advertised(ipv6).map(encode_endpoint).unwrap_or_default();
                if ipv6 { source.ep6 = endpoint } else { source.ep4 = endpoint }
            }
        }
        let proven_closed = [false, true]
            .into_iter()
            .filter(|ipv6| self.node.speaks(*ipv6))
            .all(|ipv6| self.node.nat(ipv6, |nat| nat.is_proven_closed()));
        (!proven_closed).then_some(source)
    }

    // One lookup stores the source under its target; the nodes it found then take the targets that follow near it.
    async fn publish_source(&self, item: &Item, target: [u8; 16]) -> bool {
        let Some(source) = self.source() else {
            return false;
        };
        let store = Store { source: Some(source.clone()), ..Store::default() };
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
