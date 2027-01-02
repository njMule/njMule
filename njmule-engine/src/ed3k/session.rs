// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The running `ed3k` node of the engine: it joins the network, publishes and serves the shared files, looks for files,
//! and helps the running downloads. Its state is in `Config/ed3k/`.

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use prost::Message;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::api::ed2k_link::FileLink;
use crate::api::search_result::SearchResult;
use crate::ed3k::bootstrap;
use crate::ed3k::dht::{Dht, Operation, REFRESH, unix_now};
use crate::ed3k::download::{self, Joint};
use crate::ed3k::exchange::Exchange;
use crate::ed3k::host::{Host, News};
use crate::ed3k::identity::{NODE_KEY_FILE, NodeId, NodeKey, parse_ed2k_user_hash_hint};
use crate::ed3k::index::IndexNodes;
use crate::ed3k::kad::{Ed3kRoutingTable, KAD_DAT_FILE};
use crate::ed3k::limit::Limit;
use crate::ed3k::links::{Ed3kFileLink, Ed3kNodeLink, Ed3kNodesLink};
use crate::ed3k::lock;
use crate::ed3k::nat::NatClass;
use crate::ed3k::node::{Node, NodeSettings, Peer, Service};
use crate::ed3k::obfs::NetworkId;
use crate::ed3k::pairs::Pairs;
use crate::ed3k::publish::{ENOUGH_CONTACTS, Publisher};
use crate::ed3k::punch::Punching;
use crate::ed3k::reach::Reach;
use crate::ed3k::relay::Relays;
use crate::ed3k::search;
use crate::ed3k::shares::Shares;
use crate::ed3k::socket::{Blocked, Probe};
use crate::ed3k::tls::Expected;
use crate::ed3k::transfer::download_cap_for_upload_limit;
use crate::ed3k::upload::{self, Uploads, slots_for};
use crate::ed3k::wire::{
    ErrorCode, FileRequest, Frame, KadKind, KadRequest, Punch, ReachTest, Relay, SlotOffer, caps, frame_type,
};
use crate::net::shared_port::GuestPort;
use crate::net::udp_route::UdpRoute;
use crate::search::search_expr::SearchExpr;
use crate::util::instants;

/// Where the node keeps its state, under the configuration directory.
pub const ED3K_SUBDIR: &str = "ed3k";

const TICK: Duration = Duration::from_secs(5);
const SAVE_EVERY: Duration = Duration::from_secs(10 * 60);
const SHARES_EVERY: Duration = Duration::from_secs(60);
const JOIN_AGAIN: Duration = Duration::from_secs(5 * 60);
const JOIN_MOST: Duration = Duration::from_secs(6 * 60 * 60);
const LISTS_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_SAVED_CONTACTS: usize = 200;
const SEARCH_RESULTS_WAIT: Duration = Duration::from_secs(45);
// Time for the first reach tests, before relays are taken without their word.
const RELAY_PATIENCE: Duration = Duration::from_secs(60);
// eD2K takes a moment to leave a port.
const OWN_PORT_TRIES: u32 = 20;
const OWN_PORT_PAUSE: Duration = Duration::from_millis(100);

/// Gets the file at an HTTPS address: a node list.
pub type Fetch = Arc<dyn Fn(String) -> BoxFuture<'static, io::Result<Vec<u8>>> + Send + Sync>;

/// What a session is started with.
pub struct Start {
    /// The configuration directory of the engine.
    pub config: PathBuf,
    /// Where to listen, one address per family at most. Port 0 takes any.
    pub binds: Vec<SocketAddr>,
    pub net: NetworkId,
    /// Keeps records for the network. Only for a network of our own: a router must keep those of every kind, and we
    /// know some of them only.
    pub router: bool,
    /// Other nodes reach us for sure: no test is needed.
    pub declared_open: bool,
    /// Contacts needed before files are published.
    pub enough_contacts: usize,
    /// How long it may take to learn whether others reach us before we take relays anyway.
    pub relay_patience: Duration,
    pub host: Host,
    /// Hosts that are left alone, as the IP filter says.
    pub blocked: Blocked,
    /// How node lists are fetched, if they may be.
    pub fetch: Option<Fetch>,
    /// How the datagrams of a port of its own travel at first: held while a proxy is asked to relay them.
    pub route: UdpRoute,
}

impl Start {
    /// A session on the public network.
    pub fn public(config: &Path, binds: Vec<SocketAddr>, host: Host, blocked: Blocked, fetch: Option<Fetch>) -> Self {
        Self {
            config: config.to_owned(),
            binds,
            net: NetworkId::PUBLIC,
            router: false,
            declared_open: false,
            enough_contacts: ENOUGH_CONTACTS,
            relay_patience: RELAY_PATIENCE,
            host,
            blocked,
            fetch,
            route: UdpRoute::Direct,
        }
    }
}

/// What may change while a session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub joint_downloads: bool,
    /// KiB/s, 0 for no limit.
    pub max_upload_kibps: u32,
    pub max_download_kibps: u32,
    /// Whether eD2K uploads or downloads too, and so gets its part of a limit.
    pub ed2k_uploads: bool,
    pub ed2k_downloads: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            joint_downloads: true,
            max_upload_kibps: 0,
            max_download_kibps: 0,
            ed2k_uploads: false,
            ed2k_downloads: false,
        }
    }
}

/// How the `ed3k` node stands, as `GET /api/v1/ed3k` tells it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ed3kStatus {
    pub enabled: bool,
    pub running: bool,
    pub node_id: String,
    pub udp_port: u16,
    /// Whether that port is the one of eD2K and Kad.
    pub shares_udp_port: bool,
    pub contacts: usize,
    pub connections: usize,
    pub v4_nat: String,
    pub v6_nat: String,
    /// Relays others reach us through, and nodes that are reached through us.
    pub relays: usize,
    pub relayed_nodes: usize,
    /// The index node in use, as `<node ID>@<address>:<port>`.
    pub index_node: Option<String>,
    pub joint_downloads: bool,
    /// Whether our eD2K user hash tells other clients that we speak `ed3k`.
    pub derived_user_hash: bool,
    pub shared_files: usize,
    pub files_to_hash: usize,
    /// Records that other nodes hold for us: sources, keywords and eD2K hashes, and all there are.
    pub published_items: usize,
    pub items_to_publish: usize,
    pub upload_slots: usize,
    pub waiting_downloaders: usize,
    pub joint_files: usize,
    pub sources: usize,
    pub receiving_from: usize,
    /// File bytes, and bytes of the UDP port.
    pub downloaded: u64,
    pub uploaded: u64,
    pub wire_sent: u64,
    pub wire_received: u64,
}

impl Ed3kStatus {
    /// The status while no node runs.
    pub fn stopped(enabled: bool, ed2k_user_hash: &[u8; 16], joint_downloads: bool) -> Self {
        Self {
            enabled,
            v4_nat: nat_name(NatClass::Unknown).to_owned(),
            v6_nat: nat_name(NatClass::Unknown).to_owned(),
            joint_downloads,
            derived_user_hash: parse_ed2k_user_hash_hint(ed2k_user_hash).is_some(),
            ..Self::default()
        }
    }
}

fn nat_name(class: NatClass) -> &'static str {
    match class {
        NatClass::Unknown => "unknown",
        NatClass::Open => "open",
        NatClass::Cone => "cone",
        NatClass::Symmetric => "symmetric",
    }
}

struct Core {
    directory: PathBuf,
    node: Arc<Node>,
    dht: Arc<Dht>,
    reach: Reach,
    relays: Arc<Relays>,
    index: Arc<IndexNodes>,
    punching: Arc<Punching>,
    shares: Arc<Shares>,
    uploads: Arc<Uploads>,
    joint: Arc<Joint>,
    pairs: Arc<Pairs>,
    publisher: Arc<Publisher>,
    host: Host,
    fetch: Option<Fetch>,
    upload_limit: Arc<Limit>,
    download_limit: Arc<Limit>,
    limits: Mutex<Limits>,
    disk_load: Arc<std::sync::atomic::AtomicU32>,
}

impl Service for Core {
    fn capabilities(&self, _ipv6: bool) -> u64 {
        let open = [false, true].into_iter().any(|ipv6| self.node.nat_class(ipv6).is_open());
        let router = if self.dht.is_router() && open { caps::ROUTER } else { 0 };
        let relay = if self.relays.is_offered() { caps::RELAY } else { 0 };
        caps::ED2K | router | relay
    }

    fn greeted(&self, peer: &Arc<Peer>) {
        self.dht.greeted(peer);
    }

    fn serve(self: Arc<Self>, frame: Frame, exchange: Exchange) -> BoxFuture<'static, ()> {
        Box::pin(async move {
            let peer = exchange.peer().clone();
            let body = frame.body.as_slice();
            match frame.frame_type {
                frame_type::KAD_REQUEST => {
                    let answer = KadRequest::decode(body)
                        .map_err(|_| ErrorCode::Malformed)
                        .and_then(|request| self.dht.answer(&peer, &request));
                    match answer {
                        Ok(answer) => exchange.answer(frame_type::KAD_ANSWER, &answer).await,
                        Err(code) => exchange.refuse(code, 0).await,
                    }
                }
                frame_type::FILE_REQUEST => match FileRequest::decode(body) {
                    Ok(request) => self.uploads.clone().serve(peer, request, exchange).await,
                    Err(_) => exchange.refuse(ErrorCode::Malformed, 0).await,
                },
                frame_type::SLOT_OFFER => match SlotOffer::decode(body) {
                    Ok(offer) => self.joint.clone().offered(peer, offer, exchange).await,
                    Err(_) => exchange.refuse(ErrorCode::Malformed, 0).await,
                },
                frame_type::REACH_TEST => {
                    let test = ReachTest::decode(body).map_err(|_| ErrorCode::Malformed);
                    let answer = match test {
                        Ok(test) => self.reach.answer(&peer, &test).await,
                        Err(code) => Err(code),
                    };
                    match answer {
                        Ok(answer) => exchange.answer(frame_type::REACH_TEST, &answer).await,
                        Err(code) => exchange.refuse(code, if code == ErrorCode::Busy { 60 } else { 0 }).await,
                    }
                }
                frame_type::RELAY => {
                    let answer = Relay::decode(body)
                        .map_err(|_| (ErrorCode::Malformed, 0))
                        .and_then(|request| self.relays.answer(&peer, &request));
                    match answer {
                        Ok(answer) => exchange.answer(frame_type::RELAY, &answer).await,
                        Err((code, wait)) => exchange.refuse(code, wait).await,
                    }
                }
                frame_type::PUNCH => {
                    let answer = match Punch::decode(body) {
                        // Only a relay tells which endpoint it saw.
                        Ok(punch) if punch.seen == 0 => self.relays.forward(&peer, &punch).await,
                        Ok(punch) => self.punching.answer(&peer, &punch),
                        Err(_) => Err((ErrorCode::Malformed, 0)),
                    };
                    match answer {
                        Ok(answer) => exchange.answer(frame_type::PUNCH, &answer).await,
                        Err((code, wait)) => exchange.refuse(code, wait).await,
                    }
                }
                _ => exchange.refuse(ErrorCode::Unsupported, 0).await,
            }
        })
    }

    fn probed(&self, probe: Probe) {
        self.punching.probed(&probe);
        self.reach.probed(probe);
    }
}

/// The running node; it stops when dropped.
pub struct Ed3kSession {
    handle: Handle,
    tasks: JoinSet<()>,
}

/// A way to the running node for the parts of the engine.
#[derive(Clone)]
pub struct Handle {
    core: Arc<Core>,
    news: mpsc::UnboundedSender<News>,
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Handle({})", self.core.node.id())
    }
}

impl std::ops::Deref for Ed3kSession {
    type Target = Handle;

    fn deref(&self) -> &Handle {
        &self.handle
    }
}

impl Ed3kSession {
    /// Opens the port and joins the network in the background.
    pub fn start(start: Start, limits: Limits, disk_load: u32) -> io::Result<Self> {
        let directory = start.config.join(ED3K_SUBDIR);
        let key = NodeKey::load_or_create(&directory.join(NODE_KEY_FILE))?;
        let settings = NodeSettings {
            net: start.net,
            agent: concat!("njMule ", env!("NJMULE_VERSION")).to_owned(),
            binds: start.binds,
            declared_open: start.declared_open,
        };
        let node = Node::open(key, settings, &start.blocked)?;
        node.set_route(start.route);
        let index = Arc::new(IndexNodes::new(node.clone()));
        let dht = Arc::new(Dht::new(node.clone(), index.clone(), start.router));
        let relays = Arc::new(Relays::new(node.clone(), dht.clone(), start.relay_patience));
        let punching = Arc::new(Punching::new(node.clone(), relays.clone()));
        let shares = Arc::new(Shares::open(&directory));
        let pairs = Arc::new(Pairs::open(&directory));
        let (upload_limit, download_limit) = (Arc::new(Limit::default()), Arc::new(Limit::default()));
        let core = Arc::new(Core {
            reach: Reach::new(node.clone(), dht.clone()),
            uploads: Arc::new(Uploads::new(shares.clone(), upload_limit.clone(), node.is_named_network())),
            joint: Arc::new(Joint::new(
                node.clone(),
                dht.clone(),
                punching.clone(),
                start.host.clone(),
                download_limit.clone(),
                pairs.clone(),
                limits.joint_downloads,
            )),
            publisher: Arc::new(Publisher::new(
                node.clone(),
                dht.clone(),
                (relays.clone(), index.clone()),
                shares.clone(),
                start.enough_contacts,
                &directory,
            )),
            directory,
            node: node.clone(),
            dht,
            relays,
            index,
            punching,
            shares,
            pairs,
            host: start.host,
            fetch: start.fetch,
            upload_limit,
            download_limit,
            limits: Mutex::new(limits),
            disk_load: Arc::new(disk_load.into()),
        });
        node.serve(core.clone());
        let (news, told) = mpsc::unbounded_channel();
        let mut tasks = JoinSet::new();
        let load = core.disk_load.clone();
        let percent: Arc<dyn Fn() -> u32 + Send + Sync> = Arc::new(move || load.load(Ordering::Relaxed));
        tasks.spawn(core.shares.clone().hash_waiting(percent));
        tasks.spawn(core.relays.clone().run());
        tasks.spawn(core.index.clone().run());
        tasks.spawn(core.publisher.clone().run());
        tasks.spawn(core.publisher.clone().run_at_index());
        tasks.spawn(core.joint.clone().run());
        tasks.spawn(core.clone().follow(told));
        tasks.spawn(core.clone().stay_joined());
        tasks.spawn(core.clone().keep_up());
        let handle = Handle { core, news };
        handle.set_limits(limits);
        Ok(Self { handle, tasks })
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Leaves the network and keeps the state for the next start.
    pub async fn shutdown(mut self) {
        let core = self.handle.core.clone();
        core.shares.stop();
        self.tasks.shutdown().await;
        core.save();
        core.node.close().await;
    }
}

impl Handle {
    pub fn node_id(&self) -> NodeId {
        self.core.node.id()
    }

    /// The address listened on, of the first family there is.
    pub fn local_addr(&self) -> Option<SocketAddr> {
        self.core.node.local_addr(false).or_else(|| self.core.node.local_addr(true))
    }

    /// What puts a port of its own on a route, for a keeper of the route.
    pub fn router(&self) -> impl Fn(UdpRoute) + Send + Sync + 'static {
        let node = Arc::downgrade(&self.core.node);
        move |route| {
            if let Some(node) = node.upgrade() {
                node.set_route(route);
            }
        }
    }

    /// Whether the node listens at `port` by itself.
    pub fn owns_port(&self, port: u16) -> bool {
        !self.core.node.is_guest() && self.core.node.port() == Some(port)
    }

    pub fn is_guest(&self) -> bool {
        self.core.node.is_guest()
    }

    /// Publishes and searches at the first index node of these `ed3k:node` links that answers, besides Kad.
    pub fn set_index_nodes(&self, links: Vec<String>) {
        self.core.index.set(links);
    }

    pub fn has_port(&self) -> bool {
        self.core.node.port().is_some()
    }

    /// Uses the port of eD2K and Kad, whose number is the one others look for us at (§14.1).
    pub fn share_port(&self, port: GuestPort) {
        self.core.node.share(port);
    }

    /// Gives its port up, until it gets one again.
    pub async fn let_port_go(&self) {
        self.core.node.let_go().await;
    }

    /// Gives up the port of eD2K and Kad for its own one of the same number once that is free, else for any.
    pub async fn leave_shared_port(&self, port: u16) {
        let node = &self.core.node;
        node.let_go().await;
        for _ in 0..OWN_PORT_TRIES {
            if node.port().is_some() || node.listen_at(port).is_ok() {
                return;
            }
            tokio::time::sleep(OWN_PORT_PAUSE).await;
        }
        if node.port().is_none()
            && let Err(e) = node.listen_at(0)
        {
            tracing::warn!("No UDP port for ed3k: {e}");
        }
    }

    /// Tells the node what happens in the engine.
    pub fn tell(&self, news: News) {
        let _ = self.news.send(news);
    }

    pub fn set_disk_load(&self, percent: u32) {
        self.core.disk_load.store(percent, Ordering::Relaxed);
    }

    /// Applies limits. One shared with a busy eD2K side is halved: each side is counted in the other's budget.
    pub fn set_limits(&self, limits: Limits) {
        *lock(&self.core.limits) = limits;
        self.core.joint.set_enabled(limits.joint_downloads);
        let bytes = |kibps: u32, shared: bool| {
            let bytes = u64::from(kibps).saturating_mul(1024);
            if shared { bytes / 2 } else { bytes }
        };
        self.core.upload_limit.set(bytes(limits.max_upload_kibps, limits.ed2k_uploads));
        self.core.uploads.set_slots(slots_for(limits.max_upload_kibps));
        // Who gives little gets little, whatever the download limit.
        let ratio = download_cap_for_upload_limit(limits.max_upload_kibps);
        let most = match (limits.max_download_kibps, ratio) {
            (0, Some(cap)) => cap,
            (limit, Some(cap)) => limit.min(cap),
            (limit, None) => limit,
        };
        self.core.download_limit.set(bytes(most, limits.ed2k_downloads));
    }

    /// File bytes uploaded and downloaded since this was last asked, for the budgets shared with eD2K.
    pub fn take_moved(&self) -> (u64, u64) {
        (self.core.upload_limit.take_uncounted(), self.core.download_limit.take_uncounted())
    }

    /// Whether the client whose eD2K user hash this is trades with us over `ed3k`, and so needs no eD2K connection.
    pub fn trades_with(&self, user_hash: &[u8; 16]) -> bool {
        parse_ed2k_user_hash_hint(user_hash)
            .is_some_and(|obf_id| self.core.joint.knows(&obf_id) || self.core.uploads.knows(&obf_id))
    }

    /// Joins the network through what the user gave: an `ed3k:nodes` source of lists, an `ed3k:node` link, or
    /// `<node ID>@<address>:<port>` entries. How many nodes, or sources, there were.
    pub fn import_nodes(&self, input: &str) -> Result<usize, String> {
        let input = input.trim();
        if input.is_empty() {
            return Err("no node given".to_owned());
        }
        if let Some(source) = Ed3kNodesLink::parse(input) {
            bootstrap::add_source(&self.core.directory, &source).map_err(|e| e.to_string())?;
            let core = self.core.clone();
            tokio::spawn(async move { core.fetch_lists(vec![source]).await });
            return Ok(1);
        }
        let mut nodes = Vec::new();
        for entry in input.split(|c: char| c.is_whitespace() || c == ',').filter(|entry| !entry.is_empty()) {
            if let Some(link) = Ed3kNodeLink::parse(entry) {
                nodes.extend(link.endpoints.iter().map(|endpoint| (link.id, *endpoint)));
                continue;
            }
            let node = entry
                .split_once('@')
                .and_then(|(id, endpoint)| Some((NodeId::parse_hex(id)?, endpoint.parse::<SocketAddr>().ok()?)));
            nodes.push(node.ok_or_else(|| format!("not an ed3k node: {entry}"))?);
        }
        if let Some((_, refused)) = nodes.iter().find(|(_, address)| !self.core.node.is_acceptable(*address)) {
            return Err(format!("not an address of a public node: {refused}"));
        }
        let count = nodes.len();
        let core = self.core.clone();
        tokio::spawn(async move { core.dht.join(expected(nodes)).await });
        Ok(count)
    }

    /// The eD2K link of an `ed3k:file` link, whose file it names by both hashes; asked of its sources when the link
    /// does not tell.
    pub async fn resolve(&self, link: &Ed3kFileLink) -> Result<FileLink, String> {
        let (ed2k, name) = match (link.ed2k, &link.name) {
            (Some(ed2k), Some(name)) => (ed2k, name.clone()),
            _ => {
                let known = self.core.joint.identify(link.root, link.size).await;
                let (ed2k, name) = known.ok_or("no source on the ed3k network tells its eD2K hash")?;
                (link.ed2k.unwrap_or(ed2k), link.name.clone().unwrap_or(name))
            }
        };
        self.core.pairs.claim(ed2k, link.size, link.root);
        FileLink::new(name, link.size, ed2k, None, Vec::new(), Vec::new(), Vec::new()).map_err(|e| e.to_string())
    }

    pub fn status(&self, ed2k_user_hash: &[u8; 16]) -> Ed3kStatus {
        let core = &self.core;
        let (shared_files, files_to_hash) = core.shares.counts();
        let upload::Counts { slots, waiting } = core.uploads.counts();
        let download::Counts { files, sources, receiving, .. } = core.joint.counts();
        let (published, items) = core.publisher.counts();
        let counters = core.node.counters();
        Ed3kStatus {
            running: true,
            node_id: core.node.id().to_hex(),
            udp_port: core.node.port().unwrap_or(0),
            shares_udp_port: core.node.is_guest(),
            contacts: core.dht.contacts(),
            connections: core.node.peers().len(),
            v4_nat: nat_name(core.node.nat_class(false)).to_owned(),
            v6_nat: nat_name(core.node.nat_class(true)).to_owned(),
            relays: core.relays.ours().len(),
            relayed_nodes: core.relays.leaves(),
            index_node: core.index.current().map(|peer| format!("{}@{}", peer.id.to_hex(), peer.address)),
            shared_files,
            files_to_hash,
            published_items: published,
            items_to_publish: items.saturating_sub(published),
            upload_slots: slots,
            waiting_downloaders: waiting,
            joint_files: files,
            sources,
            receiving_from: receiving,
            downloaded: core.download_limit.total(),
            uploaded: core.upload_limit.total(),
            wire_sent: counters.sent.load(Ordering::Relaxed),
            wire_received: counters.received.load(Ordering::Relaxed),
            ..Ed3kStatus::stopped(true, ed2k_user_hash, lock(&core.limits).joint_downloads)
        }
    }
}

fn expected(nodes: Vec<(NodeId, SocketAddr)>) -> Vec<(Expected, SocketAddr)> {
    nodes.into_iter().map(|(id, address)| (Expected::Node(id), address)).collect()
}

impl Core {
    fn save(&self) {
        let file = self.directory.join(KAD_DAT_FILE);
        // An emptied table would lose the contacts of the last run.
        if self.dht.contacts() > 0
            && let Err(e) = self.dht.save(&file)
        {
            tracing::warn!("Cannot save {}: {e}", file.display());
        }
        self.publisher.save();
        self.shares.save();
    }

    // What the engine tells.
    async fn follow(self: Arc<Self>, mut news: mpsc::UnboundedReceiver<News>) {
        self.shares.set(self.host.shares().await);
        let mut again = tokio::time::interval(SHARES_EVERY);
        loop {
            let told = tokio::select! {
                told = news.recv() => match told {
                    Some(told) => told,
                    None => return,
                },
                _ = again.tick() => News::SharesChanged,
            };
            match told {
                News::SharesChanged => self.shares.set(self.host.shares().await),
                News::PartChecked { file, part, passed } => self.joint.part_checked(&file, part, passed),
                News::Search { search, expression } => {
                    let core = self.clone();
                    tokio::spawn(async move {
                        let found = tokio::time::timeout(SEARCH_RESULTS_WAIT, core.search(&expression)).await;
                        // Nothing found is told too: the engine waits for it.
                        core.host.found(search, found.unwrap_or_default());
                    });
                }
            }
        }
    }

    async fn search(&self, expression: &SearchExpr) -> Vec<SearchResult> {
        let Some((target, query)) = search::query(expression) else {
            return Vec::new();
        };
        let outcomes = self.dht.lookup(target, Operation::Search(KadKind::Keyword, query), &[]).await;
        let files = search::files(&outcomes, &target, expression);
        for file in &files {
            self.pairs.claim(file.ed2k, file.info.size, file.root);
        }
        files.iter().map(search::result).collect()
    }

    // The first contact, and another one whenever the table runs empty (`extensions/bootstrap.md` §1, §4.1).
    async fn stay_joined(self: Arc<Self>) {
        let saved = Ed3kRoutingTable::load_kad_dat(&self.directory.join(KAD_DAT_FILE)).unwrap_or_default();
        let mut candidates: Vec<(NodeId, SocketAddr)> = saved.into_iter().take(MAX_SAVED_CONTACTS).collect();
        let mut fetched: Option<Instant> = None;
        let mut wait = JOIN_AGAIN;
        loop {
            self.dht.join(expected(std::mem::take(&mut candidates))).await;
            let due = fetched.is_none_or(|at| at.elapsed() >= LISTS_EVERY);
            if self.dht.contacts() < ENOUGH_CONTACTS && due && self.fetch.is_some() {
                fetched = Some(Instant::now());
                self.fetch_lists(bootstrap::sources(&self.directory)).await;
            }
            let until = instants::later(Instant::now(), wait);
            while Instant::now() < until || self.dht.contacts() > 0 {
                if self.dht.contacts() > 0 {
                    wait = JOIN_AGAIN;
                }
                tokio::time::sleep(TICK).await;
            }
            wait = wait.saturating_mul(2).min(JOIN_MOST);
            candidates = self.dht.take_dropped();
        }
    }

    async fn fetch_lists(&self, sources: Vec<Ed3kNodesLink>) {
        let Some(fetch) = &self.fetch else {
            return;
        };
        for source in sources {
            let data = match fetch(source.url.clone()).await {
                Ok(data) => data,
                Err(e) => {
                    tracing::info!("No ed3k node list from {}: {e}", source.url);
                    continue;
                }
            };
            match bootstrap::read_list(&data, &source.public_key, self.node.net(), unix_now()) {
                Ok(nodes) => {
                    let nodes = bootstrap::sample(&self.node, nodes);
                    let (count, reached) = (nodes.len(), self.dht.join(expected(nodes)).await);
                    tracing::info!("Reached {reached} of {count} ed3k nodes listed by {}", source.url);
                }
                Err(why) => tracing::info!("{why}: {}", source.url),
            }
        }
    }

    // Nodes among the eD2K sources, as their user hashes say, while we know few others.
    async fn meet_ed2k_clients(&self) {
        if self.dht.contacts() >= ENOUGH_CONTACTS {
            return;
        }
        let hinted: Vec<(Expected, SocketAddr)> = self
            .host
            .wanted()
            .await
            .into_iter()
            .flat_map(|wanted| wanted.hinted)
            .map(|(address, obf_id)| (Expected::Prefix(obf_id), address))
            .filter(|(expected, address)| {
                self.node.connected(expected).is_none() && !self.node.has_sent_to(address.ip())
            })
            .collect();
        self.dht.join(hinted).await;
    }

    async fn keep_up(self: Arc<Self>) {
        let (mut saved, mut refreshed, mut met) = (Instant::now(), Instant::now(), Instant::now());
        loop {
            tokio::time::sleep(TICK).await;
            self.uploads.fill();
            self.reach.run_due().await;
            if met.elapsed() >= JOIN_AGAIN {
                met = Instant::now();
                self.meet_ed2k_clients().await;
            }
            if refreshed.elapsed() >= REFRESH {
                refreshed = Instant::now();
                self.dht.refresh(REFRESH).await;
            }
            if saved.elapsed() >= SAVE_EVERY {
                saved = Instant::now();
                self.save();
            }
        }
    }
}
