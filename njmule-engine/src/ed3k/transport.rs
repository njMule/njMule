// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ed3k/1` QUIC transport profile constants, connection budgets (`Protocol.md` §4.1, §4.6),
//! receive-side UDP demultiplexing router (§4.5, §14.1), and `ed3k:` link parsing/formatting (§13.2).

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use data_encoding::HEXLOWER;

use crate::ed3k::identity::NodeId;
use crate::ed3k::obfs::{Direction, FragmentAssembler, NetworkId, ObfsKind, UnmaskedDatagram, unmask_datagram};
use crate::util::instants;

/// QUIC Application-Layer Protocol Negotiation identifier for `ed3k` wire version 1 (§4.1).
pub const ALPN: &[u8] = b"ed3k/1";
/// Default QUIC idle timeout (§4.1).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Keepalive QUIC PING interval for active streams / relay reservations (§4.1).
pub const PING_INTERVAL: Duration = Duration::from_secs(20);
/// Maximum concurrent peer-opened bidirectional exchanges per connection (§4.1).
pub const MAX_BIDI_STREAMS: u32 = 64;
/// Maximum new completed handshakes per node ID per minute before a 24 h ban (§4.6).
pub const MAX_CONNS_PER_NODE_PER_MIN: usize = 10;
/// Maximum new completed handshakes per host group (IPv4 /32, IPv6 /64) per minute before `BUSY` (§4.6).
pub const MAX_CONNS_PER_HOST_PER_MIN: usize = 30;
/// Ban duration after exceeding [`MAX_CONNS_PER_NODE_PER_MIN`] (§4.6).
pub const NODE_BAN_DURATION: Duration = Duration::from_secs(24 * 60 * 60);
const BUDGET_WINDOW: Duration = Duration::from_secs(60);

/// QUIC application error close codes (`Protocol.md` §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CloseCode {
    Closed = 0,
    NoKey = 1,
    WrongPeer = 2,
    Denied = 3,
    Protocol = 4,
    Busy = 5,
}

impl CloseCode {
    /// Any unknown wire close code maps to [`Self::Protocol`] (§4.1).
    pub fn from_wire(code: u64) -> Self {
        match code {
            0 => Self::Closed,
            1 => Self::NoKey,
            2 => Self::WrongPeer,
            3 => Self::Denied,
            5 => Self::Busy,
            _ => Self::Protocol,
        }
    }
}

/// Host group key used by §4.6 connection budgets: IPv4 `/32` or IPv6 `/64`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostGroup {
    V4([u8; 4]),
    V6Prefix64([u8; 8]),
}

impl HostGroup {
    pub fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(v4) => Self::V4(v4.octets()),
            IpAddr::V6(v6) => {
                let raw = v6.octets();
                let mut prefix = [0u8; 8];
                prefix.copy_from_slice(&raw[..8]);
                Self::V6Prefix64(prefix)
            }
        }
    }
}

/// Outcome of admitting a newly completed handshake under §4.6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetDecision {
    Admit,
    RefuseBusy,
    BanDenied,
}

/// Enforces `Protocol.md` §4.6 per-node-ID (10/min -> 24 h ban) and per-host (30/min -> `BUSY`) handshake budgets.
#[derive(Default)]
pub struct ConnectionBudget {
    per_node: HashMap<NodeId, VecDeque<Instant>>,
    per_host: HashMap<HostGroup, VecDeque<Instant>>,
    banned: HashMap<NodeId, Instant>,
}

impl ConnectionBudget {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_banned(&self, node_id: &NodeId, now: Instant) -> bool {
        self.banned.get(node_id).is_some_and(|&until| now < until)
    }

    /// Evaluates and records a newly completed handshake from `(node_id, ip)` at `now`.
    pub fn admit(&mut self, node_id: NodeId, ip: IpAddr, now: Instant) -> BudgetDecision {
        self.prune(now);
        if self.is_banned(&node_id, now) {
            return BudgetDecision::BanDenied;
        }

        let node_times = self.per_node.entry(node_id).or_default();
        while node_times.front().is_some_and(|&t| now.saturating_duration_since(t) >= BUDGET_WINDOW) {
            node_times.pop_front();
        }
        node_times.push_back(now);
        if node_times.len() > MAX_CONNS_PER_NODE_PER_MIN {
            self.banned.insert(node_id, instants::later(now, NODE_BAN_DURATION));
            return BudgetDecision::BanDenied;
        }

        let group = HostGroup::of(ip);
        let host_times = self.per_host.entry(group).or_default();
        while host_times.front().is_some_and(|&t| now.saturating_duration_since(t) >= BUDGET_WINDOW) {
            host_times.pop_front();
        }
        host_times.push_back(now);
        if host_times.len() > MAX_CONNS_PER_HOST_PER_MIN {
            return BudgetDecision::RefuseBusy;
        }
        BudgetDecision::Admit
    }

    fn prune(&mut self, now: Instant) {
        self.banned.retain(|_, &mut until| now < until);
        self.per_node.retain(|_, q| {
            while q.front().is_some_and(|&t| now.saturating_duration_since(t) >= BUDGET_WINDOW) {
                q.pop_front();
            }
            !q.is_empty()
        });
        self.per_host.retain(|_, q| {
            while q.front().is_some_and(|&t| now.saturating_duration_since(t) >= BUDGET_WINDOW) {
                q.pop_front();
            }
            !q.is_empty()
        });
    }
}

/// Demultiplexed incoming UDP event produced by [`ObfsUdpRouter`] (`Protocol.md` §4.5, §14.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DemuxResult {
    /// Datagram belonged to an outbound dial/connection keyed by `peer_obf_id` (`dir = 0x01`).
    OutboundQuic { from: SocketAddr, peer_obf_id: [u8; 12], quic_datagram: Vec<u8> },
    /// Datagram matched our own `obf_id` (`dir = 0x00`) and carries an inbound QUIC datagram.
    InboundQuic { from: SocketAddr, quic_datagram: Vec<u8> },
    /// Valid `PROBE` datagram (`nonce` 8 bytes, big-endian u64) addressed to our own `obf_id`.
    Probe { from: SocketAddr, nonce: u64 },
    /// Valid `ed3k` `FRAGMENT` stored while awaiting the remaining pieces.
    FragmentBuffered,
    /// Not an `ed3k` datagram: forward to eD2K on a shared UDP socket (§14.1) or drop.
    NotEd3k,
}

/// Receive-side `quic-obfs` demultiplexer implementing `Protocol.md` §4.5 steps 1 -> 2 -> 3.
pub struct ObfsUdpRouter {
    net: NetworkId,
    own_obf_id: [u8; 12],
    outbound: HashMap<SocketAddr, Vec<[u8; 12]>>,
    fragments: FragmentAssembler,
}

impl ObfsUdpRouter {
    pub fn new(net: NetworkId, own_node_id: NodeId) -> Self {
        Self { net, own_obf_id: own_node_id.obf_id(), outbound: HashMap::new(), fragments: FragmentAssembler::new() }
    }

    /// Registers an active outbound dial or connection so replies from `peer` are unmasked in §4.5 step 1.
    pub fn register_outbound(&mut self, peer: SocketAddr, peer_obf_id: [u8; 12]) {
        let list = self.outbound.entry(peer).or_default();
        if !list.contains(&peer_obf_id) {
            list.push(peer_obf_id);
        }
    }

    /// Removes an outbound registration once the connection closes.
    pub fn unregister_outbound(&mut self, peer: SocketAddr, peer_obf_id: &[u8; 12]) {
        if let Some(list) = self.outbound.get_mut(&peer) {
            list.retain(|id| id != peer_obf_id);
            if list.is_empty() {
                self.outbound.remove(&peer);
            }
        }
    }

    /// Demultiplexes one incoming UDP datagram per `Protocol.md` §4.5.
    pub fn receive(&mut self, from: SocketAddr, datagram: &[u8], now: Instant) -> DemuxResult {
        // Step 1: outbound connections/dials at `from`, dir = 0x01 (PROBE always falls through to step 2).
        if let Some(candidates) = self.outbound.get(&from).cloned() {
            for peer_obf_id in candidates {
                if let Some(unmasked) = unmask_datagram(self.net, &peer_obf_id, Direction::FromAcceptor, datagram)
                    && unmasked.kind != ObfsKind::Probe
                {
                    return self.finish_unmasked(from, peer_obf_id, Direction::FromAcceptor, unmasked, now);
                }
            }
        }

        // Step 2: inbound datagrams or PROBEs keyed by our own `obf_id`, dir = 0x00.
        if let Some(unmasked) = unmask_datagram(self.net, &self.own_obf_id, Direction::ToAcceptor, datagram) {
            return self.finish_unmasked(from, self.own_obf_id, Direction::ToAcceptor, unmasked, now);
        }

        // Step 3: not an ed3k datagram.
        DemuxResult::NotEd3k
    }

    fn finish_unmasked(
        &mut self,
        from: SocketAddr,
        obf_id: [u8; 12],
        dir: Direction,
        unmasked: UnmaskedDatagram,
        now: Instant,
    ) -> DemuxResult {
        match unmasked.kind {
            ObfsKind::Probe => {
                if let Ok(bytes) = <[u8; 8]>::try_from(unmasked.body.as_slice()) {
                    DemuxResult::Probe { from, nonce: u64::from_be_bytes(bytes) }
                } else {
                    DemuxResult::NotEd3k
                }
            }
            ObfsKind::Fragment => match self.fragments.push(from, obf_id, dir, &unmasked.body, now) {
                Some(assembled) => match dir {
                    Direction::FromAcceptor => {
                        DemuxResult::OutboundQuic { from, peer_obf_id: obf_id, quic_datagram: assembled }
                    }
                    Direction::ToAcceptor => DemuxResult::InboundQuic { from, quic_datagram: assembled },
                },
                None => DemuxResult::FragmentBuffered,
            },
            ObfsKind::Data | ObfsKind::Handshake => match dir {
                Direction::FromAcceptor => {
                    DemuxResult::OutboundQuic { from, peer_obf_id: obf_id, quic_datagram: unmasked.body }
                }
                Direction::ToAcceptor => DemuxResult::InboundQuic { from, quic_datagram: unmasked.body },
            },
        }
    }
}

/// Parsed `ed3k:file` URI (`Protocol.md` §13.2): `ed3k:file?root=<64 hex>[&size=<u64>][&name=<percent-encoded>]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed3kFileLink {
    pub root: [u8; 32],
    pub size: Option<u64>,
    pub name: Option<String>,
}

impl Ed3kFileLink {
    pub fn parse(uri: &str) -> Option<Self> {
        let rest = uri.trim().strip_prefix("ed3k:file?")?;
        let mut root = None;
        let mut size = None;
        let mut name = None;
        for (k, v) in form_urlencoded::parse(rest.as_bytes()) {
            match k.as_ref() {
                "root" => {
                    let lower = v.trim().to_ascii_lowercase();
                    if lower.len() != 64 {
                        return None;
                    }
                    let decoded = HEXLOWER.decode(lower.as_bytes()).ok()?;
                    root = decoded.try_into().ok();
                }
                "size" => {
                    size = Some(v.trim().parse::<u64>().ok()?);
                }
                "name" if !v.is_empty() => {
                    name = Some(v.into_owned());
                }
                _ => {}
            }
        }
        Some(Self { root: root?, size, name })
    }

    pub fn to_uri(&self) -> String {
        let mut serializer = form_urlencoded::Serializer::new(String::new());
        serializer.append_pair("root", &HEXLOWER.encode(&self.root));
        if let Some(size) = self.size {
            serializer.append_pair("size", &size.to_string());
        }
        if let Some(name) = &self.name {
            serializer.append_pair("name", name);
        }
        format!("ed3k:file?{}", serializer.finish())
    }
}

/// Parsed `ed3k:nodes` bootstrap source link: `ed3k:nodes?url=<https-url>&key=<64 hex Ed25519 pubkey>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed3kNodesLink {
    pub url: String,
    pub public_key: [u8; 32],
}

impl Ed3kNodesLink {
    pub fn parse(uri: &str) -> Option<Self> {
        let rest = uri.trim().strip_prefix("ed3k:nodes?")?;
        let mut url = None;
        let mut public_key = None;
        for (k, v) in form_urlencoded::parse(rest.as_bytes()) {
            match k.as_ref() {
                "url" => {
                    if v.starts_with("https://") || v.starts_with("http://") {
                        url = Some(v.into_owned());
                    }
                }
                "key" => {
                    let lower = v.trim().to_ascii_lowercase();
                    if lower.len() != 64 {
                        return None;
                    }
                    let decoded = HEXLOWER.decode(lower.as_bytes()).ok()?;
                    public_key = decoded.try_into().ok();
                }
                _ => {}
            }
        }
        Some(Self { url: url?, public_key: public_key? })
    }

    pub fn to_uri(&self) -> String {
        let mut serializer = form_urlencoded::Serializer::new(String::new());
        serializer.append_pair("url", &self.url);
        serializer.append_pair("key", &HEXLOWER.encode(&self.public_key));
        format!("ed3k:nodes?{}", serializer.finish())
    }
}
