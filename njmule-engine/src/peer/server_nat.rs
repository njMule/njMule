// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Firewalled clients that eD2K servers introduce to each other while we are firewalled too. Each learns the other's
//! address on the client UDP port from a server, and the connection then goes through the routers. Four ways, tried in
//! this order: the server's hole punching, its `PR_NAT` registry, its NAT callbacks, and the NAT callback of the server
//! another client is logged in to. This holds no socket: it takes what the servers say and the time, and tells what to
//! send and whom to meet.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};

use crate::protocol::ed2k::server_messages::{
    TCP_LOWID_HOLEPUNCH, TCP_NAT_CALLBACK, TCP_NAT_PR_V4, TCP_NAT_WAKE, TCP_NATT_EXTENSION,
};
use crate::protocol::ed2k::server_nat_messages::{
    HolePunchFail, HolePunchInfo, HolePunchRequest, HolePunchRole, NatCallbackRequest, NatCallbackRequested, NatWake,
    PrNatMessage, ServerNatTags,
};
use crate::protocol::packet::Packet;
use crate::server::server_pinger::PORT_OFFSET;
use crate::server::server_route::ServerRoute;
use crate::util::{instants, ipv4};

/// How long a way may take to tell the client's address, before the next one is tried.
pub const WAY_TIMEOUT: Duration = Duration::from_secs(45);
/// Clients met at once at most, asked for and come by themselves each.
pub const MAX_MEETINGS: usize = 32;
/// Clients of one address are met this rarely at most, when a server names them.
pub const CALLER_GAP: Duration = Duration::from_secs(5);
/// How long a client a server named is awaited: what the server repeats meanwhile starts nothing new.
pub const CALLER_WAIT: Duration = Duration::from_secs(30);
/// How often the server hears our client UDP port, so that it knows the address our router gives it.
pub const KEEPALIVE: Duration = Duration::from_secs(60);
/// The port of the `PR_NAT` registry until the server names another.
pub const REGISTRY_PORT: u16 = 2004;
/// A registration without an answer is asked again after this, and after some of them only once a minute.
pub const REGISTER_AGAIN: Duration = Duration::from_secs(5);
/// The registry answers each keepalive: after this long without, it has lost us.
pub const REGISTRY_SILENCE: Duration = Duration::from_secs(65);
/// A server that wakes us says more about the client within this, or the client hears of us by a callback of ours.
pub const INTRODUCTION_WAIT: Duration = Duration::from_secs(4);

const PUNCH_REQUESTS: u32 = 3;
const PUNCH_REQUEST_GAP: Duration = Duration::from_secs(10);
const SYNC_REQUESTS: u32 = 3;
const CALLBACK_REQUESTS: u32 = 9;
const FOREIGN_REQUESTS: u32 = 3;
const REQUEST_GAP: Duration = Duration::from_secs(5);
// Callback requests a server left unanswered before its key is asked for again: one that restarted ignores the old.
const UNANSWERED_BEFORE_NEW_KEY: u32 = 3;
const FAST_REGISTRATIONS: u32 = 6;
const SLOW_REGISTRATION: Duration = Duration::from_secs(60);
// Keepalives in a row once a server wakes us, so that it has our port for the other client.
const BURST: u32 = 3;
// A target the routers kept from us is left alone for this session of the server.
const MAX_FAILED: usize = 4096;

/// The server we are logged in to with a low ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Home {
    pub server: SocketAddrV4,
    /// What it told with our id.
    pub flags: u32,
    pub our_id: u32,
    /// Whether its answer to our login was the long one, which only a server that took our NAT callbacks sends.
    pub took_callbacks: bool,
}

/// A firewalled client, by the server it is logged in to and its low ID there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Target {
    pub server: SocketAddrV4,
    pub low_id: u32,
}

/// Whom a connection goes to once its address is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meeting {
    /// The client we asked for; none when it asked for us.
    pub target: Option<Target>,
    pub at: SocketAddr,
    pub user_hash: Option<[u8; 16]>,
    pub dials: Dials,
}

/// When this side opens the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dials {
    /// As soon as the holes may be open.
    First,
    /// Only when the other side has not, after a while.
    Later,
    Never,
}

/// What is to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// A packet for the server over our session.
    Session(Packet),
    /// A datagram for a server from the client UDP port, obfuscated when its route has a key.
    Datagram(ServerRoute, Packet),
    /// A message for the `PR_NAT` registry, from the client UDP port.
    Registry(SocketAddr, PrNatMessage),
    /// The server is asked for its status, which brings the key of its obfuscated datagrams.
    AskKey(SocketAddrV4),
    Meet(Meeting),
    /// No way led to the client.
    Unreachable(Target),
}

/// What the ways need to know at the moment.
pub struct Now<'a> {
    pub at: Instant,
    /// Our client UDP port.
    pub udp_port: u16,
    /// Our obfuscation, as connect options tell it.
    pub crypt_options: u8,
    /// How a server takes obfuscated datagrams from us, while we have its key.
    pub sealed: &'a dyn Fn(SocketAddrV4) -> Option<ServerRoute>,
    /// Whether another server passes on requests from clients not logged in to it.
    pub takes_foreign: &'a dyn Fn(SocketAddrV4) -> bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    HolePunch,
    Registry,
    Callback,
    ForeignCallback,
}

// A client we asked for.
struct Attempt {
    user_hash: Option<[u8; 16]>,
    way: Way,
    left: VecDeque<Way>,
    requests: u32,
    next_request: Instant,
    until: Instant,
    asked_key: bool,
    // Its address came: the connection is being opened.
    met: bool,
}

// A client that asked for us.
struct Caller {
    at: SocketAddr,
    user_hash: Option<[u8; 16]>,
    until: Instant,
    // Its low ID on our server, and when it hears of us by a callback of ours unless the server introduced it.
    reply: Option<(u32, Instant)>,
}

// Our registration with the `PR_NAT` registry.
struct Registration {
    endpoint: Option<SocketAddrV4>,
    answered: bool,
    requests: u32,
    next: Instant,
    heard: Instant,
}

/// See the module.
pub struct ServerNat {
    user_hash: [u8; 16],
    home: Option<Home>,
    tags: ServerNatTags,
    // Rises for the whole run: a server takes no proof twice.
    proofs: u32,
    next_keepalive: Option<Instant>,
    burst: u32,
    registration: Option<Registration>,
    attempts: HashMap<Target, Attempt>,
    failed: HashSet<Target>,
    callers: Vec<Caller>,
    last_call: HashMap<IpAddr, Instant>,
    actions: Vec<Action>,
}

impl ServerNat {
    pub fn new(user_hash: [u8; 16]) -> Self {
        Self {
            user_hash,
            home: None,
            tags: ServerNatTags::default(),
            proofs: 0,
            next_keepalive: None,
            burst: 0,
            registration: None,
            attempts: HashMap::new(),
            failed: HashSet::new(),
            callers: Vec::new(),
            last_call: HashMap::new(),
            actions: Vec::new(),
        }
    }

    /// What is to be done since the last call.
    pub fn take_actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    /// Our session with a server: none without one, or while we need nobody's help.
    pub fn logged_in(&mut self, home: Option<Home>, now: Instant) {
        if self.home == home {
            return;
        }
        // A server may say what it asks of our keepalives before it gives our id.
        if self.home.is_some_and(|old| home.is_none_or(|new| new.server != old.server)) {
            self.tags = ServerNatTags::default();
            self.failed.clear();
        }
        self.home = home;
        self.burst = 0;
        self.callers.clear();
        for (target, _) in std::mem::take(&mut self.attempts) {
            self.actions.push(Action::Unreachable(target));
        }
        let Some(home) = home else {
            self.next_keepalive = None;
            self.registration = None;
            return;
        };
        self.next_keepalive = (home.flags & TCP_LOWID_HOLEPUNCH != 0).then_some(now);
        // A server that wakes us keeps no registration.
        self.registration = (home.flags & TCP_NAT_PR_V4 != 0 && home.flags & TCP_NAT_WAKE == 0)
            .then_some(Registration { endpoint: None, answered: false, requests: 0, next: now, heard: now });
    }

    /// Whether a server may introduce firewalled clients to us.
    pub fn is_introduced(&self) -> bool {
        self.home.is_some()
    }

    /// What the server asks of our keepalives.
    pub fn take_tags(&mut self, tags: ServerNatTags, now: Instant) {
        self.tags = tags;
        if self.next_keepalive.is_some() {
            self.next_keepalive = Some(now);
        }
    }

    /// Whether some way may lead to the client.
    pub fn may_reach(&self, target: Target, user_hash: Option<[u8; 16]>, now: &Now<'_>) -> bool {
        !self.failed.contains(&target) && !self.ways(target, user_hash, now).is_empty()
    }

    /// Asks for a client; false when no way leads to it, or too many are being met.
    pub fn ask(&mut self, target: Target, user_hash: Option<[u8; 16]>, now: &Now<'_>) -> bool {
        if self.attempts.contains_key(&target) {
            return true;
        }
        if self.attempts.len() >= MAX_MEETINGS || self.failed.contains(&target) {
            return false;
        }
        let mut left = self.ways(target, user_hash, now);
        let Some(way) = left.pop_front() else {
            return false;
        };
        let attempt = Attempt {
            user_hash,
            way,
            left,
            requests: 0,
            next_request: now.at,
            until: instants::later(now.at, WAY_TIMEOUT),
            asked_key: false,
            met: false,
        };
        self.attempts.insert(target, attempt);
        self.request(target, now);
        true
    }

    /// The connection with a client we asked for opened, or could not.
    pub fn met(&mut self, target: Target, opened: bool) {
        if self.attempts.remove(&target).is_some() && !opened {
            self.give_up(target);
        }
    }

    /// Once a second.
    pub fn tick(&mut self, now: &Now<'_>) {
        self.callers.retain(|caller| caller.until > now.at);
        self.last_call.retain(|_, at| now.at.saturating_duration_since(*at) < CALLER_GAP);
        self.keep_server_informed(now.at);
        self.keep_registered(now.at);
        self.reply_to_callers(now);
        let targets: Vec<Target> = self.attempts.keys().copied().collect();
        for target in targets {
            let Some(attempt) = self.attempts.get(&target) else {
                continue;
            };
            if attempt.met {
                continue;
            }
            if now.at >= attempt.until {
                self.next_way(target, now);
            } else if now.at >= attempt.next_request {
                self.request(target, now);
            }
        }
    }

    /// The server tells where a client is that we asked for, or that asked for us.
    pub fn hole_punch_info(&mut self, info: &HolePunchInfo, now: &Now<'_>) {
        let Some(home) = self.home else {
            return;
        };
        let at = ipv4::socket_address(info.peer_ip, info.peer_udp_port);
        // A server that tells the obfuscation of both also rules who opens the connection.
        let ruled = info.peer_crypt.is_some().then_some(match info.role {
            HolePunchRole::Initiator => Dials::First,
            HolePunchRole::Responder => Dials::Never,
        });
        let asked = |attempt: &Attempt| attempt.way == Way::HolePunch && !attempt.met;
        let by_id = info.peer_id.map(|low_id| Target { server: home.server, low_id });
        let target = by_id.filter(|target| self.attempts.get(target).is_some_and(asked)).or_else(|| {
            let mut open = self.attempts.iter().filter(|(_, attempt)| asked(attempt));
            match open.clone().find(|(_, attempt)| attempt.user_hash == Some(info.peer_hash)) {
                Some((target, _)) => Some(*target),
                // A server that names no ids answers the one request there is, unless its client is known as another.
                None if info.peer_id.is_none() => {
                    open.next().filter(|(_, only)| only.user_hash.is_none() && open.next().is_none()).map(|(t, _)| *t)
                }
                None => None,
            }
        });
        // Said again of a client that is being met already.
        let met = |(target, attempt): (&Target, &Attempt)| {
            attempt.met && (Some(*target) == by_id || attempt.user_hash == Some(info.peer_hash))
        };
        if target.is_none() && self.attempts.iter().any(met) {
            return;
        }
        match target {
            Some(target) => self.found(target, at, Some(info.peer_hash), ruled.unwrap_or(Dials::First), now.at),
            None => {
                // The introduction a wake-up announced: no callback of ours is needed any more.
                for caller in self.callers.iter_mut().filter(|caller| caller.at.ip() == at.ip()) {
                    caller.reply = None;
                }
                self.called(at, Some(info.peer_hash), ruled.unwrap_or(Dials::Later), None, now.at);
            }
        }
    }

    /// The server cannot introduce us to a client.
    pub fn hole_punch_failed(&mut self, failed: &HolePunchFail, now: &Now<'_>) {
        let Some(home) = self.home else {
            return;
        };
        let target = Target { server: home.server, low_id: failed.target_id };
        if self.attempts.get(&target).is_some_and(|attempt| attempt.way == Way::HolePunch && !attempt.met) {
            self.next_way(target, now);
        }
    }

    /// A server passes on a NAT callback: a client we asked for answers, or one asks for us.
    pub fn callback(&mut self, from: Ipv4Addr, notice: &NatCallbackRequested, now: &Now<'_>) {
        let at = ipv4::socket_address(notice.ip, notice.udp_port);
        let asked = self.attempts.iter().find_map(|(target, attempt)| {
            let called = matches!(attempt.way, Way::Callback | Way::ForeignCallback) && !attempt.met;
            (called && *target.server.ip() == from && target.low_id == notice.requester_id).then_some(*target)
        });
        if let Some(target) = asked {
            self.found(target, at, notice.user_hash, Dials::First, now.at);
            return;
        }
        let Some(home) = self.home.filter(|home| *home.server.ip() == from) else {
            return;
        };
        // Our own id comes back with the address our router gave us; a client being met may be told of again.
        let same = Target { server: home.server, low_id: notice.requester_id };
        if notice.requester_id == home.our_id || self.attempts.get(&same).is_some_and(|attempt| attempt.met) {
            return;
        }
        let extended = home.flags & TCP_NATT_EXTENSION != 0;
        // A client logged in elsewhere has no id here: only our keepalives tell it where we are, and it opens the
        // connection.
        let (reply, dials) = match notice.requester_id {
            0 => (None, Dials::Never),
            id if extended => (Some((id, instants::later(now.at, INTRODUCTION_WAIT))), Dials::Later),
            id => (Some((id, now.at)), Dials::Later),
        };
        let taken = self.called(at, notice.user_hash, dials, reply, now.at);
        let awaited = self.callers.iter().any(|caller| caller.at == at);
        if (taken || awaited) && (extended || notice.requester_id == 0) && self.burst == 0 {
            self.burst = BURST;
            self.keep_server_informed(now.at);
        }
        self.reply_to_callers(now);
    }

    /// The server asks us to register: a client wants us.
    pub fn wake(&mut self, wake: NatWake) {
        if wake.wants_ipv4() {
            self.register();
        }
    }

    /// A message of the `PR_NAT` registry.
    pub fn registry(&mut self, from: SocketAddr, message: &PrNatMessage, now: &Now<'_>) {
        let Some(home) = self.home.filter(|home| IpAddr::V4(*home.server.ip()) == from.ip()) else {
            return;
        };
        match message {
            PrNatMessage::RegisterAckV4(named) => {
                let (ip, port) = (*named.ip(), named.port());
                if let Some(registration) = &mut self.registration {
                    registration.answered = true;
                    registration.requests = 0;
                    registration.heard = now.at;
                    registration.next = instants::later(now.at, KEEPALIVE);
                    // A part left at zero stays as it is. Only the server itself may take our messages.
                    if port != 0 && (ip.is_unspecified() || ip == *home.server.ip()) {
                        registration.endpoint = Some(SocketAddrV4::new(*home.server.ip(), port));
                    }
                }
            }
            PrNatMessage::Ping => {
                if let Some(registration) = &mut self.registration {
                    registration.heard = now.at;
                }
            }
            PrNatMessage::Sync { ip, udp_port, peer_hash, .. } => {
                self.synced(SocketAddr::from((*ip, *udp_port)), *peer_hash, now.at);
            }
            PrNatMessage::SyncEx { ip, udp_port, peer_hash, .. } => {
                self.synced(SocketAddr::from((*ip, *udp_port)), Some(*peer_hash), now.at);
            }
            PrNatMessage::Failed { peer_hash, .. } => {
                if let Some(target) = self.asked_registry_for(Some(*peer_hash)) {
                    self.next_way(target, now);
                }
            }
            // The client UDP port carries connections through routers over IPv4 only.
            PrNatMessage::SyncIpv6 { .. }
            | PrNatMessage::RegisterAckV6(_)
            | PrNatMessage::Register(_)
            | PrNatMessage::KeepAlive
            | PrNatMessage::Sync2 { .. } => {}
        }
    }

    // The ways that may lead to a client, best first.
    fn ways(&self, target: Target, user_hash: Option<[u8; 16]>, now: &Now<'_>) -> VecDeque<Way> {
        let mut ways = VecDeque::new();
        let Some(home) = self.home else {
            return ways;
        };
        if target.low_id == 0 {
            return ways;
        }
        if target.server.ip() != home.server.ip() {
            if (now.takes_foreign)(target.server) {
                ways.push_back(Way::ForeignCallback);
            }
            return ways;
        }
        if target.low_id == home.our_id {
            return ways;
        }
        if home.flags & TCP_LOWID_HOLEPUNCH != 0 {
            ways.push_back(Way::HolePunch);
        }
        if home.flags & (TCP_NAT_PR_V4 | TCP_NAT_WAKE) != 0 && user_hash.is_some() {
            ways.push_back(Way::Registry);
        }
        // Clients that take NAT callbacks get odd ids.
        if home.flags & TCP_NAT_CALLBACK != 0 && home.took_callbacks && target.low_id & 1 == 1 {
            ways.push_back(Way::Callback);
        }
        ways
    }

    fn next_way(&mut self, target: Target, now: &Now<'_>) {
        let Some(attempt) = self.attempts.get_mut(&target) else {
            return;
        };
        let Some(way) = attempt.left.pop_front() else {
            self.attempts.remove(&target);
            self.give_up(target);
            return;
        };
        attempt.way = way;
        attempt.requests = 0;
        attempt.until = instants::later(now.at, WAY_TIMEOUT);
        self.request(target, now);
    }

    fn give_up(&mut self, target: Target) {
        if self.failed.len() < MAX_FAILED {
            self.failed.insert(target);
        }
        self.actions.push(Action::Unreachable(target));
    }

    // Asks for the client along its way, as often as the way takes.
    fn request(&mut self, target: Target, now: &Now<'_>) {
        let Some(attempt) = self.attempts.get_mut(&target) else {
            return;
        };
        let (most, gap) = match attempt.way {
            Way::HolePunch => (PUNCH_REQUESTS, PUNCH_REQUEST_GAP),
            Way::Registry => (SYNC_REQUESTS, REQUEST_GAP),
            Way::Callback => (CALLBACK_REQUESTS, REQUEST_GAP),
            Way::ForeignCallback => (FOREIGN_REQUESTS, REQUEST_GAP),
        };
        attempt.next_request = instants::later(now.at, gap);
        if attempt.requests >= most {
            return;
        }
        let (way, requests, user_hash) = (attempt.way, attempt.requests, attempt.user_hash);
        match way {
            Way::HolePunch => {
                attempt.requests = requests.saturating_add(1);
                self.keepalive();
                let request = HolePunchRequest { target_id: target.low_id, udp_port: now.udp_port };
                self.actions.push(Action::Session(request.encode()));
            }
            Way::Registry => {
                attempt.requests = requests.saturating_add(1);
                let Some(peer_hash) = user_hash else {
                    return;
                };
                self.register();
                let asked = PrNatMessage::Sync2 { our_hash: self.user_hash, conn_ack: 0, peer_hash };
                if let Some(to) = self.registry_endpoint() {
                    self.actions.push(Action::Registry(to, asked));
                }
            }
            Way::Callback | Way::ForeignCallback => {
                let Some(route) = (now.sealed)(target.server) else {
                    // Without the server's key nothing is asked: it drops what comes plain.
                    attempt.next_request = instants::later(now.at, Duration::from_secs(1));
                    if !std::mem::replace(&mut attempt.asked_key, true) {
                        self.actions.push(Action::AskKey(target.server));
                    }
                    return;
                };
                attempt.requests = requests.saturating_add(1);
                if requests == UNANSWERED_BEFORE_NEW_KEY {
                    self.actions.push(Action::AskKey(target.server));
                }
                let asked = if way == Way::ForeignCallback {
                    NatCallbackRequest::Foreign {
                        target_id: target.low_id,
                        crypt_options: now.crypt_options,
                        our_hash: self.user_hash,
                    }
                } else {
                    let our_id = self.home.map_or(0, |home| home.our_id);
                    NatCallbackRequest::SameServer { target_id: target.low_id, our_id }
                };
                self.actions.push(Action::Datagram(route, asked.encode()));
            }
        }
    }

    // The address of a client we asked for.
    fn found(&mut self, target: Target, at: SocketAddr, hash: Option<[u8; 16]>, dials: Dials, now: Instant) {
        let Some(attempt) = self.attempts.get_mut(&target) else {
            return;
        };
        // Another client got its id meanwhile.
        if let (Some(known), Some(told)) = (attempt.user_hash, hash)
            && known != told
        {
            self.attempts.remove(&target);
            self.give_up(target);
            return;
        }
        attempt.met = true;
        let user_hash = attempt.user_hash.or(hash);
        self.last_call.insert(at.ip(), now);
        self.actions.push(Action::Meet(Meeting { target: Some(target), at, user_hash, dials }));
    }

    // A client asked for us; false when it is met already, or clients come from there too often.
    fn called(
        &mut self,
        at: SocketAddr,
        user_hash: Option<[u8; 16]>,
        dials: Dials,
        reply: Option<(u32, Instant)>,
        now: Instant,
    ) -> bool {
        self.callers.retain(|caller| caller.until > now);
        let known = |caller: &Caller| caller.at == at || (user_hash.is_some() && caller.user_hash == user_hash);
        let often = self.last_call.get(&at.ip()).is_some_and(|last| now.saturating_duration_since(*last) < CALLER_GAP);
        if self.callers.iter().any(known) || often || self.callers.len() >= MAX_MEETINGS {
            return false;
        }
        self.last_call.insert(at.ip(), now);
        self.callers.push(Caller { at, user_hash, until: instants::later(now, CALLER_WAIT), reply });
        self.actions.push(Action::Meet(Meeting { target: None, at, user_hash, dials }));
        true
    }

    // The clients that asked for us hear where we are by a callback of ours, once it is due.
    fn reply_to_callers(&mut self, now: &Now<'_>) {
        let Some(home) = self.home else {
            return;
        };
        let due = |caller: &Caller| caller.reply.filter(|(_, at)| now.at >= *at).map(|(id, _)| id);
        if !self.callers.iter().any(|caller| due(caller).is_some()) {
            return;
        }
        let Some(route) = (now.sealed)(home.server) else {
            return;
        };
        for caller in &mut self.callers {
            if let Some(target_id) = due(caller) {
                caller.reply = None;
                let asked = NatCallbackRequest::SameServer { target_id, our_id: home.our_id };
                self.actions.push(Action::Datagram(route, asked.encode()));
            }
        }
    }

    fn synced(&mut self, at: SocketAddr, user_hash: Option<[u8; 16]>, now: Instant) {
        match self.asked_registry_for(user_hash) {
            Some(target) => self.found(target, at, user_hash, Dials::First, now),
            None => {
                self.called(at, user_hash, Dials::Later, None, now);
            }
        }
    }

    // The client we asked the registry for, by its user hash, or the only one when the registry names none.
    fn asked_registry_for(&self, user_hash: Option<[u8; 16]>) -> Option<Target> {
        let mut asked = self
            .attempts
            .iter()
            .filter(|(_, attempt)| attempt.way == Way::Registry && !attempt.met)
            .filter(|(_, attempt)| user_hash.is_none() || attempt.user_hash == user_hash);
        let first = asked.next().map(|(target, _)| *target);
        first.filter(|_| asked.next().is_none())
    }

    fn registry_endpoint(&self) -> Option<SocketAddr> {
        let home = self.home?;
        let named = self.registration.as_ref().and_then(|registration| registration.endpoint);
        let port = self.tags.registry_port.unwrap_or(REGISTRY_PORT);
        Some(SocketAddr::V4(named.unwrap_or(SocketAddrV4::new(*home.server.ip(), port))))
    }

    fn register(&mut self) {
        if let Some(to) = self.registry_endpoint() {
            self.actions.push(Action::Registry(to, PrNatMessage::Register(self.user_hash)));
        }
    }

    fn keep_registered(&mut self, now: Instant) {
        let Some(registration) = &mut self.registration else {
            return;
        };
        if registration.answered && now.saturating_duration_since(registration.heard) >= REGISTRY_SILENCE {
            registration.answered = false;
            registration.endpoint = None;
            registration.next = now;
        }
        if now < registration.next {
            return;
        }
        if registration.answered {
            registration.next = instants::later(now, KEEPALIVE);
            if let Some(to) = self.registry_endpoint() {
                self.actions.push(Action::Registry(to, PrNatMessage::KeepAlive));
            }
            return;
        }
        registration.requests = registration.requests.saturating_add(1);
        let wait = if registration.requests < FAST_REGISTRATIONS { REGISTER_AGAIN } else { SLOW_REGISTRATION };
        registration.next = instants::later(now, wait);
        self.register();
    }

    fn keep_server_informed(&mut self, now: Instant) {
        if self.burst > 0 {
            self.burst = self.burst.saturating_sub(1);
            self.keepalive();
            return;
        }
        if self.next_keepalive.is_some_and(|due| now >= due) {
            self.next_keepalive = Some(instants::later(now, KEEPALIVE));
            self.keepalive();
        }
    }

    // Always plain: with its token a server takes it from any address, as some routers give each destination another.
    fn keepalive(&mut self) {
        let Some(home) = self.home else {
            return;
        };
        let Some(port) = home.server.port().checked_add(PORT_OFFSET) else {
            return;
        };
        self.proofs = self.proofs.wrapping_add(1);
        let message = self.tags.build_keepalive(self.user_hash, self.proofs);
        let route = ServerRoute { target: SocketAddr::from((*home.server.ip(), port)), key: 0 };
        self.actions.push(Action::Datagram(route, message.encode()));
    }
}
