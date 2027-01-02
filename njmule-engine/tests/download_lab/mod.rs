// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Download harness for integration tests: a manager on a loop of its own that
//! connects where it asks to, hands it the links, their hellos and packets, the disk work and a tick every 100 ms, on a
//! clock the tests move. The server is a stand-in that records what it is asked.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::api::download_info::{DownloadInfo, SourceInfo};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::obfuscation_mode::ObfuscationMode;
use njmule_engine::download::download_manager::{
    Action, DownloadEvent, DownloadManager, Hooks, KadLink, LowIdSource, ServerLink, Settings,
};
use njmule_engine::download::download_session;
use njmule_engine::files::part_file_storage::DiskDone;
use njmule_engine::net::routes::Routes;
use njmule_engine::net::tcp_connection::TcpConnection;
use njmule_engine::net::tcp_connector::{self, Connection};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle, LinkId};
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::ed2k::source_exchange::BuddyOffer;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::{frame_limits, protocol};
use rand::SeedableRng;
use rand::rngs::StdRng;
use tokio::sync::{mpsc, oneshot};

pub const TICK: Duration = Duration::from_millis(100);
pub const WAIT: Duration = Duration::from_secs(20);
pub const PORT: u16 = 4662;

/// The IP filter the downloads see, the free space they need and the links of downloads deleted for receiving nothing.
#[derive(Default)]
pub struct Engine {
    pub blocked: Vec<u32>,
    pub keeps_links: bool,
    pub kept_links: Vec<String>,
    pub min_free: u64,
    /// Where finished files go; the lab's `incoming` directory when none.
    pub incoming: Option<std::path::PathBuf>,
    /// Our IPv6 address, which our hello gives.
    pub our_ipv6: Option<std::net::Ipv6Addr>,
    /// Whether Kad runs, the files it was asked the sources of, and our address where it finds us reachable.
    pub kad_running: bool,
    pub kad_asked: Vec<[u8; 16]>,
    pub kad_public_ip: u32,
    /// Whether the buddies of our sources take no more requests for now.
    pub kad_relays_full: bool,
    /// The client datagrams sent over Kad's port: where, what, and the user hash that obfuscates them.
    pub kad_sent: Vec<(SocketAddr, njmule_engine::protocol::packet::Packet, Option<[u8; 16]>)>,
    /// The firewalled sources Kad was asked to have call us, and for which file.
    pub kad_callbacks: Vec<(njmule_engine::download::download_manager::KadSource, [u8; 16])>,
}

/// Kad as a stand-in: it records the searches it is asked for, which find what the tests say.
struct Kad(Arc<Mutex<Engine>>);

impl KadLink for Kad {
    fn find_sources(&mut self, file: &[u8; 16], _size: u64) -> bool {
        self.0.lock().unwrap().kad_asked.push(*file);
        true
    }

    fn public_ip(&self) -> u32 {
        self.0.lock().unwrap().kad_public_ip
    }

    fn send_datagram(
        &mut self,
        to: SocketAddr,
        packet: &njmule_engine::protocol::packet::Packet,
        obfuscate_for: Option<[u8; 16]>,
    ) -> bool {
        let mut engine = self.0.lock().unwrap();
        if !engine.kad_relays_full {
            engine.kad_sent.push((to, packet.clone(), obfuscate_for));
        }
        !engine.kad_relays_full
    }

    fn request_callback(
        &mut self,
        source: &njmule_engine::download::download_manager::KadSource,
        file: &[u8; 16],
    ) -> bool {
        self.0.lock().unwrap().kad_callbacks.push((source.clone(), *file));
        true
    }
}

fn hooks(engine: &Arc<Mutex<Engine>>) -> Hooks {
    let filter = Arc::clone(engine);
    let keeper = Arc::clone(engine);
    Hooks {
        blocked: Box::new(move |ip| filter.lock().unwrap().blocked.contains(&ip)),
        keep_link: Box::new(move |link| {
            let mut engine = keeper.lock().unwrap();
            if engine.keeps_links {
                engine.kept_links.push(link.to_uri());
            }
            engine.keeps_links
        }),
    }
}

/// What the downloads asked of the server, and what it answers: sources only while connected, and a callback to any
/// LowID but the refused ones.
#[derive(Default)]
pub struct FakeServer {
    pub client_id: u32,
    pub server_ip: u32,
    pub connected: bool,
    pub asked: Vec<[u8; 16]>,
    pub callbacks: Vec<u32>,
    pub refused: Vec<u32>,
    /// Whether it helps two firewalled clients to meet, and those we asked to meet.
    pub introduces: bool,
    pub met: Vec<LowIdSource>,
}

struct Server(Arc<Mutex<FakeServer>>);

impl ServerLink for Server {
    fn client_id(&self) -> u32 {
        self.0.lock().unwrap().client_id
    }

    fn server_ip(&self) -> u32 {
        self.0.lock().unwrap().server_ip
    }

    fn ask_sources(&mut self, file: &[u8; 16], _size: u64) -> bool {
        let mut server = self.0.lock().unwrap();
        if server.connected {
            server.asked.push(*file);
        }
        server.connected
    }

    fn request_callback(&mut self, low_id: u32) -> bool {
        let mut server = self.0.lock().unwrap();
        server.callbacks.push(low_id);
        !server.refused.contains(&low_id)
    }

    fn meets_low_ids(&self) -> bool {
        self.0.lock().unwrap().introduces
    }

    fn meet(&mut self, source: &LowIdSource) -> bool {
        self.0.lock().unwrap().met.push(*source);
        true
    }
}

/// What the loop owns: the manager and what it works with.
pub struct Lab {
    pub manager: DownloadManager,
    pub ours: Hello,
    pub settings: Settings,
    pub events: Vec<DownloadEvent>,
    server: Server,
    kad: Kad,
    links: HashMap<LinkId, LinkHandle>,
    greeted: HashMap<LinkId, bool>,
    next_link: LinkId,
    link_events: mpsc::UnboundedSender<LinkEvent>,
    connected: mpsc::UnboundedSender<(SocketAddr, std::io::Result<Connection>)>,
    // Clients that connected to us and have not greeted yet, and those greeted that the downloads did not take.
    incoming: Vec<LinkId>,
    peers: HashMap<LinkId, Hello>,
    /// How each client that connected to us was taken: "adopted" by the downloads, or "refused".
    pub routed: Vec<String>,
    /// The offers to be our buddy that came with sources.
    pub offers: Vec<BuddyOffer>,
}

pub type Job = Box<dyn FnOnce(&mut Lab) + Send>;

impl Lab {
    /// Adds the download of `link`.
    pub fn add(&mut self, link: &FileLink) -> DownloadInfo {
        let ours = self.ours.clone();
        let info = self.manager.add(link, &self.settings, &ours).unwrap();
        self.after();
        info
    }

    /// The files the server was asked for the sources of, in order.
    pub fn server_asked(&self) -> Vec<[u8; 16]> {
        self.server.0.lock().unwrap().asked.clone()
    }

    pub fn tick(&mut self) {
        let ours = self.ours.clone();
        let running = self.kad.0.lock().unwrap().kad_running;
        let kad = if running { Some(&mut self.kad as &mut dyn KadLink) } else { None };
        self.manager.tick(&mut self.server, kad, &self.settings, &ours);
        self.after();
    }

    /// The files Kad was asked the sources of, in order.
    pub fn kad_asked(&self) -> Vec<[u8; 16]> {
        self.kad.0.lock().unwrap().kad_asked.clone()
    }

    /// A source answered a re-ask over Kad's port from `from`, as the network hands it over.
    pub fn reask_answered(&mut self, from: SocketAddr, packet: &njmule_engine::protocol::packet::Packet) {
        let ours = self.ours.clone();
        self.manager.reask_answered(from, packet, &ours);
        self.after();
    }

    /// The client datagrams sent over Kad's port so far.
    pub fn kad_sent(&self) -> Vec<(SocketAddr, njmule_engine::protocol::packet::Packet, Option<[u8; 16]>)> {
        self.kad.0.lock().unwrap().kad_sent.clone()
    }

    /// The firewalled sources Kad was asked to have call us so far, and for which file.
    pub fn kad_callbacks(&self) -> Vec<(njmule_engine::download::download_manager::KadSource, [u8; 16])> {
        self.kad.0.lock().unwrap().kad_callbacks.clone()
    }

    /// Kad found `sources` for `file`, as the network hands them over.
    pub fn kad_found(&mut self, file: &[u8; 16], sources: &[njmule_engine::download::download_manager::KadSource]) {
        let ours = self.ours.clone();
        let public_ip = self.kad.0.lock().unwrap().kad_public_ip;
        let settings = self.settings.clone();
        self.manager.found_on_kad(file, sources, public_ip, &settings, &ours);
        self.after();
    }

    // Acts on what the downloads asked, as the network does.
    fn after(&mut self) {
        for action in self.manager.take_actions() {
            match action {
                // A client connected to download from us is asked over the same connection.
                Action::Connect { address, .. } if self.peer_listening_at(address).is_some() => {
                    let id = self.peer_listening_at(address).unwrap();
                    let hello = self.peers.remove(&id).unwrap();
                    let handle = self.links[&id].clone();
                    let ours = self.ours.clone();
                    self.manager.connected_over(address, handle, hello, &ours);
                }
                Action::Connect { address, obfuscate_for } => {
                    let connected = self.connected.clone();
                    tokio::spawn(async move {
                        let mut random = StdRng::from_rng(&mut rand::rng());
                        let result = tcp_connector::connect_to_client(
                            address,
                            obfuscate_for,
                            download_session::HANDSHAKE_TIMEOUT,
                            &Routes::direct(),
                            &mut random,
                        )
                        .await;
                        let _ = connected.send((address, result));
                    });
                }
                Action::Resolve { file, hosts } => {
                    // Looked up here, as the names the tests give are the loopback's.
                    let found: Vec<SocketAddr> = hosts
                        .iter()
                        .filter_map(|host| {
                            std::net::ToSocketAddrs::to_socket_addrs(&(host.host.as_str(), host.port))
                                .ok()?
                                .find(SocketAddr::is_ipv4)
                        })
                        .collect();
                    let settings = self.settings.clone();
                    self.manager.resolved(&file, &found, &settings);
                }
                Action::BuddyOffered { offer, .. } => self.offers.push(offer),
            }
        }
        self.events.extend(self.manager.take_events());
    }

    fn connection(&mut self, address: SocketAddr, result: std::io::Result<Connection>) {
        let ours = self.ours.clone();
        match result {
            Ok(connection) => {
                let id = self.next_link;
                self.next_link += 1;
                let handle = peer_link::start(
                    id,
                    connection.into_tcp_connection(frame_limits::client_handshake),
                    self.link_events.clone(),
                );
                self.links.insert(id, handle.clone());
                self.manager.connected(address, Ok(handle), &ours);
            }
            Err(e) => self.manager.connected(address, Err(e.to_string()), &ours),
        }
        self.after();
    }

    fn peer_listening_at(&self, address: SocketAddr) -> Option<LinkId> {
        self.peers.iter().find_map(|(id, hello)| {
            let remote = self.links.get(id)?.remote();
            (SocketAddr::new(remote.ip(), hello.tcp_port) == address).then_some(*id)
        })
    }

    // A client connected to us: offered to the downloads once it greets us, as the engine does.
    fn accepted(&mut self, stream: tokio::net::TcpStream) {
        let remote = stream.peer_addr().unwrap();
        let local = stream.local_addr().ok().map(|address| address.ip());
        let (input, output) = stream.into_split();
        let connection = TcpConnection::over(input, output, remote, local, frame_limits::client_handshake);
        let id = self.next_link;
        self.next_link += 1;
        let handle = peer_link::start(id, connection, self.link_events.clone());
        self.links.insert(id, handle);
        self.incoming.push(id);
    }

    fn greeting(&mut self, link: LinkId, packet: &njmule_engine::protocol::packet::Packet) {
        self.incoming.retain(|id| *id != link);
        let (Ok(hello), Some(handle)) = (Hello::decode(packet), self.links.get(&link).cloned()) else {
            return;
        };
        let ours = self.ours.clone();
        handle.send(ours.to_peer_at(&handle.remote().ip()).encode(true).unwrap());
        self.greeted.insert(link, true);
        let server_ip = self.server.server_ip();
        let settings = self.settings.clone();
        let adopted = self.manager.adopt(&handle, &hello, server_ip, &settings, &ours);
        self.routed.push(if adopted { "adopted" } else { "refused" }.to_owned());
        if !adopted {
            self.peers.insert(link, hello);
        }
    }

    fn event(&mut self, event: LinkEvent) {
        let ours = self.ours.clone();
        match event {
            LinkEvent::Packet(link, packet)
                if self.incoming.contains(&link)
                    && (packet.protocol(), packet.opcode()) == (protocol::EDONKEY, client::HELLO) =>
            {
                self.greeting(link, &packet);
            }
            LinkEvent::Packet(link, packet) => {
                if !self.greeted.contains_key(&link)
                    && (packet.protocol(), packet.opcode()) == (protocol::EDONKEY, client::HELLOANSWER)
                {
                    self.greeted.insert(link, true);
                    if let Ok(hello) = Hello::decode(&packet) {
                        self.manager.greeted(link, hello, &ours);
                    }
                } else if self.manager.has_link(link) {
                    self.manager.received(link, &packet, &ours);
                }
            }
            LinkEvent::Closed(link, reason) => {
                self.links.remove(&link);
                self.incoming.retain(|id| *id != link);
                self.peers.remove(&link);
                self.greeted.remove(&link);
                self.manager.closed(link, reason.as_deref(), &ours);
            }
        }
        self.after();
    }

    fn disk(&mut self, done: DiskDone) {
        let ours = self.ours.clone();
        self.manager.disk_done(done, &ours);
        self.after();
    }
}

/// The downloads on their loop, and what the tests reach them through.
pub struct Downloads {
    pub dir: tempfile::TempDir,
    /// Where the downloads take connections of clients.
    pub port: u16,
    pub server: Arc<Mutex<FakeServer>>,
    pub engine: Arc<Mutex<Engine>>,
    offset: Arc<AtomicU64>,
    jobs: mpsc::UnboundedSender<Job>,
    serving: Option<tokio::task::JoinHandle<()>>,
    user_hash: [u8; 16],
    our_id: u32,
}

impl Downloads {
    /// The downloads of a client with `our_id` (an IP in the order the network gives it) with `settings`.
    pub fn start(user_hash: [u8; 16], our_id: u32, settings: Settings) -> Self {
        Self::start_with(user_hash, our_id, settings, Engine::default())
    }

    /// As [`start`](Self::start), with the IP filter and the keeping of links of `engine`.
    pub fn start_with(user_hash: [u8; 16], our_id: u32, settings: Settings, engine: Engine) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let server = Arc::new(Mutex::new(FakeServer { client_id: our_id, ..FakeServer::default() }));
        let engine = Arc::new(Mutex::new(engine));
        let offset = Arc::new(AtomicU64::new(0));
        let (jobs, serving, port) = open(dir.path(), user_hash, our_id, settings, &server, &engine, &offset);
        Self { dir, port, server, engine, offset, jobs, serving: Some(serving), user_hash, our_id }
    }

    /// Closes the downloads, which saves them, and opens them again from their files.
    pub async fn restart(&mut self) {
        let settings = self.run(|lab| lab.settings.clone()).await;
        // The loop closes the downloads once it has no job left to wait for.
        drop(std::mem::replace(&mut self.jobs, mpsc::unbounded_channel().0));
        if let Some(old) = self.serving.take() {
            old.await.unwrap();
        }
        let (jobs, serving, port) =
            open(self.dir.path(), self.user_hash, self.our_id, settings, &self.server, &self.engine, &self.offset);
        self.port = port;
        self.jobs = jobs;
        self.serving = Some(serving);
    }

    /// Default test settings: obfuscation supported, 100 sources per file, LAN sources filtered.
    pub fn settings() -> Settings {
        Settings {
            obfuscation: ObfuscationMode::Supported,
            max_sources_per_file: 100,
            listen_port: PORT,
            filter_lan: true,
            clean_up_new_names: false,
            name_cleanups: String::new(),
            auto_delete_days: 0,
            comment_filter: "spam|fake".to_owned(),
            max_download_kibps: 0,
            preview_first: false,
        }
    }

    /// Moves the downloads' clock on by `by`.
    pub fn advance(&self, by: Duration) {
        self.offset.fetch_add(u64::try_from(by.as_millis()).unwrap(), Ordering::Relaxed);
    }

    pub async fn run<T: Send + 'static>(&self, work: impl FnOnce(&mut Lab) -> T + Send + 'static) -> T {
        let (answer, answered) = oneshot::channel();
        let job: Job = Box::new(move |lab| {
            let _ = answer.send(work(lab));
        });
        self.jobs.send(job).ok().unwrap();
        answered.await.unwrap()
    }

    pub async fn add(&self, link: FileLink) -> DownloadInfo {
        self.run(move |lab| lab.add(&link)).await
    }

    pub async fn sources(&self) -> Vec<SourceInfo> {
        self.run(|lab| lab.manager.sources()).await
    }

    /// Waits until `condition` holds of the downloads.
    pub async fn wait_for(&self, what: &str, condition: impl Fn(&mut Lab) -> bool + Send + Sync + Copy + 'static) {
        let deadline = Instant::now() + WAIT;
        while !self.run(condition).await {
            assert!(Instant::now() < deadline, "waited in vain for {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

// A manager on the files of `dir`, on a loop of its own.
fn open(
    dir: &std::path::Path,
    user_hash: [u8; 16],
    our_id: u32,
    settings: Settings,
    server: &Arc<Mutex<FakeServer>>,
    engine: &Arc<Mutex<Engine>>,
    offset: &Arc<AtomicU64>,
) -> (mpsc::UnboundedSender<Job>, tokio::task::JoinHandle<()>, u16) {
    let base = Instant::now();
    let ticks = Arc::clone(offset);
    let clock = Box::new(move || base + Duration::from_millis(ticks.load(Ordering::Relaxed)));
    let (disk_in, disk) = mpsc::unbounded_channel();
    let room = Arc::clone(engine);
    let min_free = Box::new(move || room.lock().unwrap().min_free);
    let incoming = engine.lock().unwrap().incoming.clone().unwrap_or_else(|| dir.join("incoming"));
    let our_ipv6 = engine.lock().unwrap().our_ipv6;
    let manager = DownloadManager::open(&dir.join("temp"), &incoming, min_free, disk_in, clock, hooks(engine)).unwrap();
    let ours = Ours { nick: "test", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 };
    let (link_events, links) = mpsc::unbounded_channel();
    let (connected_in, connected) = mpsc::unbounded_channel();
    let (jobs_in, jobs) = mpsc::unbounded_channel();
    let lab = Lab {
        manager,
        ours: match our_ipv6 {
            Some(address) => Hello::of(user_hash, our_id, settings.listen_port, &ours, 0, 0).with_ipv6(&address),
            None => Hello::of(user_hash, our_id, settings.listen_port, &ours, 0, 0),
        },
        settings,
        events: Vec::new(),
        server: Server(Arc::clone(server)),
        kad: Kad(Arc::clone(engine)),
        links: HashMap::new(),
        greeted: HashMap::new(),
        next_link: 1,
        link_events,
        connected: connected_in,
        incoming: Vec::new(),
        peers: HashMap::new(),
        routed: Vec::new(),
        offers: Vec::new(),
    };
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    (jobs_in, tokio::spawn(serve(lab, jobs, links, connected, disk, listener)), port)
}

async fn serve(
    mut lab: Lab,
    mut jobs: mpsc::UnboundedReceiver<Job>,
    mut links: mpsc::UnboundedReceiver<LinkEvent>,
    mut connected: mpsc::UnboundedReceiver<(SocketAddr, std::io::Result<Connection>)>,
    mut disk: mpsc::UnboundedReceiver<DiskDone>,
    listener: tokio::net::TcpListener,
) {
    let mut every = tokio::time::interval(TICK);
    loop {
        tokio::select! {
            Ok((stream, _)) = listener.accept() => lab.accepted(stream),
            Some(event) = links.recv() => lab.event(event),
            Some((address, result)) = connected.recv() => lab.connection(address, result),
            Some(done) = disk.recv() => lab.disk(done),
            _ = every.tick() => lab.tick(),
            job = jobs.recv() => match job {
                // What the job had the downloads ask for is done, and what they told is kept.
                Some(job) => {
                    job(&mut lab);
                    lab.after();
                }
                None => {
                    let ours = lab.ours.clone();
                    lab.manager.close(&ours);
                    return;
                }
            },
        }
    }
}
