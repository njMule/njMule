// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The client UDP socket, which Kad shares: datagrams are opened with any of the keys they may be obfuscated with,
//! unpacked, and their Kad and client packets go to the receiver; frames of the reserved protocol 0xB2, which carry
//! connections through routers, go to their own receiver at once. Servers that introduce firewalled clients to us send
//! here too, as they must see the port those clients meet us on. Kad stays on IPv4; over IPv6 only client packets come,
//! plain. Another protocol may be a guest on the port.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use socket2::{Domain, Protocol as SocketProtocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::kad::kad_identity::KadIdentity;
use crate::kad::kad_node::Transport;
use crate::kad::lookup::AddressTest;
use crate::kad::uint128::UInt128;
use crate::net::shared_port::{GuestPort, Sharing};
use crate::net::traffic;
use crate::net::udp_route::UdpRoute;
use crate::protocol::crypt::datagram_obfuscation;
use crate::protocol::ed2k::server_nat_messages::PrNatMessage;
use crate::protocol::packet::{Packet, packing, protocol, udp_framing};
use crate::server::server_route::ServerRoute;

const MAX_DATAGRAM: usize = 8 * 1024;
const MAX_UNPACKED: usize = 250_000;

/// A packet the socket received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// A Kad packet, with the verify keys its datagram carried (0: none).
    Kad { ip: u32, port: u16, packet: Packet, receiver_key: u32, sender_key: u32 },
    /// A client packet of the extended protocol, such as a callback request or a re-ask.
    Client { ip: u32, port: u16, packet: Packet },
    /// A packet of a server that introduces clients to us, among them those of its `PR_NAT` registry.
    Server { from: SocketAddr, packet: Packet },
    /// A client packet from an IPv6 address.
    ClientOverIpv6 { from: SocketAddr, packet: Packet },
}

/// Where the socket's packets go.
pub type Receiver = mpsc::UnboundedSender<Incoming>;

/// The key of the datagrams of the server at an IPv4 address (0: they come plain); none for a host whose datagrams are
/// not taken as a server's.
pub type ServerKeys = Arc<dyn Fn(u32) -> Option<u32> + Send + Sync>;

/// Where the frames of protocol 0xB2 go, from the socket's own task.
pub type Frames = Arc<dyn Fn(SocketAddr, &Packet) + Send + Sync>;

/// What sends client packets plain, from any task, while the socket is open.
pub type ClientSender = Arc<dyn Fn(SocketAddr, &Packet) + Send + Sync>;

// What a datagram held.
enum Opened {
    Incoming(Incoming),
    Frame(SocketAddr, Packet),
}

/// What opens the datagrams: our user hash and Kad identity give the keys, and the IP filter drops some unread.
#[derive(Clone)]
pub struct Keys {
    pub user_hash: [u8; 16],
    pub identity: KadIdentity,
    pub blocked: AddressTest,
}

struct Shared {
    port: Arc<Sharing>,
    frames: Mutex<Option<Frames>>,
    servers: Mutex<Option<ServerKeys>>,
}

impl Shared {
    fn frames(&self) -> Option<Frames> {
        self.frames.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn server_key(&self, ip: u32) -> Option<u32> {
        let keys = self.servers.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        keys(ip)
    }
}

pub struct KadSocket {
    socket: Arc<UdpSocket>,
    shared: Arc<Shared>,
    reader: Option<JoinHandle<()>>,
}

impl KadSocket {
    /// Binds `port` (0 picks one) on `local`, or on every interface, IPv6 included where there is IPv6, and starts
    /// receiving.
    pub fn open(local: Option<Ipv4Addr>, port: u16, keys: Keys, receiver: Receiver) -> io::Result<Self> {
        let socket = Arc::new(UdpSocket::from_std(bind(local, port)?)?);
        let shared = Arc::new(Shared { port: Arc::default(), frames: Mutex::new(None), servers: Mutex::new(None) });
        let reader = tokio::spawn(receive(Arc::clone(&socket), Arc::clone(&shared), keys, receiver));
        Ok(Self { socket, shared, reader: Some(reader) })
    }

    /// What sends the node's packets; it stops sending once the socket is closed.
    pub fn transport(&self) -> KadTransport {
        KadTransport { socket: Arc::downgrade(&self.socket), shared: Arc::clone(&self.shared) }
    }

    /// Sends a client packet, obfuscated for `receiver_user_hash` when given; `our_ip` is part of that key.
    pub fn send_client(&self, ip: u32, port: u16, packet: &Packet, receiver_user_hash: Option<[u8; 16]>, our_ip: u32) {
        let mut datagram = udp_framing::encode(packet);
        if let Some(user_hash) = receiver_user_hash
            && our_ip != 0
        {
            datagram =
                datagram_obfuscation::encrypt_for_client(&datagram, &user_hash, our_ip.to_be_bytes(), &mut rand::rng());
        }
        self.transmit(SocketAddr::from((Ipv4Addr::from(ip), port)), &datagram);
    }

    /// Sends a client packet plain to an IPv6 address: clients do not obfuscate their datagrams over IPv6.
    pub fn send_client_to(&self, to: SocketAddr, packet: &Packet) {
        self.transmit(to, &udp_framing::encode(packet));
    }

    /// Sends a packet to a server along `route`, obfuscated when it has a key.
    pub fn send_to_server(&self, route: &ServerRoute, packet: &Packet) {
        let mut datagram = udp_framing::encode(packet);
        if route.is_obfuscated() {
            datagram = datagram_obfuscation::encrypt_for_server(&datagram, route.key, &mut rand::rng());
        }
        self.transmit(route.target, &datagram);
    }

    /// Sends a message to the `PR_NAT` registry of a server.
    pub fn send_to_registry(&self, to: SocketAddr, message: &PrNatMessage) {
        self.transmit(to, &message.encode_datagram());
    }

    /// Takes the datagrams of the servers `keys` knows from now on.
    pub fn take_servers(&self, keys: ServerKeys) {
        *self.shared.servers.lock().unwrap_or_else(PoisonError::into_inner) = Some(keys);
    }

    /// What sends client packets plain from other tasks; it stops sending once the socket is closed.
    pub fn client_sender(&self) -> ClientSender {
        let (socket, shared) = (Arc::downgrade(&self.socket), Arc::clone(&self.shared));
        Arc::new(move |to, packet| {
            if let Some(socket) = socket.upgrade()
                && let Err(e) = shared.port.transmit(&socket, to, &udp_framing::encode(packet))
            {
                tracing::debug!("Cannot send to {to}: {e}");
            }
        })
    }

    /// Hands the frames of protocol 0xB2 to `frames` from now on; they are dropped before.
    pub fn deliver_frames_to(&self, frames: Frames) {
        *self.shared.frames.lock().unwrap_or_else(PoisonError::into_inner) = Some(frames);
    }

    pub fn port(&self) -> u16 {
        self.socket.local_addr().map_or(0, |address| address.port())
    }

    /// The port for a guest on it.
    pub fn for_guest(&self) -> io::Result<GuestPort> {
        GuestPort::new(&self.socket, &self.shared.port)
    }

    /// Sends and receives along `route` from now on.
    pub fn route(&self, route: UdpRoute) {
        self.shared.port.set_route(route);
    }

    /// What puts the socket on a route, for a keeper of the route that outlives a call.
    pub fn router(&self) -> impl Fn(UdpRoute) + Send + Sync + 'static {
        let shared = Arc::clone(&self.shared);
        move |route| shared.port.set_route(route)
    }

    /// Stops receiving; the port is free once this returns, as when Kad starts again at once on the same port.
    pub async fn close(mut self) {
        if let Some(reader) = self.reader.take() {
            reader.abort();
            let _ = reader.await;
        }
    }

    fn transmit(&self, to: SocketAddr, datagram: &[u8]) {
        // A bad address must not end the caller's work.
        if let Err(e) = self.shared.port.transmit(&self.socket, to, datagram) {
            tracing::debug!("Cannot send to {to}: {e}");
        }
    }
}

impl Drop for KadSocket {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            reader.abort();
        }
    }
}

/// Sends the Kad node's packets: packed when large, obfuscated with the receiver's id or verify key when given.
pub struct KadTransport {
    socket: Weak<UdpSocket>,
    shared: Arc<Shared>,
}

impl Transport for KadTransport {
    fn send(
        &mut self,
        ip: u32,
        port: u16,
        packet: &Packet,
        receiver_id: Option<UInt128>,
        receiver_key: u32,
        sender_key: u32,
    ) {
        let Some(socket) = self.socket.upgrade() else {
            return;
        };
        let mut datagram = udp_framing::encode(&packing::for_datagram(packet));
        if receiver_id.is_some() || receiver_key != 0 {
            let id = receiver_id.map(|id| id.to_wire_bytes());
            match datagram_obfuscation::encrypt_for_kad(
                &datagram,
                id.as_ref(),
                receiver_key,
                sender_key,
                &mut rand::rng(),
            ) {
                Ok(sealed) => datagram = sealed,
                Err(e) => {
                    tracing::debug!("Cannot obfuscate a Kad packet: {e}");
                    return;
                }
            }
        }
        let to = SocketAddr::from((Ipv4Addr::from(ip), port));
        // A bad address must not end the caller's work, a lookup or the table's upkeep.
        if let Err(e) = self.shared.port.transmit(&socket, to, &datagram) {
            tracing::debug!("Cannot send to {to}: {e}");
        }
    }
}

// Every interface: IPv6 and IPv4 at once where there is IPv6, else IPv4 only.
fn bind(local: Option<Ipv4Addr>, port: u16) -> io::Result<std::net::UdpSocket> {
    let socket = match local {
        Some(local) => std::net::UdpSocket::bind((local, port))?,
        None => match free_for_ipv4(port).and_then(|()| bind_dual_stack(port)) {
            Ok(socket) => socket,
            Err(e) => {
                tracing::debug!("No IPv6 for the client UDP port {port}: {e}");
                std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?
            }
        },
    };
    socket.set_nonblocking(true)?;
    Ok(socket)
}

// Windows lets an IPv6 socket take a port another program holds for IPv4: the IPv4 datagrams would go to that program.
fn free_for_ipv4(port: u16) -> io::Result<()> {
    if port != 0 {
        std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    }
    Ok(())
}

fn bind_dual_stack(port: u16) -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV6, Type::DGRAM, Some(SocketProtocol::UDP))?;
    socket.set_only_v6(false)?;
    socket.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)).into())?;
    Ok(socket.into())
}

async fn receive(socket: Arc<UdpSocket>, shared: Arc<Shared>, keys: Keys, receiver: Receiver) {
    let mut buffer = vec![0u8; MAX_DATAGRAM];
    loop {
        let (length, from) = match socket.recv_from(&mut buffer).await {
            Ok(received) => received,
            // On Windows an ICMP error for an earlier datagram fails a receive: harmless.
            Err(e) => {
                tracing::debug!("Kad UDP: {e}");
                continue;
            }
        };
        let Some(data) = buffer.get(..length) else {
            continue;
        };
        let from = SocketAddr::new(from.ip().to_canonical(), from.port());
        let taken = shared.port.route().incoming(from, data).filter(|(sender, _)| sender.port() != 0);
        // The guest counts its own traffic.
        if taken.is_some_and(|(sender, payload)| shared.port.is_for_guest(sender, payload)) {
            continue;
        }
        traffic::received(length);
        let Some((sender, payload)) = taken else {
            continue;
        };
        let opened = match sender {
            SocketAddr::V4(v4) => {
                let ip = u32::from(*v4.ip());
                let from_server = shared.server_key(ip).and_then(|key| open_from_server(sender, payload, key));
                from_server.map(Opened::Incoming).or_else(|| open(ip, v4.port(), payload, &keys))
            }
            SocketAddr::V6(_) => open_over_ipv6(sender, payload).map(Opened::Incoming),
        };
        match opened {
            Some(Opened::Incoming(incoming)) => {
                if receiver.send(incoming).is_err() {
                    return;
                }
            }
            Some(Opened::Frame(from, packet)) => {
                if let Some(frames) = shared.frames() {
                    frames(from, &packet);
                }
            }
            None => {}
        }
    }
}

// What a server sends; none for anything else, as a client or a Kad node may share its address.
fn open_from_server(from: SocketAddr, payload: &[u8], key: u32) -> Option<Incoming> {
    // An obfuscated datagram starts with any byte, also the one of the registry's messages.
    let packet = match datagram_obfuscation::decode_from_server(payload, key) {
        Ok(received) if received.kind == datagram_obfuscation::Kind::Server => received.packet,
        _ if payload.first() == Some(&protocol::NAT) => PrNatMessage::decode_datagram(payload).ok()?.to_packet(),
        received => received.ok()?.packet,
    };
    matches!(packet.protocol(), protocol::NAT | protocol::EDONKEY).then_some(Incoming::Server { from, packet })
}

fn open(ip: u32, port: u16, payload: &[u8], keys: &Keys) -> Option<Opened> {
    if (keys.blocked)(ip) {
        return None;
    }
    let own_id = keys.identity.id().to_wire_bytes();
    let opened = datagram_obfuscation::decode_from_client(
        payload,
        &keys.user_hash,
        ip.to_be_bytes(),
        Some(&own_id),
        keys.identity.verify_key(ip),
    )
    .inspect_err(|e| tracing::debug!("Bad datagram from {}:{port}: {e}", Ipv4Addr::from(ip)))
    .ok()?;
    let mut packet = opened.packet;
    if packet.protocol() == protocol::KAD_PACKED {
        packet = packing::unpack(packet, MAX_UNPACKED)
            .inspect_err(|e| tracing::debug!("Bad datagram from {}:{port}: {e}", Ipv4Addr::from(ip)))
            .ok()?;
    }
    match packet.protocol() {
        protocol::UDP_RESERVED_2 => Some(Opened::Frame(SocketAddr::from((Ipv4Addr::from(ip), port)), packet)),
        protocol::EMULE => Some(Opened::Incoming(Incoming::Client { ip, port, packet })),
        protocol::KAD => Some(Opened::Incoming(Incoming::Kad {
            ip,
            port,
            packet,
            receiver_key: opened.receiver_verify_key,
            sender_key: opened.sender_verify_key,
        })),
        _ => None,
    }
}

fn open_over_ipv6(from: SocketAddr, payload: &[u8]) -> Option<Incoming> {
    let packet = udp_framing::decode(payload).inspect_err(|e| tracing::debug!("Bad datagram from {from}: {e}")).ok()?;
    (packet.protocol() == protocol::EMULE).then_some(Incoming::ClientOverIpv6 { from, packet })
}
