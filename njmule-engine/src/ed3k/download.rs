// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Downloads from `ed3k` nodes joined to those of the engine (`Protocol.md` §12, §14): the root of a file and its
//! sources are looked up, then blocks the eD2K sources are not asked for are fetched, each checked under the root.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prost::Message;
use tokio::sync::{Notify, mpsc};

use crate::ed3k::coexistence::ByteAvailability;
use crate::ed3k::dht::{Dht, Operation, unix_now};
use crate::ed3k::exchange::{Exchange, Fault, Reader, Writer, refusal};
use crate::ed3k::host::{BlockSpan, Host, Wanted};
use crate::ed3k::identity::NodeId;
use crate::ed3k::kad::{ed2k_alias_target, file_target};
use crate::ed3k::limit::Limit;
use crate::ed3k::lock;
use crate::ed3k::merkle::{
    BLOCK_SIZE, MAX_HASH_REQUEST_COUNT, MAX_QUEUED_HASH_REQUEST_COUNT, block_count, piece_count, verify_block,
    verify_proof,
};
use crate::ed3k::node::{Node, Peer};
use crate::ed3k::pairs::{Pairs, Trust};
use crate::ed3k::punch::{Punching, Whereabouts};
use crate::ed3k::records::{Checking, SAME, checked, source};
use crate::ed3k::tls::Expected;
use crate::ed3k::transfer::{block_index, decode_piece_bitmap, piece_index};
use crate::ed3k::transport::{BlockGroup, HostGroup, SiteGroup};
use crate::ed3k::wire::{
    BadBlock, Block, BlockRequest, ErrorCode, FileRequest, FileStatus, HashAnswer, HashRequest, KadKind, Query,
    SlotOffer, frame_type, zstd_decompress_bounded,
};
use crate::files::hash::file_hasher;
use crate::files::part_file;
use crate::util::instants;

const ROUND: Duration = Duration::from_secs(2);
const MAX_STREAMS: usize = 48;
const MAX_STREAMS_PER_FILE: usize = 8;
const LOOKUPS_AT_ONCE: usize = 4;
// What was not found, or broke off, is tried again after the first wait, then twice as long each time up to the last:
// a lookup with few contacts, or one lost connection, would otherwise hold a download back for long.
const ALIAS_AGAIN: Waits = Waits(Duration::from_secs(60), Duration::from_secs(30 * 60));
const SOURCES_AGAIN: Waits = Waits(Duration::from_secs(30), Duration::from_secs(20 * 60));
const SOURCE_AGAIN: Waits = Waits(Duration::from_secs(15), Duration::from_secs(10 * 60));
// An uploader that is busy with another file of ours.
const OTHER_FILE_WAIT: Duration = Duration::from_secs(30);
const SHUNNED: Duration = Duration::from_secs(4 * 60 * 60);
const MAX_SOURCES: usize = 100;
const WANTED_SOURCES: u32 = 20;
const ANSWER_WAIT: Duration = Duration::from_secs(30);
// A block asked for, and no byte on the connection for this long.
const STALLED: Duration = Duration::from_secs(20);
// Nothing heard while queued: the uploader asks every 30 minutes whether we are there.
const QUEUE_SILENCE: Duration = Duration::from_secs(35 * 60);
// Nothing to ask for: a slot is not held without use.
const NOTHING_TO_ASK: Duration = Duration::from_secs(25);
const CHECK_EVERY: Duration = Duration::from_secs(1);
const FIRST_OUTSTANDING: usize = 4;
const MOST_OUTSTANDING: usize = 16;
const RECHECK_MIN: u32 = 30 * 60;
const RECHECK_MAX: u32 = 4 * 60 * 60;
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const CV: usize = 32;
// Parts that failed with bytes of both networks in them, before an unproven root is given up.
const MIXED_FAILURES: u32 = 2;

// The first and the last wait of something tried again and again.
struct Waits(Duration, Duration);

// How long the next try waits.
#[derive(Debug, Clone, Copy)]
struct Backoff(Duration);

impl Backoff {
    fn new(waits: &Waits) -> Self {
        Self(waits.0)
    }

    // The time of the next try after one that came to nothing.
    fn next(&mut self, waits: &Waits) -> Instant {
        let wait = self.0;
        self.0 = wait.saturating_mul(2).min(waits.1);
        instants::later(Instant::now(), wait)
    }
}

// When an uploader is asked again after a stream with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    /// It broke off, or could not be reached.
    Retry,
    /// It broke off while blocks came.
    Resume,
    After(Duration),
}

/// Failed and pending dials of sources, which a false record would otherwise aim at anybody
/// (`extensions/ip-diversity.md` §2.5).
#[derive(Default)]
struct Dials {
    failed: Vec<([u8; 16], IpAddr, Instant)>,
}

impl Dials {
    fn may(&mut self, file: &[u8; 16], ip: IpAddr, now: Instant) -> bool {
        self.failed.retain(|(_, _, at)| now.saturating_duration_since(*at) < HOUR);
        let of_file = |near: &dyn Fn(IpAddr) -> bool| {
            self.failed.iter().filter(|(other, at, _)| other == file && near(*at)).count()
        };
        let (host, site, block) = (HostGroup::of(ip), SiteGroup::of(ip), BlockGroup::of(ip));
        of_file(&|other| HostGroup::of(other) == host) < 2
            && of_file(&|other| SiteGroup::of(other) == site) < 4
            && of_file(&|other| BlockGroup::of(other) == block) < 8
            && self.failed.iter().filter(|(_, at, _)| HostGroup::of(*at) == host).count() < 8
    }
}

struct Candidate {
    expected: Expected,
    at: Whereabouts,
    next_try: Instant,
    wait: Backoff,
    active: bool,
}

impl Candidate {
    fn ended(&mut self, again: Again) {
        if again != Again::Retry {
            self.wait = Backoff::new(&SOURCE_AGAIN);
        }
        self.next_try = match again {
            Again::Retry | Again::Resume => self.wait.next(&SOURCE_AGAIN),
            Again::After(wait) => instants::later(Instant::now(), wait),
        };
    }
}

struct FileState {
    wanted: Wanted,
    root: Option<[u8; 32]>,
    trust: Trust,
    cvs: Vec<Option<[u8; CV]>>,
    // The last block passed: the size is proven, and a bad block its sender's fault (§12.3).
    size_proven: bool,
    // What came over `ed3k`.
    covered: ByteAvailability,
    mixed_failures: u32,
    // The part that is to prove the root, filled over `ed3k` alone as far as possible.
    proving: Option<usize>,
    sources: HashMap<[u8; 12], Candidate>,
    next_alias: Instant,
    alias_wait: Backoff,
    next_sources: Instant,
    sources_wait: Backoff,
    looking: bool,
    checking_data: bool,
}

struct JointFile {
    ed2k: [u8; 16],
    size: u64,
    blocks: usize,
    state: Mutex<FileState>,
}

impl JointFile {
    fn new(wanted: Wanted) -> Self {
        let now = Instant::now();
        let blocks = usize::try_from(block_count(wanted.size)).unwrap_or(0);
        let (ed2k, size) = (wanted.ed2k, wanted.size);
        let state = FileState {
            wanted,
            root: None,
            trust: Trust::Claimed,
            cvs: Vec::new(),
            size_proven: false,
            covered: ByteAvailability::new(size),
            mixed_failures: 0,
            proving: None,
            sources: HashMap::new(),
            next_alias: now,
            alias_wait: Backoff::new(&ALIAS_AGAIN),
            next_sources: now,
            sources_wait: Backoff::new(&SOURCES_AGAIN),
            looking: false,
            checking_data: false,
        };
        Self { ed2k, size, blocks, state: Mutex::new(state) }
    }

    fn take_root(&self, state: &mut FileState, root: [u8; 32], trust: Trust) {
        if state.root != Some(root) {
            state.root = Some(root);
            state.cvs = vec![None; self.blocks];
            if let [only] = state.cvs.as_mut_slice() {
                *only = Some(root);
            }
            state.size_proven = false;
            state.sources.clear();
            state.next_sources = Instant::now();
            state.sources_wait = Backoff::new(&SOURCES_AGAIN);
            state.proving = None;
            state.mixed_failures = 0;
            state.covered.take();
        }
        state.trust = trust;
    }

    // The bytes that came under the root.
    fn drop_root(&self, state: &mut FileState) -> Vec<Range<u64>> {
        state.root = None;
        state.cvs.clear();
        state.sources.clear();
        state.covered.take()
    }

    fn cv(&self, index: u64) -> Option<[u8; CV]> {
        *lock(&self.state).cvs.get(usize::try_from(index).ok()?)?
    }

    // The next run of block values still unknown, `most` at a time.
    fn missing_cvs(&self, most: u32) -> Option<(usize, u32)> {
        let state = lock(&self.state);
        let first = state.cvs.iter().position(Option::is_none)?;
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let run = state.cvs.iter().skip(first).take(most).take_while(|cv| cv.is_none()).count();
        Some((first, u32::try_from(run).ok()?))
    }
}

/// How the joint downloads stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Downloads whose root is known.
    pub files: usize,
    pub sources: usize,
    /// Streams open with uploaders, and those of them with a slot.
    pub streams: usize,
    pub receiving: usize,
}

/// The downloads `ed3k` nodes help with.
pub struct Joint {
    node: Arc<Node>,
    dht: Arc<Dht>,
    punching: Arc<Punching>,
    host: Host,
    limit: Arc<Limit>,
    pairs: Arc<Pairs>,
    enabled: AtomicBool,
    files: Mutex<HashMap<[u8; 16], Arc<JointFile>>>,
    // Nodes a stream is open with: one at a time, whatever the file.
    uploaders: Mutex<HashSet<NodeId>>,
    dials: Mutex<Dials>,
    bad_blocks: Mutex<HashMap<NodeId, Vec<Instant>>>,
    lookups: AtomicUsize,
    receiving: AtomicUsize,
    news: Notify,
}

struct Busy<'a>(&'a AtomicUsize);

impl<'a> Busy<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::Relaxed);
        Self(count)
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

// Keeps a second stream with the same uploader from starting.
struct Uploader {
    joint: Arc<Joint>,
    id: NodeId,
}

impl Uploader {
    fn take(joint: &Arc<Joint>, id: NodeId) -> Option<Self> {
        lock(&joint.uploaders).insert(id).then(|| Self { joint: joint.clone(), id })
    }
}

impl Drop for Uploader {
    fn drop(&mut self) {
        lock(&self.joint.uploaders).remove(&self.id);
    }
}

impl Joint {
    pub fn new(
        node: Arc<Node>,
        dht: Arc<Dht>,
        punching: Arc<Punching>,
        host: Host,
        limit: Arc<Limit>,
        pairs: Arc<Pairs>,
        enabled: bool,
    ) -> Self {
        Self {
            node,
            dht,
            punching,
            host,
            limit,
            pairs,
            enabled: AtomicBool::new(enabled),
            files: Mutex::default(),
            uploaders: Mutex::default(),
            dials: Mutex::default(),
            bad_blocks: Mutex::default(),
            lookups: AtomicUsize::new(0),
            receiving: AtomicUsize::new(0),
            news: Notify::new(),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.news.notify_one();
    }

    pub fn counts(&self) -> Counts {
        let files = lock(&self.files);
        let mut counts = Counts {
            streams: lock(&self.uploaders).len(),
            receiving: self.receiving.load(Ordering::Relaxed),
            ..Counts::default()
        };
        for file in files.values() {
            let state = lock(&file.state);
            counts.files = counts.files.saturating_add(usize::from(state.root.is_some()));
            counts.sources = counts.sources.saturating_add(state.sources.len());
        }
        counts
    }

    /// Whether we hold a stream with the node whose ID starts with `obf_id`: eD2K leaves it alone meanwhile (§14.4).
    pub fn knows(&self, obf_id: &[u8; 12]) -> bool {
        lock(&self.uploaders).iter().any(|id| id.obf_id() == *obf_id)
    }

    /// Follows the running downloads, for as long as it is polled.
    pub async fn run(self: Arc<Self>) {
        loop {
            let wanted = if self.enabled.load(Ordering::Relaxed) { self.host.wanted().await } else { Vec::new() };
            self.follow(wanted);
            let files: Vec<Arc<JointFile>> = lock(&self.files).values().cloned().collect();
            for file in &files {
                self.advance(file);
            }
            let _ = tokio::time::timeout(ROUND, self.news.notified()).await;
        }
    }

    fn follow(&self, wanted: Vec<Wanted>) {
        let mut files = lock(&self.files);
        let names: HashSet<[u8; 16]> = wanted.iter().map(|file| file.ed2k).collect();
        files.retain(|ed2k, _| names.contains(ed2k));
        for file in wanted {
            match files.get(&file.ed2k).filter(|known| known.size == file.size) {
                Some(known) => lock(&known.state).wanted = file,
                None => {
                    files.insert(file.ed2k, Arc::new(JointFile::new(file)));
                }
            }
        }
    }

    // Starts what a download is ready for.
    fn advance(self: &Arc<Self>, file: &Arc<JointFile>) {
        let now = Instant::now();
        let mut state = lock(&file.state);
        if state.wanted.unchecked_data.is_some() {
            if !state.checking_data {
                state.checking_data = true;
                tokio::spawn(self.clone().check_data(file.clone()));
            }
            return;
        }
        match self.pairs.root(file.ed2k, file.size) {
            Some((root, trust)) => file.take_root(&mut state, root, trust),
            None if state.root.is_some() => {
                file.drop_root(&mut state);
            }
            None => {}
        }
        let free = self.lookups.load(Ordering::Relaxed) < LOOKUPS_AT_ONCE && self.dht.can_look_up();
        let Some(root) = state.root else {
            if free && !state.looking && now >= state.next_alias {
                state.looking = true;
                tokio::spawn(self.clone().look_up_root(file.clone()));
            }
            return;
        };
        if free && !state.looking && now >= state.next_sources {
            state.looking = true;
            tokio::spawn(self.clone().look_up_sources(file.clone(), root));
        }
        let hinted: Vec<(SocketAddr, [u8; 12])> = state.wanted.hinted.clone();
        for (address, obf_id) in hinted {
            add_source(
                &mut state,
                Expected::Prefix(obf_id),
                Whereabouts { endpoints: vec![address], ..Whereabouts::default() },
            );
        }
        let open = lock(&self.uploaders).len();
        let of_file = state.sources.values().filter(|source| source.active).count();
        let room = MAX_STREAMS.saturating_sub(open).min(MAX_STREAMS_PER_FILE.saturating_sub(of_file));
        for source in state.sources.values_mut().filter(|source| !source.active && now >= source.next_try).take(room) {
            source.active = true;
            let (expected, at) = (source.expected, source.at.clone());
            tokio::spawn(self.clone().use_source(file.clone(), root, expected, at));
        }
    }

    async fn look_up_root(self: Arc<Self>, file: Arc<JointFile>) {
        let _busy = Busy::new(&self.lookups);
        let target = ed2k_alias_target(&file.ed2k, file.size);
        let outcomes = self.dht.lookup(target, Operation::Search(KadKind::Alias, Query::default()), &[]).await;
        // The roots most sites stand for first.
        let mut claims: HashMap<[u8; 32], u32> = HashMap::new();
        for answer in outcomes.iter().flat_map(|outcome| &outcome.members).map(|member| &member.answer) {
            for (at, signed) in answer.aliases.iter().enumerate() {
                let key = usize::try_from(signed.key).ok().and_then(|key| answer.keys.get(key));
                let key: Option<[u8; 32]> = key.and_then(|key| key.as_slice().try_into().ok());
                let record =
                    key.and_then(|key| checked(signed, &key, KadKind::Alias, &target, unix_now(), Checking::Searching));
                let alias = record.and_then(|record| record.alias);
                if let Some(alias) = alias.filter(|alias| alias.rel == SAME && alias.size == file.size)
                    && let Ok(root) = alias.root.try_into()
                {
                    let sites = claims.entry(root).or_default();
                    *sites = (*sites).max(answer.sites.get(at).copied().unwrap_or(0));
                }
            }
        }
        let mut claims: Vec<([u8; 32], u32)> = claims.into_iter().collect();
        claims.sort_by_key(|(root, sites)| (std::cmp::Reverse(*sites), *root));
        for (root, _) in &claims {
            self.pairs.claim(file.ed2k, file.size, *root);
        }
        {
            let mut state = lock(&file.state);
            state.looking = false;
            state.next_alias = state.alias_wait.next(&ALIAS_AGAIN);
        }
        if !claims.is_empty() {
            self.news.notify_one();
        }
    }

    async fn look_up_sources(self: Arc<Self>, file: Arc<JointFile>, root: [u8; 32]) {
        let _busy = Busy::new(&self.lookups);
        let operation = Operation::Search(KadKind::Source, Query::default());
        let outcomes = self.dht.lookup(file_target(&root), operation, &[]).await;
        let acceptable = |address| self.node.is_acceptable(address);
        let found: Vec<_> = outcomes
            .iter()
            .flat_map(|outcome| &outcome.members)
            .flat_map(|member| &member.answer.sources)
            .filter_map(|peer| source(peer, &acceptable))
            .collect();
        let mut state = lock(&file.state);
        state.looking = false;
        if state.root == Some(root) {
            for source in found {
                self.add(&mut state, source.id, source.at);
            }
            state.next_sources = if state.sources.is_empty() {
                state.sources_wait.next(&SOURCES_AGAIN)
            } else {
                instants::later(Instant::now(), SOURCES_AGAIN.1)
            };
        }
        drop(state);
        self.news.notify_one();
    }

    fn add(&self, state: &mut FileState, id: NodeId, at: Whereabouts) {
        if id != self.node.id() {
            add_source(state, Expected::Node(id), at);
        }
    }

    // One turn with a source: connects, downloads what it can, and says when to come back.
    async fn use_source(self: Arc<Self>, file: Arc<JointFile>, root: [u8; 32], expected: Expected, at: Whereabouts) {
        let again = match self.reach(&file, &expected, at).await {
            Some(peer) => self.stream(&file, root, peer, None).await,
            None => Again::Retry,
        };
        let mut state = lock(&file.state);
        if let Some(source) = state.sources.get_mut(&expected.obf_id()) {
            source.active = false;
            source.ended(again);
        }
        drop(state);
        self.news.notify_one();
    }

    async fn reach(&self, file: &JointFile, expected: &Expected, mut at: Whereabouts) -> Option<Arc<Peer>> {
        if let Some(peer) = self.node.connected(expected) {
            return Some(peer);
        }
        at.endpoints.retain(|address| self.node.speaks(address.is_ipv6()));
        let started = Instant::now();
        if !self.node.is_named_network() {
            let mut dials = lock(&self.dials);
            at.endpoints.retain(|address| {
                let may = dials.may(&file.ed2k, address.ip(), started);
                if may {
                    // Pending it counts as failed, until it is not.
                    dials.failed.push((file.ed2k, address.ip(), started));
                }
                may
            });
        }
        let reached = match expected {
            Expected::Node(id) => self.punching.connect(*id, &at).await,
            // Only the start of its ID is known: no relay could be asked for it.
            Expected::Prefix(_) => match at.endpoints.first() {
                Some(address) => self.node.connect(*expected, *address).await.ok(),
                None => None,
            },
        };
        match &reached {
            Some(peer) => {
                let reached = (file.ed2k, peer.address.ip(), started);
                lock(&self.dials).failed.retain(|failed| *failed != reached);
            }
            None => tracing::debug!("No ed3k source at {at:?}"),
        }
        reached
    }

    /// The eD2K hash and name of a file known by its root alone, as one of its sources says.
    pub async fn identify(&self, root: [u8; 32], size: u64) -> Option<([u8; 16], String)> {
        let operation = Operation::Search(KadKind::Source, Query::default());
        let outcomes = self.dht.lookup(file_target(&root), operation, &[]).await;
        let acceptable = |address| self.node.is_acceptable(address);
        let sources = outcomes.iter().flat_map(|outcome| &outcome.members).flat_map(|member| &member.answer.sources);
        for source in sources.filter_map(|peer| source(peer, &acceptable)) {
            let Some(peer) = self.punching.connect(source.id, &source.at).await else {
                continue;
            };
            if let Some(known) = ask_status(&peer, root).await.filter(|status| status.size == size)
                && let Ok(ed2k) = known.ed2k.try_into()
            {
                return Some((ed2k, known.name));
            }
        }
        None
    }

    /// An uploader offers the slot we waited for, on an exchange it opened.
    pub async fn offered(self: Arc<Self>, peer: Arc<Peer>, offer: SlotOffer, exchange: Exchange) {
        let wanted = {
            let files = lock(&self.files);
            files.values().find(|file| lock(&file.state).root.is_some_and(|root| offer.root == root)).cloned()
        };
        let Some((file, root)) = wanted.and_then(|file| {
            let root = lock(&file.state).root?;
            Some((file, root))
        }) else {
            return exchange.refuse(ErrorCode::NotFound, 0).await;
        };
        if lock(&self.uploaders).contains(&peer.id) {
            // Our own stream with it stands: the slot is granted there.
            return;
        }
        let again = self.stream(&file, root, peer.clone(), Some(exchange)).await;
        let mut state = lock(&file.state);
        if let Some(source) = state.sources.get_mut(&peer.id.obf_id()) {
            source.ended(again);
        }
    }

    // A file stream with an uploader; how long it is left alone after it.
    async fn stream(
        self: &Arc<Self>,
        file: &Arc<JointFile>,
        root: [u8; 32],
        peer: Arc<Peer>,
        offered: Option<Exchange>,
    ) -> Again {
        let Some(_only) = Uploader::take(self, peer.id) else {
            return Again::After(OTHER_FILE_WAIT);
        };
        let exchange = match offered {
            Some(exchange) => exchange,
            None => match peer.open().await {
                Ok(exchange) => exchange,
                Err(_) => return Again::Retry,
            },
        };
        let Exchange { reader, writer } = exchange;
        let (incoming_in, incoming) = mpsc::channel(1);
        let reading = tokio::spawn(read(reader, incoming_in));
        let pieces = usize::try_from(piece_count(file.size)).unwrap_or(0);
        let mut stream = Stream {
            joint: self.clone(),
            file: file.clone(),
            root,
            peer,
            pieces: vec![false; pieces],
            rank: u32::MAX,
            greeted: false,
            outstanding: Vec::new(),
            most_outstanding: FIRST_OUTSTANDING,
            hashes_asked: None,
            hashes_at_once: MAX_HASH_REQUEST_COUNT,
            no_hashes: false,
            heard: Instant::now(),
            useful: Instant::now(),
            writer,
            receiving: false,
            delivered: false,
        };
        let again = stream.run(incoming).await;
        reading.abort();
        stream.writer.finish();
        if stream.delivered && again == Again::Retry { Again::Resume } else { again }
    }

    // Every byte is there and no part hashes came to check them: ours show whether the root was right (§14.4).
    async fn check_data(self: Arc<Self>, file: Arc<JointFile>) {
        let path = lock(&file.state).wanted.unchecked_data.clone();
        let Some(path) = path else {
            return;
        };
        let hashing = tokio::task::spawn_blocking(move || file_hasher::hash_file(&path)).await;
        let root = lock(&file.state).root;
        if let Ok(Ok(hashes)) = hashing {
            let right = hashes.ed2k.file_hash() == file.ed2k
                && self.host.hash_set(file.ed2k, hashes.ed2k.part_hashes().to_vec()).await;
            let mut state = lock(&file.state);
            if let Some(root) = root {
                self.pairs.settle(file.ed2k, file.size, root, if right { Trust::Trusted } else { Trust::False });
            }
            if !right {
                tracing::info!("The data of {} is another file's", state.wanted.name);
                file.drop_root(&mut state);
                self.host.discard(file.ed2k, std::iter::once(0..file.size).collect());
            }
        }
        lock(&file.state).checking_data = false;
    }

    /// A part of a download passed or failed under its MD4 hash, which weighs the root its blocks came under.
    pub fn part_checked(&self, ed2k: &[u8; 16], part: usize, passed: bool) {
        let Some(file) = lock(&self.files).get(ed2k).cloned() else {
            return;
        };
        let range = part_file::part_range(file.size, part);
        let mut state = lock(&file.state);
        let Some(root) = state.root else {
            return;
        };
        let whole = state.covered.covers(range.start, range.end);
        let first = range.start.div_ceil(BLOCK_SIZE as u64);
        let block = first.saturating_mul(BLOCK_SIZE as u64);
        let holds_a_block = (block..range.end).step_by(BLOCK_SIZE).any(|at| {
            let end = at.saturating_add(BLOCK_SIZE as u64).min(file.size);
            end <= range.end && state.covered.covers(at, end)
        });
        if state.proving == Some(part) {
            state.proving = None;
        }
        let verdict = match passed {
            true if whole || holds_a_block => Some(Trust::Trusted),
            true => None,
            false => {
                state.covered.clear_range(range.start, range.end);
                if whole {
                    Some(Trust::False)
                } else {
                    if holds_a_block {
                        state.mixed_failures = state.mixed_failures.saturating_add(1);
                    }
                    let given_up = state.trust != Trust::Trusted && state.mixed_failures >= MIXED_FAILURES;
                    given_up.then_some(Trust::False)
                }
            }
        };
        let Some(trust) = verdict else {
            return;
        };
        // Settled while the state is held: no stream goes on, or starts, under a root just found false.
        self.pairs.settle(*ed2k, file.size, root, trust);
        if trust == Trust::False {
            tracing::info!("The root of {} is another file's", state.wanted.name);
            let wrong = file.drop_root(&mut state);
            self.host.discard(*ed2k, wrong);
        } else {
            state.trust = trust;
        }
        drop(state);
        self.news.notify_one();
    }

    // A block of the right form failed under the root: its sender is at fault once the size is proven (§12.3).
    fn bad_block(&self, peer: &Peer) {
        let now = Instant::now();
        let bad = {
            let mut bad_blocks = lock(&self.bad_blocks);
            let bad = bad_blocks.entry(peer.id).or_default();
            bad.retain(|at| now.saturating_duration_since(*at) < DAY);
            bad.push(now);
            bad.len()
        };
        if bad >= 2 {
            tracing::info!("Banned the ed3k node {} for a day: it sent bad blocks", peer.id);
            self.node.ban(peer, DAY, HOUR);
        }
    }
}

fn add_source(state: &mut FileState, expected: Expected, at: Whereabouts) {
    if let Some(known) = state.sources.get_mut(&expected.obf_id()) {
        for endpoint in at.endpoints {
            if !known.at.endpoints.contains(&endpoint) {
                known.at.endpoints.insert(0, endpoint);
                known.at.endpoints.truncate(4);
            }
        }
        // The relays named last are those that hold.
        if !at.relays.is_empty() {
            known.at.relays = at.relays;
            known.expected = expected;
        }
    } else if state.sources.len() < MAX_SOURCES {
        let wait = Backoff::new(&SOURCE_AGAIN);
        let source = Candidate { expected, at, next_try: Instant::now(), wait, active: false };
        state.sources.insert(expected.obf_id(), source);
    }
}

// What an uploader says of a file, wanting nothing of it.
async fn ask_status(peer: &Arc<Peer>, root: [u8; 32]) -> Option<FileStatus> {
    let asking = async {
        let mut exchange = peer.open().await.ok()?;
        let request = FileRequest { root: root.to_vec(), ..FileRequest::default() };
        exchange.writer.write(frame_type::FILE_REQUEST, &request).await.ok()?;
        let status = exchange.reader.expect::<FileStatus>(frame_type::FILE_STATUS).await.ok()?;
        let done = FileRequest { done: true, ..FileRequest::default() };
        let _ = exchange.writer.write(frame_type::FILE_REQUEST, &done).await;
        exchange.writer.finish();
        Some(status)
    };
    tokio::time::timeout(ANSWER_WAIT, asking).await.ok().flatten()
}

// What an uploader sends, a block with its bytes.
enum Incoming {
    Status(FileStatus),
    Hashes(HashAnswer),
    Block(Block, Vec<u8>),
    Refused(ErrorCode, u32),
    /// What breaks the protocol.
    Fault,
}

async fn read(mut reader: Reader, incoming: mpsc::Sender<Incoming>) {
    loop {
        let next = match next(&mut reader).await {
            Ok(next) => next,
            Err(Fault::Ended) => return,
            Err(_) => Incoming::Fault,
        };
        let last = matches!(next, Incoming::Fault);
        if incoming.send(next).await.is_err() || last {
            return;
        }
    }
}

async fn next(reader: &mut Reader) -> Result<Incoming, Fault> {
    let frame = reader.read().await?;
    let body = frame.body.as_slice();
    let malformed = |_| Fault::Malformed;
    Ok(match frame.frame_type {
        frame_type::FILE_STATUS => Incoming::Status(FileStatus::decode(body).map_err(malformed)?),
        frame_type::HASH_ANSWER => Incoming::Hashes(HashAnswer::decode(body).map_err(malformed)?),
        frame_type::BLOCK => {
            let block = Block::decode(body).map_err(malformed)?;
            let size = usize::try_from(block.size).ok().filter(|size| *size <= BLOCK_SIZE).ok_or(Fault::Malformed)?;
            let data = reader.bytes(size).await?;
            Incoming::Block(block, data)
        }
        frame_type::ERROR => match refusal(&frame) {
            Fault::Refused(code, retry_after) => Incoming::Refused(code, retry_after),
            other => return Err(other),
        },
        _ => return Err(Fault::Malformed),
    })
}

struct Stream {
    joint: Arc<Joint>,
    file: Arc<JointFile>,
    root: [u8; 32],
    peer: Arc<Peer>,
    // The pieces the uploader has.
    pieces: Vec<bool>,
    // 0 while we hold a slot.
    rank: u32,
    greeted: bool,
    outstanding: Vec<BlockSpan>,
    most_outstanding: usize,
    hashes_asked: Option<(usize, u32)>,
    hashes_at_once: u32,
    no_hashes: bool,
    heard: Instant,
    useful: Instant,
    writer: Writer,
    receiving: bool,
    delivered: bool,
}

// How a stream goes on, or when its uploader is asked again.
type Step = Result<(), Again>;

impl Stream {
    async fn run(&mut self, mut incoming: mpsc::Receiver<Incoming>) -> Again {
        // Behind a router, it offers us a slot through our relays when this connection is gone.
        let [relays4, relays6] = self.joint.punching.our_relays().map(|list| (!list.is_empty()).then_some(list));
        let request = FileRequest {
            root: self.root.to_vec(),
            want_sources: WANTED_SOURCES,
            relays4,
            relays6,
            ..FileRequest::default()
        };
        if self.writer.write(frame_type::FILE_REQUEST, &request).await.is_err() {
            return Again::Retry;
        }
        let mut checks = tokio::time::interval(CHECK_EVERY);
        loop {
            let step = tokio::select! {
                next = incoming.recv() => match next {
                    Some(next) => {
                        self.heard = Instant::now();
                        self.take(next).await
                    }
                    None => Err(Again::Retry),
                },
                _ = checks.tick() => self.check().await,
            };
            if let Err(again) = step {
                return again;
            }
            if let Err(again) = self.ask().await {
                return again;
            }
        }
    }

    async fn write<M: Message>(&mut self, kind: u64, message: &M) -> Step {
        self.writer.write(kind, message).await.map_err(|_| Again::Retry)
    }

    fn holds_slot(&self) -> bool {
        self.greeted && self.rank == 0
    }

    async fn check(&mut self) -> Step {
        let now = Instant::now();
        let silent = now.saturating_duration_since(self.heard);
        if lock(&self.file.state).root != Some(self.root) || !self.joint.is_running(&self.file) {
            return self.done().await;
        }
        if !self.greeted {
            return if silent >= ANSWER_WAIT { Err(Again::Retry) } else { Ok(()) };
        }
        let waits_for_bytes = !self.outstanding.is_empty() || self.hashes_asked.is_some();
        if waits_for_bytes && self.peer.idle_for() >= STALLED {
            return Err(Again::Retry);
        }
        if silent >= QUEUE_SILENCE {
            return Err(Again::Retry);
        }
        if self.holds_slot() && !waits_for_bytes && now.saturating_duration_since(self.useful) >= NOTHING_TO_ASK {
            return self.done().await;
        }
        Ok(())
    }

    // We want nothing more of this file here: the slot goes to the next at once.
    async fn done(&mut self) -> Step {
        let _ =
            self.writer.write(frame_type::FILE_REQUEST, &FileRequest { done: true, ..FileRequest::default() }).await;
        Err(Again::After(SOURCE_AGAIN.1))
    }

    // Asks for the values of blocks, and with a slot for blocks.
    async fn ask(&mut self) -> Step {
        if !self.greeted {
            return Ok(());
        }
        if self.hashes_asked.is_none() && !self.no_hashes {
            let most = if self.rank == 0 {
                self.hashes_at_once
            } else {
                MAX_QUEUED_HASH_REQUEST_COUNT.min(self.hashes_at_once)
            };
            if let Some((first, count)) = self.file.missing_cvs(most) {
                self.hashes_asked = Some((first, count));
                self.write(frame_type::HASH_REQUEST, &HashRequest { first: first as u64, count }).await?;
            }
        }
        // A few requests ahead keep the line busy; all at once would leave other sources nothing.
        if !self.holds_slot() || self.outstanding.len().saturating_mul(2) > self.most_outstanding {
            return Ok(());
        }
        let most = self.most_outstanding.saturating_sub(self.outstanding.len());
        let blocks = self.reserve(most).await;
        if blocks.is_empty() {
            return Ok(());
        }
        self.useful = Instant::now();
        let request = BlockRequest {
            offset: blocks.iter().map(|block| block.offset).collect(),
            length: blocks.iter().map(|block| block.length).collect(),
            raw: false,
        };
        self.outstanding.extend(blocks);
        self.write(frame_type::BLOCK_REQUEST, &request).await
    }

    // Blocks whose values are known. Until the root is trusted, all of one part: its MD4 then settles the claim.
    async fn reserve(&self, most: usize) -> Vec<BlockSpan> {
        let part = {
            let mut state = lock(&self.file.state);
            if state.trust == Trust::Trusted || !state.wanted.has_hash_set {
                None
            } else {
                let incomplete = |state: &FileState, part: usize| part_file::has(&state.wanted.incomplete, part);
                if state.proving.is_none_or(|part| !incomplete(&state, part)) {
                    let whole = |part: &usize| part_file::has(&state.wanted.untouched, *part) && self.has_part(*part);
                    let parts = 0..state.wanted.incomplete.len();
                    let chosen =
                        parts.clone().find(whole).or_else(|| parts.clone().find(|part| incomplete(&state, *part)));
                    state.proving = chosen;
                }
                match state.proving {
                    Some(part) => Some(part),
                    None => return Vec::new(),
                }
            }
        };
        let blocks = self.joint.host.reserve(self.file.ed2k, self.pieces.clone(), part, most).await;
        let (ready, early): (Vec<BlockSpan>, Vec<BlockSpan>) =
            blocks.into_iter().partition(|block| self.file.cv(block_index(block.offset)).is_some());
        self.joint.host.release(self.file.ed2k, early);
        // A block given back elsewhere may be handed out again while it is still on its way here.
        ready.into_iter().filter(|block| !self.outstanding.contains(block)).collect()
    }

    fn has_part(&self, part: usize) -> bool {
        let range = part_file::part_range(self.file.size, part);
        (piece_index(range.start)..=piece_index(range.end.saturating_sub(1)))
            .all(|piece| self.pieces.get(piece).copied().unwrap_or(false))
    }

    async fn take(&mut self, incoming: Incoming) -> Step {
        match incoming {
            Incoming::Status(status) => self.status(&status).await,
            Incoming::Hashes(answer) => self.hashes(&answer),
            Incoming::Block(block, data) => self.block(&block, data).await,
            Incoming::Refused(ErrorCode::Busy, _) if self.hashes_asked.is_some() && self.greeted => {
                // Less at a time may fit; nothing fits once even one is too many.
                let (_, count) = self.hashes_asked.take().unwrap_or_default();
                self.hashes_at_once = count / 2;
                self.no_hashes = self.hashes_at_once == 0;
                Ok(())
            }
            Incoming::Refused(ErrorCode::NotFound, _) if self.hashes_asked.is_some() && self.greeted => {
                (self.hashes_asked, self.no_hashes) = (None, true);
                Ok(())
            }
            Incoming::Refused(ErrorCode::NotFound, _) => Err(Again::After(SHUNNED)),
            Incoming::Refused(_, retry_after) => Err(match retry_after {
                0 => Again::After(SOURCE_AGAIN.1),
                _ => Again::After(Duration::from_secs(u64::from(retry_after))),
            }),
            Incoming::Fault => Err(Again::After(SHUNNED)),
        }
    }

    async fn status(&mut self, status: &FileStatus) -> Step {
        if !self.greeted {
            // Another size is another tree; another eD2K hash, a file that is not ours.
            let ours = status.ed2k.is_empty() || status.ed2k == self.file.ed2k;
            if status.size != self.file.size || !ours || status.rank.is_none() {
                return Err(Again::After(SHUNNED));
            }
            self.greeted = true;
            self.useful = Instant::now();
        }
        if let Some(have) = &status.have {
            self.pieces = decode_piece_bitmap(have, self.pieces.len(), true);
        }
        let acceptable = |address| self.joint.node.is_acceptable(address);
        {
            let mut state = lock(&self.file.state);
            for source in status.sources.iter().take(50).filter_map(|peer| source(peer, &acceptable)) {
                self.joint.add(&mut state, source.id, source.at);
            }
        }
        let lost = status.rank.is_some_and(|rank| rank > 0) && self.holds_slot();
        if let Some(rank) = status.rank {
            if rank == 0 && self.rank != 0 {
                self.useful = Instant::now();
            }
            self.rank = rank;
            self.count_receiving();
        }
        if lost {
            self.give_back();
        }
        if self.rank > 0
            && let Some(recheck) = status.recheck.filter(|recheck| *recheck > 0)
        {
            return Err(Again::After(Duration::from_secs(u64::from(recheck.clamp(RECHECK_MIN, RECHECK_MAX)))));
        }
        if lost || status.ping {
            return self.write(frame_type::FILE_REQUEST, &FileRequest::default()).await;
        }
        Ok(())
    }

    fn count_receiving(&mut self) {
        let receives = self.holds_slot();
        if receives != self.receiving {
            self.receiving = receives;
            let count = &self.joint.receiving;
            if receives {
                count.fetch_add(1, Ordering::Relaxed)
            } else {
                count.fetch_sub(1, Ordering::Relaxed)
            };
        }
    }

    fn hashes(&mut self, answer: &HashAnswer) -> Step {
        let Some((first, count)) = self.hashes_asked.take() else {
            return Err(Again::After(SHUNNED));
        };
        let read = |bytes: &[u8]| -> Option<Vec<[u8; CV]>> {
            bytes.len().is_multiple_of(CV).then(|| bytes.as_chunks::<CV>().0.to_vec())
        };
        let (Some(cvs), Some(proof)) = (read(&answer.cvs), read(&answer.proof)) else {
            return Err(Again::After(SHUNNED));
        };
        if cvs.len() != usize::try_from(count).unwrap_or(0)
            || !verify_proof(first, self.file.blocks, &cvs, &proof, &self.root)
        {
            return Err(Again::After(SHUNNED));
        }
        let mut state = lock(&self.file.state);
        if state.root == Some(self.root) {
            for (slot, cv) in state.cvs.iter_mut().skip(first).zip(cvs) {
                *slot = Some(cv);
            }
        }
        Ok(())
    }

    async fn block(&mut self, block: &Block, data: Vec<u8>) -> Step {
        let Some(at) = self.outstanding.iter().position(|asked| asked.offset == block.offset) else {
            return Err(Again::After(SHUNNED));
        };
        let asked = self.outstanding.swap_remove(at);
        let length = usize::try_from(asked.length).unwrap_or(0);
        let wire = data.len();
        let plain = match block.plain {
            0 => Some(data),
            plain if plain == asked.length => zstd_decompress_bounded(&data, length).ok(),
            _ => None,
        };
        let (index, blocks) = (block_index(asked.offset), self.file.blocks as u64);
        let Some(plain) = plain.filter(|plain| plain.len() == length) else {
            self.joint.host.release(self.file.ed2k, vec![asked]);
            return Err(Again::After(SHUNNED));
        };
        let expected = self.expected_cv(index);
        let (valid, plain) = match expected {
            // Hashing a block takes long enough to leave the thread to others.
            Some(cv) => tokio::task::spawn_blocking(move || (verify_block(index, blocks, &plain, &cv), plain))
                .await
                .map_err(|_| Again::Retry)?,
            None => (false, plain),
        };
        if !valid {
            self.joint.host.release(self.file.ed2k, vec![asked]);
            let proven = {
                let state = lock(&self.file.state);
                // Nobody is at fault for a block of a root given up meanwhile.
                if state.root != Some(self.root) {
                    return Err(Again::Retry);
                }
                state.size_proven
            };
            if proven && expected.is_some() {
                let _ = self.writer.write(frame_type::BAD_BLOCK, &BadBlock { offset: asked.offset }).await;
                self.joint.bad_block(&self.peer);
            }
            return Err(Again::After(SHUNNED));
        }
        {
            let mut state = lock(&self.file.state);
            if state.root != Some(self.root) {
                self.joint.host.release(self.file.ed2k, vec![asked]);
                return Err(Again::Retry);
            }
            state.size_proven |= index.saturating_add(1) == blocks;
            state.covered.mark_range(asked.offset, asked.end());
            // Under the lock: the bytes of a root found false are discarded after the last of them came.
            self.joint.host.deliver(self.file.ed2k, asked.offset, plain);
        }
        self.joint.limit.moved(wire);
        self.delivered = true;
        self.useful = Instant::now();
        self.most_outstanding = self.most_outstanding.saturating_add(1).min(MOST_OUTSTANDING);
        // Not reading on is what slows the sender down.
        self.joint.limit.take(wire).await;
        self.heard = Instant::now();
        Ok(())
    }

    // The value a block must have, as long as the root is still the one of this stream.
    fn expected_cv(&self, index: u64) -> Option<[u8; CV]> {
        let state = lock(&self.file.state);
        *state.cvs.get(usize::try_from(index).ok()?).filter(|_| state.root == Some(self.root))?
    }

    fn give_back(&mut self) {
        self.joint.host.release(self.file.ed2k, std::mem::take(&mut self.outstanding));
    }
}

// Also when the session stops in the middle of it: eD2K sources are then asked for its blocks.
impl Drop for Stream {
    fn drop(&mut self) {
        self.give_back();
        self.rank = u32::MAX;
        self.count_receiving();
    }
}

impl Joint {
    fn is_running(&self, file: &JointFile) -> bool {
        self.enabled.load(Ordering::Relaxed) && lock(&self.files).contains_key(&file.ed2k)
    }
}
