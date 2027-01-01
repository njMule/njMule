// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The TCP links between Kad buddies.
//!
//! Firewalled, we dial all offering nodes in parallel and keep the first link whose hello matches, or claim the slot a
//! client we are connected to offers; failed candidates are skipped for one hour. Open, we can serve multiple firewalled
//! nodes simultaneously (bounded by configured or upload-capacity-tiered slots, at most one tenth of `max_connections`,
//! and at most one buddy per IP), enforcing a 64 KiB/min relay byte budget per buddy, per-sender callback throttling, and
//! a 30-minute cool-off for silent links.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use crate::kad::kad_node::{Buddies, BuddyState};
use crate::kad::uint128::UInt128;
use crate::peer::buddy_relay_budget::{
    CALLBACKS_PER_SENDER_PER_MIN, MAX_REASK_CALLBACK_UDP_SIZE, RELAY_BYTES_PER_MIN, RELAYED_CALLBACK_SIZE,
    relayed_reask_size,
};
use crate::peer::peer_link::{LinkHandle, LinkId};
use crate::protocol::ed2k::client_reasks::{Relayed, ThroughBuddy};
use crate::protocol::ed2k::hello::Hello;
use crate::protocol::ed2k::low_id_messages::{self, Callback};
use crate::protocol::ed2k::nat_traversal_messages::{
    FAIL_NO_SUCH_BUDDY, FAIL_RATE_LIMITED, FailureFrame, Forward, Rendezvous,
};
use crate::protocol::ed2k::server_nat_messages::{BuddyClaim, BuddyRefuseReason};
use crate::protocol::packet::opcodes::{client_udp, extended};
use crate::protocol::packet::{Packet, protocol};
use crate::util::instants;

/// The firewalled side pings this often.
pub const PING_EVERY: Duration = Duration::from_secs(10 * 60);

/// The buddy answers a ping this long after its last answer at most.
pub const PONG_GAP: Duration = Duration::from_secs(13 * 60);

/// A buddy link waits this long for a packet: pings come every ten minutes, and a buddy that answers every other one
/// sends a pong every twenty.
pub const LINK_TIMEOUT: Duration = Duration::from_secs(25 * 60);

/// A pending claim (answered `FINDBUDDY_REQ`, not yet connected) expires after 5 minutes.
pub const EXPECTED_FOR: Duration = Duration::from_secs(5 * 60);

/// The re-asks of one client, by address and UDP port, are relayed to a served node this rarely at most.
pub const RELAY_GAP: Duration = Duration::from_secs(30);

/// A candidate that failed to dial or complete the hello handshake is skipped for 1 hour.
pub const FAILED_CANDIDATE_COOLDOWN: Duration = Duration::from_secs(60 * 60);

/// A client that offered to be our buddy answers our claim within this long.
pub const CLAIM_WAIT: Duration = Duration::from_secs(30);

/// A served buddy that stays silent for at least 15 minutes gets a 30-minute cool-off when its link drops.
pub const SILENT_BUDDY_AGE: Duration = Duration::from_secs(15 * 60);
pub const SILENT_BUDDY_COOL_OFF: Duration = Duration::from_secs(30 * 60);

/// Maximum configurable served-buddy slots.
pub const MAX_SERVED_BUDDIES_LIMIT: u32 = 128;

// Clients whose re-asks were relayed within the gap, kept per served node at once: beyond, new ones wait.
const MAX_RELAYED: usize = 512;

// Offers dialled in parallel at once: the first link to complete the hello wins, the rest are closed.
const MAX_OFFERS: usize = 10;
// Total pending claims kept at once; a further one evicts the oldest so forged UDP requests cannot lock out real peers.
const MAX_PENDING_CLAIMS: usize = 64;
const HASH_LENGTH: usize = 16;
const RELAY_WINDOW: Duration = Duration::from_secs(60);

pub type Clock = Box<dyn Fn() -> Instant + Send>;

/// Whether we deal with a client at this IPv4 address already (in the order the network gives it).
pub type Known = Box<dyn Fn(u32) -> bool + Send>;

/// Automatic served-buddy slot tier derived from configured upload capacity (KiB/s).
pub fn auto_served_buddies(upload_capacity_kibps: u32) -> usize {
    if upload_capacity_kibps == 0 {
        8
    } else if upload_capacity_kibps < 488 {
        4
    } else if upload_capacity_kibps < 2_441 {
        8
    } else if upload_capacity_kibps < 12_207 {
        16
    } else if upload_capacity_kibps < 61_035 {
        32
    } else if upload_capacity_kibps < 122_070 {
        64
    } else {
        128
    }
}

/// Effective served-buddy limit: `configured` (0 = auto by upload capacity, else 1..=128), capped at one tenth of
/// `max_connections` (minimum 1).
pub fn effective_served_limit(configured: u32, upload_capacity_kibps: u32, max_connections: u32) -> usize {
    let desired = if configured == 0 {
        auto_served_buddies(upload_capacity_kibps)
    } else {
        usize::try_from(configured.clamp(1, MAX_SERVED_BUDDIES_LIMIT)).unwrap_or(1)
    };
    let conn_cap = usize::try_from(max_connections / 10).unwrap_or(1).max(1);
    desired.min(conn_cap)
}

/// What the link asks of the network, or passes on to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuddyAction {
    /// Connect to the node that offered at `address` and send our hello, obfuscated for `user_hash` when its
    /// `connect_options` and ours allow, then hand the link over with [`BuddyLink::opened`] or tell
    /// [`BuddyLink::failed`].
    Connect { attempt: u64, address: SocketAddrV4, user_hash: [u8; 16], connect_options: u8 },
    /// A candidate completed the handshake and is now our active buddy.
    BuddyConnected { ip: u32, tcp_port: u16 },
    /// Our buddy relays the callback request of another client.
    CallBack(Callback),
    /// Our buddy relays the UDP re-ask of a client in our queue.
    AnswerReask(Relayed),
    /// Our buddy passes on a rendezvous, with the address it saw the requester at.
    Rendezvous { from: SocketAddr, rendezvous: Rendezvous },
}

/// What became of a client datagram for a node we serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relay {
    Passed,
    Dropped,
    /// The sender waits for the node to meet it, which will not be: it is told so.
    Refused(FailureFrame),
}

/// A node that offered to be our buddy.
#[derive(Debug, Clone, Copy)]
struct Offer {
    ip: u32,
    tcp_port: u16,
    udp_port: u16,
    user_hash: [u8; 16],
}

/// A firewalled node that asked us to be its buddy and will connect.
#[derive(Debug, Clone, Copy)]
struct Expected {
    ip: u32,
    user_hash: [u8; 16],
    buddy_id: UInt128,
    since: Instant,
}

/// One in-flight connection to an offering node, until its hello answer.
struct Connecting {
    attempt: u64,
    offer: Offer,
    link: Option<LinkHandle>,
}

/// The slot claimed over `link`, until its answer.
struct Claiming {
    link: LinkHandle,
    offer: Offer,
    since: Instant,
}

/// One firewalled node we currently serve as its buddy.
struct ServedBuddy {
    link: LinkHandle,
    ip: u32,
    connected_at: Instant,
    next_pong: Instant,
    had_activity: bool,
    relayed_reasks: HashMap<(u32, u16), Instant>,
    byte_sends: VecDeque<(Instant, u32)>,
    bytes_in_window: u32,
    sender_callbacks: HashMap<u32, (Instant, u32)>,
}

impl ServedBuddy {
    fn new(link: LinkHandle, ip: u32, connected_at: Instant, next_pong: Instant) -> Self {
        Self {
            link,
            ip,
            connected_at,
            next_pong,
            had_activity: false,
            relayed_reasks: HashMap::new(),
            byte_sends: VecDeque::new(),
            bytes_in_window: 0,
            sender_callbacks: HashMap::new(),
        }
    }

    fn prune_windows(&mut self, now: Instant) {
        self.relayed_reasks.retain(|_, at| now.saturating_duration_since(*at) < RELAY_GAP);
        while let Some(&(at, bytes)) = self.byte_sends.front() {
            if now.saturating_duration_since(at) >= RELAY_WINDOW {
                self.bytes_in_window = self.bytes_in_window.saturating_sub(bytes);
                self.byte_sends.pop_front();
            } else {
                break;
            }
        }
        self.sender_callbacks.retain(|_, (start, _)| now.saturating_duration_since(*start) < RELAY_WINDOW);
    }

    fn try_charge_bytes(&mut self, bytes: u32, now: Instant) -> bool {
        self.prune_windows(now);
        if self.bytes_in_window.saturating_add(bytes) > RELAY_BYTES_PER_MIN {
            return false;
        }
        self.byte_sends.push_back((now, bytes));
        self.bytes_in_window = self.bytes_in_window.saturating_add(bytes);
        true
    }

    fn allow_callback_sender(&mut self, sender_ip: u32, combined_below_half: bool, now: Instant) -> bool {
        let count = self
            .sender_callbacks
            .get(&sender_ip)
            .filter(|(start, _)| now.saturating_duration_since(*start) < RELAY_WINDOW)
            .map_or(0, |&(_, count)| count);
        if count >= CALLBACKS_PER_SENDER_PER_MIN && !combined_below_half {
            return false;
        }
        self.sender_callbacks
            .entry(sender_ip)
            .and_modify(|entry| {
                if now.saturating_duration_since(entry.0) >= RELAY_WINDOW {
                    *entry = (now, 1);
                } else {
                    entry.1 = entry.1.saturating_add(1);
                }
            })
            .or_insert((now, 1));
        true
    }
}

pub struct BuddyLink {
    clock: Clock,
    known: Known,
    // Firewalled side: our active buddy link and parallel dial attempts.
    connecting: Vec<Connecting>,
    next_attempt: u64,
    claiming: Option<Claiming>,
    link: Option<LinkHandle>,
    buddy: Option<(u32, u16)>,
    next_ping: Instant,
    // IPs whose dial or hello handshake failed, skipped for 1 hour.
    failed_candidates: HashMap<u32, Instant>,
    // Open side: pending claims and currently served firewalled nodes keyed by BuddyID.
    served_limit: usize,
    expected: VecDeque<Expected>,
    served: HashMap<UInt128, ServedBuddy>,
    // IPs that held a served slot silently for >= 15 min, refused for 30 min.
    silent_cool_off: HashMap<u32, Instant>,
    actions: Vec<BuddyAction>,
}

impl BuddyLink {
    pub fn new(clock: Clock, known: Known) -> Self {
        let now = clock();
        Self {
            clock,
            known,
            connecting: Vec::new(),
            next_attempt: 1,
            claiming: None,
            link: None,
            buddy: None,
            next_ping: now,
            failed_candidates: HashMap::new(),
            served_limit: 1,
            expected: VecDeque::new(),
            served: HashMap::new(),
            silent_cool_off: HashMap::new(),
            actions: Vec::new(),
        }
    }

    /// Sets how many firewalled nodes this node may serve simultaneously (at least 1). If lowered below the current
    /// count, the most recently connected served buddies are dropped first.
    pub fn set_served_limit(&mut self, limit: usize) {
        self.served_limit = limit.max(1);
        self.trim_served_to_limit();
    }

    /// The address of one firewalled node we serve, while we serve at least one.
    pub fn served(&self) -> Option<SocketAddr> {
        self.served.values().next().map(|entry| entry.link.remote())
    }

    /// How many firewalled nodes we currently serve.
    pub fn served_count(&self) -> usize {
        self.served.len()
    }

    /// Effective served-buddy slot limit.
    pub fn served_limit(&self) -> usize {
        self.served_limit
    }

    /// Whether `link` belongs to our buddy, a parallel dial attempt, or any served buddy.
    pub fn has_link(&self, link: LinkId) -> bool {
        self.is_our_buddy_link(link)
            || self.connecting.iter().any(|c| c.link.as_ref().is_some_and(|h| h.id() == link))
            || self.served.values().any(|s| s.link.id() == link)
    }

    /// What the link asked of the network or passed on since the last call.
    pub fn take_actions(&mut self) -> Vec<BuddyAction> {
        std::mem::take(&mut self.actions)
    }

    /// Takes a connection a client opened when it is a firewalled node we agreed to serve.
    pub fn adopt(&mut self, link: &LinkHandle, hello: &Hello) -> bool {
        let IpAddr::V4(from) = link.remote().ip().to_canonical() else {
            return false;
        };
        if self.link.is_some() || !self.connecting.is_empty() {
            return false;
        }
        let now = (self.clock)();
        self.forget_stale(now);
        let at = u32::from(from);
        if self.is_in_silent_cool_off(at, now) {
            return false;
        }
        let Some(pos) = self.expected.iter().position(|e| e.ip == at && e.user_hash == hello.user_hash) else {
            return false;
        };
        let Some(expected) = self.expected.remove(pos) else {
            return false;
        };
        // Reject if a second connection from the same IP or BuddyID arrived or if slots are already full.
        if self.served.contains_key(&expected.buddy_id)
            || self.served.values().any(|s| s.ip == at)
            || self.served.len() >= self.served_limit
        {
            return false;
        }
        link.keep(LINK_TIMEOUT);
        let next_pong = instants::later(expected.since, PONG_GAP);
        self.served.insert(expected.buddy_id, ServedBuddy::new(link.clone(), at, now, next_pong));
        tracing::info!("Kad: serving buddy {} ({}/{})", link.remote(), self.served.len(), self.served_limit);
        true
    }

    /// Relays to the served node named in `through_buddy` the re-ask a client at `ip` and UDP `port` sent us.
    pub fn relay_reask(&mut self, ip: u32, port: u16, through_buddy: &Packet) -> Relay {
        if through_buddy.payload().len() > usize::try_from(MAX_REASK_CALLBACK_UDP_SIZE).unwrap_or(usize::MAX) {
            return Relay::Dropped;
        }
        let reask = match ThroughBuddy::decode(through_buddy) {
            Ok(reask) => reask,
            Err(e) => {
                tracing::debug!("Bad re-ask through us from {}: {e}", Ipv4Addr::from(ip));
                return Relay::Dropped;
            }
        };
        let refused = |reason| match reask.ping.payload().split_at_checked(HASH_LENGTH) {
            Some((file, [client_udp::RENDEZVOUS, ..])) if file == [0; HASH_LENGTH] => {
                Relay::Refused(FailureFrame { id: reask.buddy_id, reason })
            }
            _ => Relay::Dropped,
        };
        let Some(served) = self.served.get_mut(&UInt128::from_big_endian(reask.buddy_id)) else {
            return refused(FAIL_NO_SUCH_BUDDY);
        };
        let now = (self.clock)();
        served.prune_windows(now);
        if served.relayed_reasks.contains_key(&(ip, port)) {
            return Relay::Dropped;
        }
        let size = relayed_reask_size(u32::try_from(through_buddy.payload().len()).unwrap_or(u32::MAX), false);
        if served.relayed_reasks.len() >= MAX_RELAYED || !served.try_charge_bytes(size, now) {
            return refused(FAIL_RATE_LIMITED);
        }
        served.relayed_reasks.insert((ip, port), now);
        served.had_activity = true;
        if served.link.send(Relayed { requester_ip: ip, requester_port: port, ping: reask.ping.clone() }.encode()) {
            Relay::Passed
        } else {
            refused(FAIL_NO_SUCH_BUDDY)
        }
    }

    /// Runs every second: pings our buddy and expires stale claims, cool-offs and relay windows.
    pub fn tick(&mut self) {
        let now = (self.clock)();
        self.forget_stale(now);
        for served in self.served.values_mut() {
            served.prune_windows(now);
        }
        if self.claiming.as_ref().is_some_and(|claim| now.saturating_duration_since(claim.since) >= CLAIM_WAIT) {
            self.claim_failed("no answer");
        }
        if self.link.is_some() && now >= self.next_ping {
            self.next_ping = instants::later(now, PING_EVERY);
            self.send_to_our_buddy(low_id_messages::buddy_ping());
        }
    }

    /// The connection of `attempt` is open, with our hello sent over `link`; false when it is no longer wanted, and the
    /// network closes it.
    pub fn opened(&mut self, attempt: u64, link: &LinkHandle) -> bool {
        match self.connecting.iter_mut().find(|c| c.attempt == attempt && c.link.is_none()) {
            Some(connecting) => {
                connecting.link = Some(link.clone());
                true
            }
            None => false,
        }
    }

    /// The connection of `attempt` could not be made.
    pub fn failed(&mut self, attempt: u64, reason: &str) {
        if let Some(pos) = self.connecting.iter().position(|c| c.attempt == attempt) {
            let connecting = self.connecting.remove(pos);
            self.abandon(connecting, reason, true);
        }
    }

    /// The client on `link` answered our hello: only the node that offered, by its user hash, becomes our buddy.
    pub fn greeted(&mut self, link: LinkId, hello: &Hello) {
        let Some(pos) = self.connecting.iter().position(|c| c.link.as_ref().is_some_and(|h| h.id() == link)) else {
            return;
        };
        let connecting = self.connecting.remove(pos);
        if hello.user_hash != connecting.offer.user_hash {
            self.abandon(connecting, "another client answered", true);
            return;
        }
        let (offer, Some(handle)) = (connecting.offer, connecting.link) else {
            return;
        };
        let udp_port = hello.udp_port();
        self.found(handle, Offer { udp_port: if udp_port != 0 { udp_port } else { offer.udp_port }, ..offer });
    }

    // First candidate to succeed wins; every other dial attempt is closed, and a claim forgotten.
    fn found(&mut self, link: LinkHandle, offer: Offer) {
        for other in self.connecting.drain(..) {
            if let Some(other_link) = other.link {
                other_link.close();
            }
        }
        self.claiming = None;
        tracing::info!("Kad: {} is our buddy", link.remote());
        link.keep(LINK_TIMEOUT);
        self.link = Some(link);
        self.buddy = Some((offer.ip, offer.udp_port));
        self.next_ping = instants::later((self.clock)(), PING_EVERY);
        self.actions.push(BuddyAction::BuddyConnected { ip: offer.ip, tcp_port: offer.tcp_port });
    }

    /// Claims the slot the client on `link`, which said `hello`, offers us, by the id our buddy knows us by; false when
    /// none is wanted or it failed lately.
    pub fn claim(&mut self, link: &LinkHandle, hello: &Hello, kad_port: u16, buddy_id: [u8; 16]) -> bool {
        let IpAddr::V4(ip) = link.remote().ip().to_canonical() else {
            return false;
        };
        let udp_port = if hello.udp_port() != 0 { hello.udp_port() } else { kad_port };
        let offer = Offer { ip: u32::from(ip), tcp_port: hello.listen_port(), udp_port, user_hash: hello.user_hash };
        if self.state() != BuddyState::None
            || udp_port == 0
            || self.is_failed_candidate(offer.ip)
            || !link.send(BuddyClaim::Claim(buddy_id).encode())
        {
            return false;
        }
        tracing::debug!("Kad: claiming the buddy slot of {}", link.remote());
        self.claiming = Some(Claiming { link: link.clone(), offer, since: (self.clock)() });
        true
    }

    /// The client on `link` answered our claim.
    pub fn claim_answered(&mut self, link: LinkId, accepted: bool) {
        if !self.is_claiming(link) {
            return;
        }
        if !accepted {
            self.claim_failed("refused");
        } else if let Some(claiming) = self.claiming.take() {
            self.found(claiming.link, claiming.offer);
        }
    }

    fn is_claiming(&self, link: LinkId) -> bool {
        self.claiming.as_ref().is_some_and(|claiming| claiming.link.id() == link)
    }

    fn claim_failed(&mut self, reason: &str) {
        if let Some(claiming) = self.claiming.take() {
            tracing::debug!("Kad: no buddy slot from {}: {reason}", claiming.link.remote());
            self.failed_candidates.insert(claiming.offer.ip, (self.clock)());
        }
    }

    /// A packet for the buddy side from the client on `link`.
    pub fn received(&mut self, link: LinkId, packet: &Packet) {
        if packet.protocol() != protocol::EMULE {
            return;
        }
        let now = (self.clock)();
        if self.is_our_buddy_link(link) {
            match packet.opcode() {
                extended::BUDDYPONG => {
                    self.next_ping = instants::later(now, PING_EVERY);
                }
                extended::CALLBACK => match Callback::decode(packet) {
                    Ok(callback) => self.actions.push(BuddyAction::CallBack(callback)),
                    Err(e) => tracing::debug!("Bad callback from our buddy: {e}"),
                },
                extended::REASKCALLBACKTCP => self.reask(packet),
                _ => {}
            }
            return;
        }
        if packet.opcode() == extended::BUDDYPING
            && let Some(served) = self.served.values_mut().find(|s| s.link.id() == link)
        {
            served.had_activity = true;
            if now >= served.next_pong {
                served.next_pong = instants::later(now, PONG_GAP);
                served.link.send(low_id_messages::buddy_pong());
            }
        }
    }

    /// The firewalled client on `link` claims the slot we offered it, to be known by `buddy_id`. It is told whether we
    /// serve it, which we do not when it is not `eligible`.
    pub fn claimed(&mut self, link: &LinkHandle, buddy_id: [u8; 16], eligible: bool) -> BuddyClaim {
        let answer = match self.serve(link, UInt128::from_big_endian(buddy_id), eligible) {
            Ok(()) => BuddyClaim::Accept,
            Err(reason) => BuddyClaim::Refuse(reason),
        };
        link.send(answer.encode());
        answer
    }

    fn serve(&mut self, link: &LinkHandle, buddy_id: UInt128, eligible: bool) -> Result<(), BuddyRefuseReason> {
        let IpAddr::V4(ip) = link.remote().ip().to_canonical() else {
            return Err(BuddyRefuseReason::NotEligible);
        };
        if !eligible {
            return Err(BuddyRefuseReason::NotEligible);
        }
        let ip = u32::from(ip);
        let now = (self.clock)();
        self.forget_stale(now);
        if self.served.contains_key(&buddy_id) || self.served.values().any(|served| served.ip == ip) {
            return Err(BuddyRefuseReason::AlreadyServed);
        }
        if !self.can_serve_another() || self.is_in_silent_cool_off(ip, now) {
            return Err(BuddyRefuseReason::Busy);
        }
        self.expected.retain(|expected| expected.ip != ip && expected.buddy_id != buddy_id);
        link.keep(LINK_TIMEOUT);
        self.served.insert(buddy_id, ServedBuddy::new(link.clone(), ip, now, now));
        tracing::info!("Kad: serving buddy {} ({}/{})", link.remote(), self.served.len(), self.served_limit);
        Ok(())
    }

    /// `link` is closed.
    pub fn closed(&mut self, link: LinkId, reason: Option<&str>) {
        if self.is_our_buddy_link(link) {
            tracing::info!("Kad: buddy link closed{}", reason.map(|r| format!(": {r}")).unwrap_or_default());
            self.link = None;
            self.buddy = None;
            return;
        }
        if self.is_claiming(link) {
            self.claim_failed(reason.unwrap_or("closed before the answer"));
            return;
        }
        if let Some(pos) = self.connecting.iter().position(|c| c.link.as_ref().is_some_and(|h| h.id() == link)) {
            let connecting = self.connecting.remove(pos);
            self.abandon(connecting, reason.unwrap_or("closed before the hello"), true);
            return;
        }
        if let Some((&buddy_id, _)) = self.served.iter().find(|(_, s)| s.link.id() == link)
            && let Some(served) = self.served.remove(&buddy_id)
        {
            let now = (self.clock)();
            let age = now.saturating_duration_since(served.connected_at);
            if !served.had_activity && age >= SILENT_BUDDY_AGE {
                tracing::debug!(
                    "Kad: served buddy {} was silent for {} s — cooling off IP for 30 min",
                    served.link.remote(),
                    age.as_secs()
                );
                self.silent_cool_off.insert(served.ip, now);
            } else {
                tracing::info!(
                    "Kad: stopped serving buddy {}{}",
                    served.link.remote(),
                    reason.map(|r| format!(" ({r})")).unwrap_or_default()
                );
            }
        }
    }

    // A re-ask names its file; a zero file hash carries another packet, such as a rendezvous.
    fn reask(&mut self, packet: &Packet) {
        let action = match Forward::decode(packet) {
            Ok(None) => Relayed::decode(packet).map(BuddyAction::AnswerReask),
            Ok(Some(forward)) if forward.opcode == client_udp::RENDEZVOUS => Rendezvous::decode(&forward.payload)
                .map(|rendezvous| BuddyAction::Rendezvous { from: forward.requester, rendezvous }),
            Ok(Some(_)) => return,
            Err(e) => Err(e),
        };
        match action {
            Ok(action) => self.actions.push(action),
            Err(e) => tracing::debug!("Bad re-ask from our buddy: {e}"),
        }
    }

    fn abandon(&mut self, connecting: Connecting, reason: &str, record_failure: bool) {
        tracing::debug!("Kad: no buddy link to {}: {reason}", Ipv4Addr::from(connecting.offer.ip));
        if record_failure {
            self.failed_candidates.insert(connecting.offer.ip, (self.clock)());
        }
        if let Some(link) = connecting.link {
            link.close();
        }
    }

    fn forget_stale(&mut self, now: Instant) {
        self.expected.retain(|e| now.saturating_duration_since(e.since) < EXPECTED_FOR);
        self.failed_candidates.retain(|_, at| now.saturating_duration_since(*at) < FAILED_CANDIDATE_COOLDOWN);
        self.silent_cool_off.retain(|_, at| now.saturating_duration_since(*at) < SILENT_BUDDY_COOL_OFF);
    }

    fn is_in_silent_cool_off(&self, ip: u32, now: Instant) -> bool {
        self.silent_cool_off.get(&ip).is_some_and(|at| now.saturating_duration_since(*at) < SILENT_BUDDY_COOL_OFF)
    }

    fn is_our_buddy_link(&self, link: LinkId) -> bool {
        self.link.as_ref().is_some_and(|handle| handle.id() == link)
    }

    fn send_to_our_buddy(&self, packet: Packet) -> bool {
        self.link.as_ref().is_some_and(|link| link.send(packet))
    }

    fn combined_relay_below_half(&self) -> bool {
        let total_budget = u64::try_from(self.served_limit).unwrap_or(1).saturating_mul(u64::from(RELAY_BYTES_PER_MIN));
        let used: u64 = self.served.values().map(|s| u64::from(s.bytes_in_window)).sum();
        used < total_budget / 2
    }

    fn trim_served_to_limit(&mut self) {
        while self.served.len() > self.served_limit {
            let newest = self.served.iter().max_by_key(|(_, s)| s.connected_at).map(|(&id, _)| id);
            let Some(id) = newest else {
                break;
            };
            if let Some(removed) = self.served.remove(&id) {
                tracing::info!("Kad: releasing served buddy {} (limit {})", removed.link.remote(), self.served_limit);
                removed.link.close();
            }
        }
    }
}

impl Buddies for BuddyLink {
    fn state(&self) -> BuddyState {
        if self.link.is_some() {
            BuddyState::Connected
        } else if !self.connecting.is_empty() || self.claiming.is_some() {
            BuddyState::Connecting
        } else if !self.served.is_empty() {
            BuddyState::Serving
        } else {
            BuddyState::None
        }
    }

    fn buddy_ip(&self) -> u32 {
        self.buddy.map_or(0, |(ip, _)| ip)
    }

    fn buddy_udp_port(&self) -> u16 {
        self.buddy.map_or(0, |(_, port)| port)
    }

    fn served_count(&self) -> usize {
        self.served.len()
    }

    fn served_limit(&self) -> usize {
        self.served_limit
    }

    fn can_serve_another(&self) -> bool {
        matches!(self.state(), BuddyState::None | BuddyState::Serving) && self.served.len() < self.served_limit
    }

    fn is_failed_candidate(&self, ip: u32) -> bool {
        let now = (self.clock)();
        self.failed_candidates
            .get(&ip)
            .is_some_and(|at| now.saturating_duration_since(*at) < FAILED_CANDIDATE_COOLDOWN)
    }

    fn offered(&mut self, ip: u32, tcp_port: u16, udp_port: u16, user_hash: [u8; 16], connect_options: u8) {
        let now = (self.clock)();
        self.forget_stale(now);
        if self.link.is_some()
            || !self.served.is_empty()
            || self.connecting.len() >= MAX_OFFERS
            || self.connecting.iter().any(|c| c.offer.ip == ip)
            || self.is_failed_candidate(ip)
        {
            return;
        }
        let offer = Offer { ip, tcp_port, udp_port, user_hash };
        let attempt = self.next_attempt;
        self.next_attempt = self.next_attempt.wrapping_add(1);
        self.connecting.push(Connecting { attempt, offer, link: None });
        self.actions.push(BuddyAction::Connect {
            attempt,
            address: SocketAddrV4::new(Ipv4Addr::from(ip), tcp_port),
            user_hash,
            connect_options,
        });
    }

    fn asked(&mut self, ip: u32, _tcp_port: u16, _udp_port: u16, user_hash: [u8; 16], buddy_id: UInt128) -> bool {
        let now = (self.clock)();
        self.forget_stale(now);
        // A client we deal with already would mix up both uses of the link.
        if !self.can_serve_another()
            || self.is_in_silent_cool_off(ip, now)
            || (self.known)(ip)
            || self.served.contains_key(&buddy_id)
            || self.served.values().any(|s| s.ip == ip)
            || self.expected.iter().any(|e| e.ip == ip || e.buddy_id == buddy_id)
        {
            return false;
        }
        if self.expected.len() >= MAX_PENDING_CLAIMS {
            self.expected.pop_front();
        }
        self.expected.push_back(Expected { ip, user_hash, buddy_id, since: now });
        true
    }

    fn relay(&mut self, buddy_id: UInt128, file: UInt128, requester_ip: u32, requester_port: u16) -> bool {
        let now = (self.clock)();
        for served in self.served.values_mut() {
            served.prune_windows(now);
        }
        let below_half = self.combined_relay_below_half();
        let Some(served) = self.served.get_mut(&buddy_id) else {
            return false;
        };
        if !served.allow_callback_sender(requester_ip, below_half, now) {
            return false;
        }
        if !served.try_charge_bytes(RELAYED_CALLBACK_SIZE, now) {
            return false;
        }
        served.had_activity = true;
        served.link.send(Callback { buddy_id, file, requester_ip, requester_port }.encode())
    }

    fn release(&mut self) {
        self.expected.clear();
        self.claiming = None;
        for connecting in self.connecting.drain(..) {
            if let Some(link) = connecting.link {
                link.close();
            }
        }
        if let Some(open) = self.link.take() {
            tracing::info!("Kad: buddy link to {} released", open.remote());
            open.close();
        }
        self.buddy = None;
        for (_, served) in self.served.drain() {
            tracing::info!("Kad: served buddy {} released", served.link.remote());
            served.link.close();
        }
    }
}
