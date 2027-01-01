// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Two whole engines, both with a low ID: the one that shares a file is reached by the other only with the help of the
//! server they are on, over each way a server has to introduce two clients, or of another server it is on.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::api::download_info::DownloadStatus;
use njmule_engine::api::ed2k_link::{self, FileLink};
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::bind_interface;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::hash::file_hasher;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter};
use njmule_engine::peer::server_nat::KEEPALIVE;
use njmule_engine::protocol::crypt::datagram_obfuscation;
use njmule_engine::protocol::ed2k::client_messages::FileStatus;
use njmule_engine::protocol::ed2k::hello::{self, Hello, Ours};
use njmule_engine::protocol::ed2k::server_datagrams::{self, Status};
use njmule_engine::protocol::ed2k::server_messages::{
    self, FoundSources, Login, Source, TCP_LOWID_HOLEPUNCH, TCP_NAT_CALLBACK, TCP_NAT_PR_V4, TCP_NAT_WAKE,
    TCP_NATT_EXTENSION,
};
use njmule_engine::protocol::ed2k::server_nat_messages::{
    HolePunchInfo, HolePunchRequest, HolePunchRole, NatCallbackRequest, NatCallbackRequested, NatWake, PrNatMessage,
    ServerNattKeepAlive,
};
use njmule_engine::protocol::ed2k::source_exchange as exchange;
use njmule_engine::protocol::io::{PacketWriter, StringEncoding};
use njmule_engine::protocol::packet::opcodes::{extended, server, server_udp};
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol, udp_framing};
use njmule_engine::protocol::tag::tag_codec::write_ed2k_list;
use njmule_engine::protocol::tag::{Ed2kTagFormat, Tag, TagName, server_tag};
use njmule_engine::server::server_list::Address;
use njmule_engine::util::ipv4;
use tempfile::TempDir;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::scripted_server::ScriptedServer;
use crate::scripted_source::Link;

const NAME: &str = "behind two routers.bin";
const WAIT: Duration = Duration::from_secs(60);
const TOKEN: [u8; 16] = [0x7E; 16];
const KEY: u32 = 0x2468_ACE1;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_from_a_client_with_a_low_id_by_the_servers_hole_punching() {
    for (flags, token) in [(0, false), (TCP_NATT_EXTENSION, true)] {
        let Some(mut test) = BothFirewalled::on(TCP_LOWID_HOLEPUNCH | flags, token).await else {
            return;
        };
        test.given_one_shares_a_file().await;

        test.when_the_other_downloads_it().await;

        test.then_it_has_the_file().await;
        test.then_the_server_introduced_them_by("0x60");
        test.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_from_a_client_with_a_low_id_by_the_servers_registry() {
    for flags in [TCP_NAT_PR_V4, TCP_NAT_PR_V4 | TCP_NAT_WAKE] {
        let Some(mut test) = BothFirewalled::on(flags, false).await else {
            return;
        };
        test.given_one_shares_a_file().await;

        test.when_the_other_downloads_it().await;

        test.then_it_has_the_file().await;
        test.then_the_server_introduced_them_by("SYNC2");
        test.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_from_a_client_with_a_low_id_by_the_servers_callbacks() {
    let Some(mut test) = BothFirewalled::on(TCP_NAT_CALLBACK, false).await else {
        return;
    };
    test.given_one_shares_a_file().await;

    test.when_the_other_downloads_it().await;

    test.then_it_has_the_file().await;
    test.then_the_server_introduced_them_by("0xA6");
    test.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_from_a_client_with_a_low_id_on_another_server_that_a_third_client_tells_of() {
    let Some(mut test) = BothFirewalled::apart().await else {
        return;
    };
    test.given_one_shares_a_file().await;
    test.given_a_third_client_tells_of_it().await;

    test.when_the_other_downloads_it().await;

    test.then_it_has_the_file().await;
    test.then_the_server_introduced_them_by("0xA6 from elsewhere");
    test.stop().await;
}

/// The engines, the one that shares first, and its server, the other's too unless that is on one of its own.
struct BothFirewalled {
    server: Introducer,
    elsewhere: Option<Introducer>,
    teller: Option<SocketAddrV4>,
    engines: Vec<(Engine, TempDir)>,
    data: Vec<u8>,
}

impl BothFirewalled {
    // None where this computer has no address on a network, as no client is taken at the loopback.
    async fn on(flags: u32, token: bool) -> Option<Self> {
        let address = ScriptedServer::lan_address()?;
        let server = Introducer::start(address, flags, token).await;
        Some(Self { server, elsewhere: None, teller: None, engines: Vec::new(), data: Vec::new() })
    }

    // Each on its own server, told apart by address: none where this computer is on one network only.
    async fn apart() -> Option<Self> {
        let address = ScriptedServer::lan_address()?;
        let usable = |ip: &Ipv4Addr| *ip != address && !ip.is_loopback() && !ip.is_link_local();
        let second = bind_interface::interfaces().into_iter().flat_map(|up| up.addresses).find(usable);
        let Some(second) = second else {
            eprintln!("no second address: the test passes over");
            return None;
        };
        let mut test = Self::on(TCP_NATT_EXTENSION, false).await?;
        test.elsewhere = Some(Introducer::start(second, 0, false).await);
        Some(test)
    }

    // A client with an address of its own, which has the file and answers with the first engine as its other source.
    async fn given_a_third_client_tells_of_it(&mut self) {
        let listener = TcpListener::bind((self.server.address, 0)).await.unwrap();
        let SocketAddr::V4(at) = listener.local_addr().unwrap() else { unreachable!() };
        self.teller = Some(at);
        let (low_id, port, user_hash) = {
            let clients = self.server.shared.clients.lock().unwrap();
            let (id, client) = clients.iter().next().unwrap();
            (*id, client.tcp_port, client.user_hash)
        };
        let (server_ip, server_port) = (u32::from(self.server.address), self.server.port);
        let source = exchange::Source {
            ip: 0,
            low_id,
            port,
            server_ip,
            server_port,
            user_hash: Some(user_hash),
            crypt_options: 0,
            ipv6: None,
        };
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(tell_of(source, at, Link::over(stream)));
            }
        });
    }

    async fn given_one_shares_a_file(&mut self) {
        self.data = (0..600_000u32).map(|at| (at.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let data = self.data.clone();
        self.start_engine(|dirs| fs::write(dirs.downloads.join(NAME), &data).unwrap()).await;
        let sharing = &self.engines[0].0;
        until("the file is shared", || async { !sharing.shared_files().await.is_empty() }).await;
    }

    async fn when_the_other_downloads_it(&mut self) {
        let hashes = file_hasher::hash_file(&self.incoming(0)).unwrap().ed2k;
        let sources = self.teller.iter().map(|at| ed2k_link::Source { host: at.ip().to_string(), port: at.port() });
        let size = self.data.len() as u64;
        let link =
            FileLink::new(NAME.to_owned(), size, hashes.file_hash(), None, Vec::new(), sources.collect(), Vec::new());
        self.start_engine(|_| {}).await;
        if self.elsewhere.is_some() {
            // What the other server does is known once it answered a ping of each engine.
            until("the other server tells its status", || async {
                self.server.shared.pinged.lock().unwrap().len() == 2
            })
            .await;
        }
        self.engines[1].0.add_download(link.unwrap(), Some(false)).await.unwrap();
    }

    async fn then_it_has_the_file(&self) {
        let wanting = &self.engines[1].0;
        until("the download is complete", || async {
            let downloads = wanting.downloads().await;
            downloads.first().is_some_and(|download| download.status == DownloadStatus::Complete)
        })
        .await;
        assert!(fs::read(self.incoming(1)).unwrap() == self.data, "the file is the one shared");
    }

    fn then_the_server_introduced_them_by(&self, way: &str) {
        let asked = self.server.shared.asked.lock().unwrap();
        assert!(!asked.is_empty() && asked.iter().all(|by| *by == way), "{asked:?}");
    }

    async fn stop(self) {
        for (engine, _profile) in self.engines {
            engine.stop().await;
        }
    }

    fn incoming(&self, at: usize) -> PathBuf {
        AppDirectories::under_root(self.engines[at].1.path()).unwrap().downloads.join(NAME)
    }

    // Kad runs without a contact: its port is the client UDP port.
    async fn start_engine(&mut self, prepare: impl FnOnce(&AppDirectories)) {
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        fs::create_dir_all(&dirs.downloads).unwrap();
        prepare(&dirs);
        let (tcp, udp) = (crate::free_port::free_port(), crate::free_port::free_port());
        fs::write(
            dirs.config.join("njmule.properties"),
            format!("net.tcpPort={tcp}\nnet.udpPort={udp}\nsecurity.filterLan=false\n"),
        )
        .unwrap();
        let engine = Engine::start_with(dirs, Switches::QUIET).await.unwrap();
        let theirs = &self.server;
        let ours = self.elsewhere.as_ref().filter(|_| !self.engines.is_empty()).unwrap_or(theirs);
        for server in [theirs, ours] {
            engine.add_server(Address::new(u32::from(server.address), server.port)).await;
        }
        let _ = engine.connect_server(Some(Address::new(u32::from(ours.address), ours.port))).await;
        until("the engine has a low ID", || async {
            engine.status().await.is_some_and(|status| status.server.is_some() && status.low_id)
        })
        .await;
        self.engines.push((engine, profile));
    }
}

async fn until<F: Future<Output = bool>>(what: &str, mut is: impl FnMut() -> F) {
    let deadline = Instant::now() + WAIT;
    while !is().await {
        assert!(Instant::now() < deadline, "waited too long: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A server that gives every client a low ID and introduces them to each other the ways its flags tell.
struct Introducer {
    address: Ipv4Addr,
    port: u16,
    shared: Arc<Shared>,
    tasks: Vec<JoinHandle<()>>,
}

struct Shared {
    flags: u32,
    token: bool,
    address: Ipv4Addr,
    sealed_port: u16,
    registry_port: u16,
    clients: Mutex<HashMap<u32, Client>>,
    registered: Mutex<HashMap<[u8; 16], SocketAddr>>,
    // The client each one waits for in the registry, woken meanwhile.
    awaited: Mutex<HashMap<[u8; 16], Registered>>,
    // How clients asked to be introduced.
    asked: Mutex<Vec<&'static str>>,
    // The ports clients asked for its status from.
    pinged: Mutex<HashSet<u16>>,
    // Who waits, on another server, for a client of this one to tell where it is.
    foreign: Mutex<HashMap<[u8; 16], SocketAddr>>,
    sealed: UdpSocket,
    registry: UdpSocket,
}

// A client by its user hash, and where it is.
type Registered = ([u8; 16], SocketAddr);

struct Client {
    user_hash: [u8; 16],
    tcp_port: u16,
    outgoing: mpsc::UnboundedSender<Packet>,
    // Where its keepalives come from.
    at: Option<SocketAddr>,
}

impl Introducer {
    async fn start(address: Ipv4Addr, flags: u32, token: bool) -> Self {
        // The status port is the TCP port + 4.
        let (listener, plain) = loop {
            let listener = TcpListener::bind((address, 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            if let Some(port) = port.checked_add(4)
                && let Ok(plain) = UdpSocket::bind((address, port)).await
            {
                break (listener, plain);
            }
        };
        let port = listener.local_addr().unwrap().port();
        let sealed = UdpSocket::bind((address, 0)).await.unwrap();
        let registry = UdpSocket::bind((address, 0)).await.unwrap();
        let shared = Arc::new(Shared {
            flags,
            token,
            address,
            sealed_port: sealed.local_addr().unwrap().port(),
            registry_port: registry.local_addr().unwrap().port(),
            clients: Mutex::default(),
            registered: Mutex::default(),
            awaited: Mutex::default(),
            asked: Mutex::default(),
            pinged: Mutex::default(),
            foreign: Mutex::default(),
            sealed,
            registry,
        });
        let accepting = Arc::clone(&shared);
        let tasks = vec![
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(serve(Arc::clone(&accepting), stream));
                }
            }),
            tokio::spawn(answer_plain(Arc::clone(&shared), plain)),
            tokio::spawn(answer_sealed(Arc::clone(&shared))),
            tokio::spawn(answer_registry(Arc::clone(&shared))),
        ];
        Self { address, port, shared, tasks }
    }
}

impl Drop for Introducer {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl Shared {
    async fn tell(&self, to: SocketAddr, notice: &NatCallbackRequested) {
        let framed = udp_framing::encode(&notice.encode_udp());
        let datagram = datagram_obfuscation::encrypt_from_server(&framed, KEY, &mut rand::rng());
        self.sealed.send_to(&datagram, to).await.unwrap();
    }

    fn send(&self, id: u32, packet: Packet) {
        if let Some(client) = self.clients.lock().unwrap().get(&id) {
            let _ = client.outgoing.send(packet);
        }
    }

    fn id_of(&self, hash: [u8; 16]) -> Option<u32> {
        self.clients.lock().unwrap().iter().find(|(_, client)| client.user_hash == hash).map(|(id, _)| *id)
    }

    // Two clients that take NAT callbacks get odd ids.
    fn log_in(&self, login: &Login, outgoing: &mpsc::UnboundedSender<Packet>) -> u32 {
        let wanted =
            server_messages::CAP_NAT_CALLBACK | server_messages::CAP_NATT_EXTENSION | server_messages::CAP_NAT_WAKE;
        assert_eq!(login.capabilities & wanted, wanted, "the login tells that we meet firewalled clients");
        assert_ne!(login.udp_port, 0);
        let mut clients = self.clients.lock().unwrap();
        let id = 1001 + 2 * u32::try_from(clients.len()).unwrap();
        let (user_hash, tcp_port, outgoing) = (login.user_hash, login.tcp_port, outgoing.clone());
        clients.insert(id, Client { user_hash, tcp_port, outgoing, at: None });
        id
    }

    fn ident(&self) -> Packet {
        let mut tags = vec![Tag::Int { name: TagName::id(server_tag::NAT_PORT), value: u64::from(self.registry_port) }];
        if self.token {
            tags.push(Tag::Hash { name: TagName::id(server_tag::NATT_TOKEN), value: TOKEN });
            tags.push(Tag::Int { name: TagName::id(server_tag::NATT_PROOF), value: 1 });
        }
        let mut out = PacketWriter::new();
        out.hash16(&[9; 16]).u32(0).u16(0).count32(tags.len()).unwrap();
        write_ed2k_list(&mut out, &tags, Ed2kTagFormat::New, StringEncoding::Utf8).unwrap();
        Packet::written(protocol::EDONKEY, server::SERVERIDENT, out)
    }

    // Every other client is a source of every file.
    fn sources(&self, asking: u32, file: [u8; 16]) -> Packet {
        let clients = self.clients.lock().unwrap();
        let others = clients.iter().filter(|(id, _)| **id != asking);
        let sources = others
            .map(|(id, client)| Source {
                client_id: *id,
                port: client.tcp_port,
                crypt_options: Source::HAS_USER_HASH,
                user_hash: Some(client.user_hash),
            })
            .collect();
        let mut out = PacketWriter::new();
        FoundSources { file, sources }.write(&mut out, true).unwrap();
        Packet::written(protocol::EDONKEY, server::FOUNDSOURCES_OBFU, out)
    }

    // Both learn where the other one is, as their keepalives told.
    fn introduce(&self, asking: u32, target: u32) {
        self.asked.lock().unwrap().push("0x60");
        let clients = self.clients.lock().unwrap();
        let (Some(one), Some(other)) = (clients.get(&asking), clients.get(&target)) else {
            return;
        };
        let extended = self.flags & TCP_NATT_EXTENSION != 0;
        for (to, peer, id, role) in
            [(one, other, target, HolePunchRole::Initiator), (other, one, asking, HolePunchRole::Responder)]
        {
            let Some(at) = peer.at else {
                continue;
            };
            let info = HolePunchInfo {
                peer_ip: ip_of(at),
                peer_tcp_port: peer.tcp_port,
                peer_udp_port: at.port(),
                peer_hash: peer.user_hash,
                role,
                peer_id: Some(id),
                peer_crypt: extended.then_some(0),
                own_endpoint: None,
            };
            let _ = to.outgoing.send(info.encode());
        }
    }
}

async fn serve(shared: Arc<Shared>, stream: TcpStream) {
    let remote = stream.peer_addr().unwrap();
    let (input, output) = stream.into_split();
    let (mut reader, mut writer) = (FrameReader::new(input, None), FrameWriter::new(output, None));
    let (outgoing, mut sending) = mpsc::unbounded_channel::<Packet>();
    tokio::spawn(async move {
        while let Some(packet) = sending.recv().await {
            if writer.write_packet(&packet).await.is_err() {
                return;
            }
        }
    });
    let mut id = 0;
    while let Ok(Some(packet)) = reader.read_packet(&frame_limits::server).await {
        match packet.opcode() {
            server::LOGINREQUEST => {
                id = shared.log_in(&Login::decode(&packet).unwrap(), &outgoing);
                // The long answer, as the login told of NAT callbacks.
                let mut out = PacketWriter::new();
                out.u32(id).u32(shared.flags).u32(0).u32(ipv4::to_ed2k(ip_of(remote))).u32(0).u32(0);
                let _ = outgoing.send(shared.ident());
                let _ = outgoing.send(Packet::written(protocol::EDONKEY, server::IDCHANGE, out));
            }
            server::GETSOURCES | server::GETSOURCES_OBFU => {
                let _ = outgoing.send(shared.sources(id, packet.reader().hash16().unwrap()));
            }
            server::LOWID_HOLEPUNCH_REQUEST => {
                shared.introduce(id, HolePunchRequest::decode(&packet).unwrap().target_id);
            }
            server::CALLBACKREQUEST => panic!("no client can call another back"),
            _ => {}
        }
    }
}

// The client at `from` wants to be met, without an id of the server.
fn called(from: SocketAddr, user_hash: [u8; 16]) -> NatCallbackRequested {
    NatCallbackRequested {
        ip: ip_of(from),
        udp_port: from.port(),
        requester_id: 0,
        flags: 0x80,
        user_hash: Some(user_hash),
    }
}

// A client that has the file, never gives a slot, and tells of `source` the extended way.
async fn tell_of(source: exchange::Source, at: SocketAddrV4, mut link: Link) {
    let misc_options2 = hello::MISC2_SOURCE_EXCHANGE2;
    let ours = Ours { nick: "teller", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2 };
    let hello = Hello::of([0x5F; 16], ipv4::to_ed2k(u32::from(*at.ip())), at.port(), &ours, 0, 0);
    link.next().await;
    link.send(&hello.with_extended_source_exchange().encode(true).unwrap()).await;
    let asked = link.until(protocol::EMULE, extended::REQUESTSOURCES2).await;
    let file = exchange::Request::decode(asked.last().unwrap()).unwrap().file;
    link.send(&FileStatus { file, part_count: 0, parts: Vec::new() }.encode().unwrap()).await;
    let answer = exchange::ExtendedAnswer { file, sources: vec![source.into()], offer: None };
    link.send(&answer.encode(true).unwrap()).await;
    link.closes_within(WAIT).await;
}

// Keepalives and status requests.
async fn answer_plain(shared: Arc<Shared>, socket: UdpSocket) {
    let mut buffer = [0; 2048];
    let mut proofs = 0;
    while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
        let packet = udp_framing::decode(&buffer[..length]).unwrap();
        if packet.opcode() == server_udp::SERVER_NATT_KEEPALIVE {
            let keepalive = ServerNattKeepAlive::decode(&packet).unwrap();
            let user_hash = match keepalive {
                ServerNattKeepAlive::Plain(user_hash) if !shared.token => user_hash,
                ServerNattKeepAlive::Proof { user_hash, .. } if keepalive.verify_proof(&TOKEN) => user_hash,
                other => panic!("not the keepalive asked for: {other:?}"),
            };
            proofs += 1;
            for client in shared.clients.lock().unwrap().values_mut().filter(|c| c.user_hash == user_hash) {
                client.at = Some(from);
            }
            let waiting = shared.foreign.lock().unwrap().remove(&user_hash);
            if let Some(waiting) = waiting {
                let requester_id = shared.id_of(user_hash).unwrap();
                shared.tell(waiting, &NatCallbackRequested { requester_id, ..called(from, user_hash) }).await;
            }
        } else if packet.opcode() == server_udp::GLOBSERVSTATREQ {
            shared.pinged.lock().unwrap().insert(from.port());
            let status = Status {
                challenge: packet.reader().u32().unwrap(),
                users: 2,
                files: 1,
                max_users: 10,
                soft_files: 100,
                hard_files: 200,
                udp_flags: server_datagrams::UDP_OBFUSCATION | (shared.flags & server_datagrams::UDP_NATT_EXTENSION),
                low_id_users: 2,
                obfuscated_udp_port: shared.sealed_port,
                obfuscated_tcp_port: 0,
                udp_key: KEY,
            };
            socket.send_to(&udp_framing::encode(&status.encode()), from).await.unwrap();
        }
    }
    assert!(proofs < WAIT.as_secs() / KEEPALIVE.as_secs() * 100, "keepalives now and then only");
}

// Callbacks, obfuscated only: the first goes to its target over TCP, the one that answers it over UDP.
async fn answer_sealed(shared: Arc<Shared>) {
    let mut buffer = [0; 2048];
    while let Ok((length, from)) = shared.sealed.recv_from(&mut buffer).await {
        assert_ne!(buffer[0], protocol::EDONKEY, "a callback request comes obfuscated");
        let packet = datagram_obfuscation::decode_at_server(&buffer[..length], KEY).unwrap().packet;
        // Searches for sources on other servers come here too.
        if packet.opcode() != server_udp::NAT_CALLBACKREQUEST {
            continue;
        }
        let (target_id, our_id) = match NatCallbackRequest::decode(&packet).unwrap() {
            NatCallbackRequest::SameServer { target_id, our_id } => (target_id, our_id),
            NatCallbackRequest::Foreign { target_id, our_hash, .. } => {
                shared.asked.lock().unwrap().push("0xA6 from elsewhere");
                let target = shared.clients.lock().unwrap()[&target_id].user_hash;
                shared.foreign.lock().unwrap().insert(target, from);
                shared.send(target_id, called(from, our_hash).encode_tcp());
                continue;
            }
        };
        shared.asked.lock().unwrap().push("0xA6");
        let notice = NatCallbackRequested {
            ip: ip_of(from),
            udp_port: from.port(),
            requester_id: our_id,
            flags: 0,
            user_hash: None,
        };
        let at = shared.clients.lock().unwrap().get_mut(&our_id).and_then(|client| client.at.replace(from));
        let answered = shared.clients.lock().unwrap().get(&target_id).and_then(|client| client.at);
        match answered {
            // It asked before: this is the answer.
            Some(target) if at.is_none() => shared.tell(target, &notice).await,
            _ => shared.send(target_id, notice.encode_tcp()),
        }
    }
}

// The registry: a client asked for is known, or woken first.
async fn answer_registry(shared: Arc<Shared>) {
    let mut buffer = [0; 2048];
    while let Ok((length, from)) = shared.registry.recv_from(&mut buffer).await {
        match PrNatMessage::decode_datagram(&buffer[..length]).unwrap() {
            PrNatMessage::Register(hash) => {
                shared.registered.lock().unwrap().insert(hash, from);
                let SocketAddr::V4(named) = from else { unreachable!() };
                let mut named = named;
                named.set_ip(shared.address);
                named.set_port(shared.registry_port);
                registry_says(&shared, from, PrNatMessage::RegisterAckV4(named)).await;
                let waiting = shared.awaited.lock().unwrap().remove(&hash);
                if let Some((other, at)) = waiting {
                    synchronise(&shared, (hash, from), (other, at)).await;
                }
            }
            PrNatMessage::KeepAlive => registry_says(&shared, from, PrNatMessage::Ping).await,
            PrNatMessage::Sync2 { our_hash, peer_hash, .. } => {
                shared.asked.lock().unwrap().push("SYNC2");
                let known = shared.registered.lock().unwrap().get(&peer_hash).copied();
                match known {
                    Some(at) => synchronise(&shared, (peer_hash, at), (our_hash, from)).await,
                    None => {
                        assert_ne!(shared.flags & TCP_NAT_WAKE, 0, "without wake-ups every client is registered");
                        shared.awaited.lock().unwrap().insert(peer_hash, (our_hash, from));
                        let woken = shared.id_of(peer_hash).unwrap();
                        shared.send(woken, NatWake { families: NatWake::FAMILY_IPV4 }.encode());
                    }
                }
            }
            other => panic!("not for a registry: {other:?}"),
        }
    }
}

async fn synchronise(shared: &Shared, one: Registered, other: Registered) {
    for ((_, to), (peer_hash, at)) in [(one, other), (other, one)] {
        let message =
            PrNatMessage::SyncEx { ip: Ipv4Addr::from(ip_of(at)), udp_port: at.port(), conn_ack: 0, peer_hash };
        registry_says(shared, to, message).await;
    }
}

async fn registry_says(shared: &Shared, to: SocketAddr, message: PrNatMessage) {
    shared.registry.send_to(&message.encode_datagram(), to).await.unwrap();
}

fn ip_of(at: SocketAddr) -> u32 {
    match at {
        SocketAddr::V4(v4) => u32::from(*v4.ip()),
        SocketAddr::V6(_) => unreachable!("the server listens on IPv4"),
    }
}
