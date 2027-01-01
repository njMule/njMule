// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The UDP side of the `quic-obfs` binding (`Protocol.md` §4.3 to §4.5): one port per address family, whose datagrams
//! are masked on their way out and told apart on their way in.
//!
//! The key of a datagram depends on who accepted its connection, which QUIC does not tell the socket. So two QUIC
//! endpoints share the port, one that only dials and one that only accepts, each with its [`Lane`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, UdpPoller};
use rand::{Rng, RngExt};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::ed3k::identity::NodeId;
use crate::ed3k::lock;
use crate::ed3k::obfs::{
    Direction, HEADER_OVERHEAD, MAX_PAD_LEN, NetworkId, ObfsKind, mask_datagram_with, random_salt,
    split_handshake_fragments,
};
use crate::ed3k::transport::{DemuxResult, HostGroup, ObfsUdpRouter};

// The IPv6 minimum MTU without the IP and UDP headers: no datagram of ours is larger while the path is unknown.
const MAX_DATAGRAM: usize = 1_232;
const RECEIVE_BUFFER: usize = 2_048;
// Datagrams waiting for QUIC, or for the port: more are dropped, as a full socket buffer would.
const WAITING: usize = 4_096;
const ERROR_PAUSE: Duration = Duration::from_millis(5);
const SOCKET_BUFFER: usize = 1024 * 1024;
// Datagrams of one type sent within this time are one flight (§4.4).
const FLIGHT: Duration = Duration::from_millis(20);
const FRAGMENTED_FLIGHTS: u32 = 2;
const FLIGHTS_KEPT: Duration = Duration::from_secs(60);
const MSG_ID_PAUSE: Duration = Duration::from_secs(3);
const UNPADDED_ABOVE: usize = 256;
// A host we sent nothing to for this long reached us by itself (§9.2).
const SENT_MEMORY: Duration = Duration::from_secs(60 * 60);
const AMPLIFICATION: u64 = 3;
const UNVALIDATED_KEPT: Duration = Duration::from_secs(30);
const MAX_UNVALIDATED: usize = 65_536;

/// Who opened the connections of a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Role {
    Dialling,
    Accepting,
}

/// A `PROBE` datagram; `unasked` when we had sent nothing to its host for an hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub from: SocketAddr,
    pub nonce: u64,
    pub unasked: bool,
}

/// Bytes and datagrams of the port.
#[derive(Default)]
pub(crate) struct Counters {
    pub(crate) sent: AtomicU64,
    pub(crate) received: AtomicU64,
}

/// Whether datagrams of a host are dropped unread.
pub type Blocked = Arc<dyn Fn(IpAddr) -> bool + Send + Sync>;

type Datagram = (SocketAddr, Vec<u8>);

/// The port, shared by both lanes.
pub(crate) struct ObfsSocket {
    net: NetworkId,
    own_obf_id: [u8; 12],
    v4: Option<Arc<UdpSocket>>,
    v6: Option<Arc<UdpSocket>>,
    router: Mutex<ObfsUdpRouter>,
    dialled: Mutex<HashMap<SocketAddr, [u8; 12]>>,
    shaper: Mutex<Shaper>,
    contacts: Mutex<Contacts>,
    outgoing: mpsc::Sender<Datagram>,
    pub(crate) counters: Counters,
}

/// What the port gives its node.
pub(crate) struct Opened {
    pub(crate) socket: Arc<ObfsSocket>,
    pub(crate) dialling: Arc<Lane>,
    pub(crate) accepting: Arc<Lane>,
    pub(crate) probes: mpsc::UnboundedReceiver<Probe>,
    /// The tasks that read and write the port; it closes when they are dropped.
    pub(crate) tasks: JoinSet<()>,
}

impl ObfsSocket {
    /// Opens the port at each address of `binds`, one per family at most.
    pub(crate) fn open(binds: &[SocketAddr], net: NetworkId, own: NodeId, blocked: &Blocked) -> io::Result<Opened> {
        let mut v4 = None;
        let mut v6 = None;
        for bind in binds {
            let socket = Arc::new(bound(*bind)?);
            if bind.is_ipv4() { v4 = Some(socket) } else { v6 = Some(socket) }
        }
        if v4.is_none() && v6.is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "no address to listen on"));
        }
        let (outgoing, leaving) = mpsc::channel(WAITING);
        let (to_dialling, for_dialling) = mpsc::channel(WAITING);
        let (to_accepting, for_accepting) = mpsc::channel(WAITING);
        let (probed, probes) = mpsc::unbounded_channel();
        let socket = Arc::new(Self {
            net,
            own_obf_id: own.obf_id(),
            v4,
            v6,
            router: Mutex::new(ObfsUdpRouter::new(net, own)),
            dialled: Mutex::default(),
            shaper: Mutex::default(),
            contacts: Mutex::default(),
            outgoing,
            counters: Counters::default(),
        });
        let mut tasks = JoinSet::new();
        for port in [&socket.v4, &socket.v6].into_iter().flatten() {
            let arriving = Arriving {
                socket: socket.clone(),
                blocked: blocked.clone(),
                dialling: to_dialling.clone(),
                accepting: to_accepting.clone(),
                probes: probed.clone(),
            };
            tasks.spawn(arriving.read(port.clone()));
        }
        tasks.spawn(write(socket.v4.clone(), socket.v6.clone(), leaving));
        let lane = |role, arrived| {
            Arc::new(Lane { role, mapped: socket.v6.is_some(), socket: socket.clone(), arrived: Mutex::new(arrived) })
        };
        Ok(Opened {
            dialling: lane(Role::Dialling, for_dialling),
            accepting: lane(Role::Accepting, for_accepting),
            socket,
            probes,
            tasks,
        })
    }

    pub(crate) fn local_addr(&self, ipv6: bool) -> Option<SocketAddr> {
        if ipv6 { self.v6.as_ref() } else { self.v4.as_ref() }?.local_addr().ok()
    }

    pub(crate) fn speaks(&self, ipv6: bool) -> bool {
        if ipv6 { self.v6.is_some() } else { self.v4.is_some() }
    }

    /// Takes the answers of the node we dial at `address`; false while another node is dialled or connected there.
    pub(crate) fn expect(&self, address: SocketAddr, obf_id: [u8; 12]) -> bool {
        let mut dialled = lock(&self.dialled);
        if dialled.get(&address).is_some_and(|known| *known != obf_id) {
            return false;
        }
        dialled.insert(address, obf_id);
        lock(&self.router).register_outbound(address, obf_id);
        true
    }

    /// The connection or dial of [`Self::expect`] is over.
    pub(crate) fn forget(&self, address: SocketAddr) {
        if let Some(obf_id) = lock(&self.dialled).remove(&address) {
            lock(&self.router).unregister_outbound(address, &obf_id);
        }
    }

    /// The host at `address` proved to be there: what we send it is no longer bounded by what it sent.
    pub(crate) fn validated(&self, address: SocketAddr) {
        lock(&self.contacts).unvalidated.remove(&address);
    }

    /// Whether the connection at `address` came from a host we had sent nothing to for an hour; told once.
    pub(crate) fn came_unasked(&self, address: SocketAddr) -> bool {
        lock(&self.contacts).unasked.remove(&address)
    }

    pub(crate) fn has_sent_to(&self, ip: IpAddr) -> bool {
        lock(&self.contacts).has_sent(ip, Instant::now())
    }

    /// Sends a `PROBE` with `nonce` to the node whose ID starts with `obf_id`.
    pub(crate) fn probe(&self, to: SocketAddr, obf_id: &[u8; 12], nonce: u64) {
        let mut rng = rand::rng();
        let pad = padding(MAX_PAD_LEN, &mut rng);
        let salt = random_salt(&mut rng);
        let body = nonce.to_be_bytes();
        if let Some(masked) =
            mask_datagram_with(self.net, obf_id, Direction::ToAcceptor, ObfsKind::Probe, salt, &pad, &body)
        {
            self.send(to, masked);
        }
    }

    fn send(&self, to: SocketAddr, masked: Vec<u8>) {
        lock(&self.contacts).sending(to.ip(), Instant::now());
        self.counters.sent.fetch_add(masked.len() as u64, Ordering::Relaxed);
        if self.outgoing.try_send((to, masked)).is_err() {
            tracing::trace!("An ed3k datagram to {to} dropped: too many wait");
        }
    }

    // Masks one QUIC datagram of a lane and sends it, in fragments while it is a handshake's first flights.
    fn transmit(&self, role: Role, to: SocketAddr, quic: &[u8]) {
        let (obf_id, direction) = match role {
            Role::Accepting => (self.own_obf_id, Direction::FromAcceptor),
            Role::Dialling => {
                let Some(obf_id) = lock(&self.dialled).get(&to).copied() else {
                    return;
                };
                (obf_id, Direction::ToAcceptor)
            }
        };
        let now = Instant::now();
        let mut rng = rand::rng();
        let parts = lock(&self.shaper).shape(role, to, quic, now, &mut rng);
        let masked: Vec<Vec<u8>> = parts
            .iter()
            .filter_map(|part| {
                let salt = random_salt(&mut rng);
                mask_datagram_with(self.net, &obf_id, direction, part.kind, salt, &part.pad, &part.body)
            })
            .collect();
        let size = masked.iter().fold(0u64, |sum, part| sum.saturating_add(part.len() as u64));
        if role == Role::Accepting && !lock(&self.contacts).may_answer(to, size) {
            return;
        }
        for part in masked {
            self.send(to, part);
        }
    }
}

// What the port remembers of the hosts it talks with.
#[derive(Default)]
struct Contacts {
    sent: HashMap<HostGroup, Instant>,
    unasked: HashSet<SocketAddr>,
    // Hosts dialling us that have yet to prove their address: bytes they sent, bytes we sent them.
    unvalidated: HashMap<SocketAddr, (u64, u64, Instant)>,
    pruned: Option<Instant>,
}

impl Contacts {
    fn has_sent(&self, ip: IpAddr, now: Instant) -> bool {
        self.sent.get(&HostGroup::of(ip)).is_some_and(|at| now.saturating_duration_since(*at) < SENT_MEMORY)
    }

    fn sending(&mut self, ip: IpAddr, now: Instant) {
        self.sent.insert(HostGroup::of(ip), now);
        if self.pruned.is_none_or(|at| now.saturating_duration_since(at) >= UNVALIDATED_KEPT) {
            self.pruned = Some(now);
            self.sent.retain(|_, at| now.saturating_duration_since(*at) < SENT_MEMORY);
            self.unvalidated.retain(|_, (_, _, at)| now.saturating_duration_since(*at) < UNVALIDATED_KEPT);
            let unvalidated = &self.unvalidated;
            self.unasked.retain(|address| unvalidated.contains_key(address));
        }
    }

    // A host's first packet, or one it sends again.
    fn dialled_by(&mut self, from: SocketAddr, size: u64, now: Instant) {
        if !self.unvalidated.contains_key(&from) {
            if self.unvalidated.len() >= MAX_UNVALIDATED {
                return;
            }
            if !self.has_sent(from.ip(), now) {
                self.unasked.insert(from);
            }
        }
        let (received, _, at) = self.unvalidated.entry(from).or_insert((0, 0, now));
        *received = received.saturating_add(size);
        *at = now;
    }

    // Until an address is proven, it gets at most three times the bytes that came from it, our own headers and
    // padding counted, which QUIC does not see (§4.4).
    fn may_answer(&mut self, to: SocketAddr, size: u64) -> bool {
        let Some((received, sent, _)) = self.unvalidated.get_mut(&to) else {
            return true;
        };
        let after = sent.saturating_add(size);
        if after > received.saturating_mul(AMPLIFICATION) {
            return false;
        }
        *sent = after;
        true
    }
}

struct Part {
    kind: ObfsKind,
    pad: Vec<u8>,
    body: Vec<u8>,
}

// Decides how QUIC datagrams look on the wire (§4.4).
#[derive(Default)]
struct Shaper {
    // The flights of each connection, by its ID in the packets we send and their type.
    flights: HashMap<(Role, Vec<u8>, u8), (u32, Instant)>,
    msg_ids: HashMap<SocketAddr, VecDeque<(u8, Instant)>>,
    pruned: Option<Instant>,
}

impl Shaper {
    fn shape(&mut self, role: Role, to: SocketAddr, quic: &[u8], now: Instant, rng: &mut impl Rng) -> Vec<Part> {
        let Some((kind, source_id)) = long_header(quic) else {
            let room = if quic.len() > UNPADDED_ABOVE { 0 } else { MAX_PAD_LEN };
            return vec![Part { kind: ObfsKind::Data, pad: padding(room, rng), body: quic.to_vec() }];
        };
        self.prune(now);
        let (flights, last) = self.flights.entry((role, source_id.to_vec(), kind)).or_insert((1, now));
        if now.saturating_duration_since(*last) > FLIGHT {
            *flights = flights.saturating_add(1);
        }
        *last = now;
        if *flights <= FRAGMENTED_FLIGHTS {
            let msg_id = self.msg_id(to, now, rng);
            if let Some(pieces) = split_handshake_fragments(quic, msg_id, rng.random_range(2..=4), rng) {
                return pieces
                    .into_iter()
                    .map(|body| Part { kind: ObfsKind::Fragment, pad: padding(room(&body), rng), body })
                    .collect();
            }
        }
        vec![Part { kind: ObfsKind::Handshake, pad: padding(room(quic), rng), body: quic.to_vec() }]
    }

    // A random number not used towards the address for a while, so that two messages never mix.
    fn msg_id(&mut self, to: SocketAddr, now: Instant, rng: &mut impl Rng) -> u8 {
        let used = self.msg_ids.entry(to).or_default();
        used.retain(|(_, at)| now.saturating_duration_since(*at) < MSG_ID_PAUSE);
        let mut id: u8 = rng.random();
        for _ in 0..u8::MAX {
            if !used.iter().any(|(known, _)| *known == id) {
                break;
            }
            id = id.wrapping_add(1);
        }
        used.push_back((id, now));
        id
    }

    fn prune(&mut self, now: Instant) {
        if self.pruned.is_none_or(|at| now.saturating_duration_since(at) >= MSG_ID_PAUSE) {
            self.pruned = Some(now);
            self.flights.retain(|_, (_, last)| now.saturating_duration_since(*last) < FLIGHTS_KEPT);
            self.msg_ids
                .retain(|_, used| used.back().is_some_and(|(_, at)| now.saturating_duration_since(*at) < MSG_ID_PAUSE));
        }
    }
}

// The type and source connection ID of a QUIC packet with a long header (RFC 8999 §5.1, RFC 9000 §17.2).
fn long_header(quic: &[u8]) -> Option<(u8, &[u8])> {
    let first = *quic.first()?;
    if first & 0x80 == 0 {
        return None;
    }
    let after_destination = usize::from(*quic.get(5)?).saturating_add(6);
    let length = usize::from(*quic.get(after_destination)?);
    let start = after_destination.saturating_add(1);
    Some(((first >> 4) & 0x03, quic.get(start..start.saturating_add(length))?))
}

fn room(body: &[u8]) -> usize {
    MAX_DATAGRAM.saturating_sub(HEADER_OVERHEAD).saturating_sub(body.len()).min(MAX_PAD_LEN)
}

fn padding(room: usize, rng: &mut impl Rng) -> Vec<u8> {
    let mut pad = vec![0; rng.random_range(0..=room)];
    rng.fill_bytes(&mut pad);
    pad
}

// Its own port in each family: an IPv6 socket left to take IPv4 too would refuse the IPv4 one.
fn bound(address: SocketAddr) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::for_address(address), Type::DGRAM, Some(Protocol::UDP))?;
    if address.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    // What the system grants: small buffers only cost speed.
    let _ = socket.set_recv_buffer_size(SOCKET_BUFFER);
    let _ = socket.set_send_buffer_size(SOCKET_BUFFER);
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    UdpSocket::from_std(socket.into())
}

async fn write(v4: Option<Arc<UdpSocket>>, v6: Option<Arc<UdpSocket>>, mut leaving: mpsc::Receiver<Datagram>) {
    while let Some((to, datagram)) = leaving.recv().await {
        let Some(port) = (if to.is_ipv4() { &v4 } else { &v6 }) else {
            continue;
        };
        if let Err(e) = port.send_to(&datagram, to).await {
            tracing::trace!("Cannot send an ed3k datagram to {to}: {e}");
        }
    }
}

struct Arriving {
    socket: Arc<ObfsSocket>,
    blocked: Blocked,
    dialling: mpsc::Sender<Datagram>,
    accepting: mpsc::Sender<Datagram>,
    probes: mpsc::UnboundedSender<Probe>,
}

impl Arriving {
    async fn read(self, port: Arc<UdpSocket>) {
        let mut buffer = vec![0u8; RECEIVE_BUFFER];
        loop {
            match port.recv_from(&mut buffer).await {
                Ok((length, from)) => {
                    if let Some(datagram) = buffer.get(..length) {
                        self.datagram(from, datagram);
                    }
                }
                // A host that refused a datagram of ours shows as an error of the next read: the port is fine.
                Err(e) => {
                    tracing::trace!("ed3k port: {e}");
                    tokio::time::sleep(ERROR_PAUSE).await;
                }
            }
        }
    }

    fn datagram(&self, from: SocketAddr, datagram: &[u8]) {
        self.socket.counters.received.fetch_add(datagram.len() as u64, Ordering::Relaxed);
        if (self.blocked)(from.ip()) {
            return;
        }
        let now = Instant::now();
        let demultiplexed = lock(&self.socket.router).receive(from, datagram, now);
        match demultiplexed {
            DemuxResult::OutboundQuic { from, quic_datagram, .. } => pass(&self.dialling, from, quic_datagram),
            DemuxResult::InboundQuic { from, quic_datagram } => {
                // Every byte of a fragmented packet came from the host too: the header and padding left out of the
                // count only make it stricter.
                if long_header(&quic_datagram).is_some_and(|(kind, _)| kind == 0) {
                    lock(&self.socket.contacts).dialled_by(from, quic_datagram.len() as u64, now);
                }
                pass(&self.accepting, from, quic_datagram);
            }
            DemuxResult::Probe { from, nonce } => {
                let unasked = !self.socket.has_sent_to(from.ip());
                let _ = self.probes.send(Probe { from, nonce, unasked });
            }
            DemuxResult::FragmentBuffered | DemuxResult::NotEd3k => {}
        }
    }
}

fn pass(lane: &mpsc::Sender<Datagram>, from: SocketAddr, datagram: Vec<u8>) {
    if lane.try_send((from, datagram)).is_err() {
        tracing::trace!("An ed3k datagram from {from} dropped: too many wait");
    }
}

/// The port as one QUIC endpoint sees it.
pub(crate) struct Lane {
    role: Role,
    // With an IPv6 socket, QUIC knows IPv4 hosts by their IPv4-mapped addresses.
    mapped: bool,
    socket: Arc<ObfsSocket>,
    arrived: Mutex<mpsc::Receiver<Datagram>>,
}

impl fmt::Debug for Lane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lane({:?})", self.role)
    }
}

/// An address as sockets and records name it: an IPv4-mapped one as the IPv4 address it holds.
pub(crate) fn canonical(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

impl AsyncUdpSocket for Lane {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable)
    }

    fn try_send(&self, transmit: &Transmit) -> io::Result<()> {
        let size = transmit.segment_size.unwrap_or(transmit.contents.len()).max(1);
        for datagram in transmit.contents.chunks(size) {
            self.socket.transmit(self.role, canonical(transmit.destination), datagram);
        }
        Ok(())
    }

    fn poll_recv(
        &self,
        cx: &mut Context,
        buffers: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let mut arrived = lock(&self.arrived);
        let mut read = 0usize;
        for (buffer, meta) in buffers.iter_mut().zip(meta) {
            let Poll::Ready(Some((from, datagram))) = arrived.poll_recv(cx) else {
                break;
            };
            let length = datagram.len().min(buffer.len());
            if let (Some(into), Some(data)) = (buffer.get_mut(..length), datagram.get(..length)) {
                into.copy_from_slice(data);
            }
            let addr = match from.ip() {
                IpAddr::V4(ip) if self.mapped => SocketAddr::from((ip.to_ipv6_mapped(), from.port())),
                _ => from,
            };
            *meta = RecvMeta { addr, len: length, stride: length, ecn: None, dst_ip: None };
            read = read.saturating_add(1);
        }
        if read == 0 { Poll::Pending } else { Poll::Ready(Ok(read)) }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        let port = self.socket.local_addr(self.mapped).ok_or_else(|| io::Error::other("the port is closed"))?;
        Ok(if self.mapped { SocketAddr::from((Ipv6Addr::UNSPECIFIED, port.port())) } else { port })
    }

    fn may_fragment(&self) -> bool {
        false
    }
}

// Datagrams go to a queue: the lane is always writable.
#[derive(Debug)]
struct Writable;

impl UdpPoller for Writable {
    fn poll_writable(self: Pin<&mut Self>, _cx: &mut Context) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
