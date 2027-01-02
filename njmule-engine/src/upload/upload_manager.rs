// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The clients that download from us: their sessions, the upload slots and the queue waiting for them, ordered by how
//! long each waited, its credits and the priority of its file. The slots share the upload budget in turn; a slot goes
//! back to the queue after about a part while others wait, or when its client leaves it idle. Bans, calling clients
//! back, UDP re-asks, source exchange and partial files wait for their ports.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use tokio::sync::mpsc::UnboundedSender;

use crate::api::file_comment::FileComment;
use crate::api::upload_priority::UploadPriority;
use crate::files::hash::ed2k;
use crate::peer::peer_link::{LinkHandle, LinkId};
use crate::peer::peer_software;
use crate::protocol::ed2k::client_messages::PartStatus;
use crate::protocol::ed2k::client_reasks::{self, Ack};
use crate::protocol::ed2k::file_description;
use crate::protocol::ed2k::hello::{self, Hello};
use crate::protocol::ed2k::low_id_messages::UdpCheckRequest;
use crate::protocol::ed2k::server_messages::LOW_ID_LIMIT;
use crate::protocol::ed2k::source_exchange::{self as exchange, BuddyOffer, ExtendedAnswer, ExtendedSource};
use crate::protocol::packet::Packet;
use crate::protocol::packet::packing;
use crate::upload::blocks;
use crate::upload::client_analyzer::{AnalyzerSummary, ClientAnalyzer, SourceStandings};
use crate::upload::credits::{self, Credits, CreditsSnapshot};
use crate::upload::power_share;
use crate::upload::queue_store::SavedSlot;
use crate::upload::repeat_chunk_guard::{self, RepeatChunkGuard};
use crate::upload::request_tracker::{Key, RequestTracker};
use crate::upload::upload_session::{Block, RecoveryAsked, Request, UploadSession, Visible};
use crate::upload::uploadable::Uploadable;
use crate::upload::wait_times::{self, WaitTimes, WaitTimesSnapshot};
use crate::util::ipv6;
use crate::util::rate_limit::{self, Refill};
use crate::util::rate_meter::{RateMeter, ShownRate};

/// Payload a slot gets before the client waits again, while others wait.
pub const SESSION_LIMIT: u64 = ed2k::PARTSIZE + 20_480;
/// Clients asking again for a file sooner than this are counted; at [`BAD_LIMIT`] they are banned.
pub const MIN_REQUEST_TIME: Duration = Duration::from_secs(600);
pub const BAD_LIMIT: u32 = 4;
pub const BAN_TIME: Duration = Duration::from_secs(2 * 3600);
/// Slots a client leaves without asking for data within [`IDLE_SLOTS_WINDOW`], at which it is banned.
pub const IDLE_SLOTS_LIMIT: u32 = 8;
pub const IDLE_SLOTS_WINDOW: Duration = Duration::from_secs(4 * 3600);
// Connections from an address dropped for asking for files we do not have, at which it is banned.
const UNKNOWN_FILES_DROPS: u32 = 2;
// A client not in the queue that asks over UDP is told the queue is full this close to its size.
const QUEUE_FULL_MARGIN: usize = 50;
// How often the request histories are purged.
const REQUESTS_PURGE: Duration = Duration::from_secs(60);
// A client asking for the sources of a rare file is answered every 40 minutes at most, of another every 160; answers
// above a few hundred bytes are packed.
const SX_RARE_INTERVAL: Duration = Duration::from_secs(40 * 60);
const SX_INTERVAL: Duration = Duration::from_secs(160 * 60);
const SX_RARE_SOURCES: usize = 50;
const SX_PACK_ABOVE: usize = 354;
/// A waiting client that does not ask again for this long is forgotten.
pub const PURGE_AFTER: Duration = Duration::from_secs(3600);
/// Clients of one address that may wait at once.
pub const MAX_WAITING_PER_IP: usize = 3;
pub const MIN_SLOTS: usize = 2;
pub const MAX_SLOTS: usize = 100;
/// Fallback slots open at once when neither an upload limit nor an upload capacity is configured.
pub const UNLIMITED_SLOTS: usize = 10;
/// How often the queue is served.
pub const TICK: Duration = Duration::from_millis(100);
/// While others wait, a slot goes back to the queue when its client asks for nothing this long.
pub const FIRST_REQUEST_WAIT: Duration = Duration::from_secs(15);
pub const IDLE_SLOT: Duration = Duration::from_secs(30);
/// File data a slot may have waiting in its connection before it gets more: a second's worth at its rate, at least
/// this. A client that reads slowly holds back only its own data, and the budget goes to the others.
pub const MIN_QUEUED: u64 = ed2k::EMBLOCKSIZE;
// Well below what a connection holds before it drops a peer that does not read.
const MAX_QUEUED: u64 = 4 << 20;
const WAITING_TIMEOUT: Duration = Duration::from_secs(40);
// Throttled slots may send nothing for a while; the client keeps its connection.
const SLOT_TIMEOUT: Duration = Duration::from_secs(300);
const CREDITS_SAVE: Duration = Duration::from_secs(13 * 60);
const RATE_SECONDS: usize = 5;
// Protocol byte, length and opcode before each payload.
const HEADER: u64 = 6;
const MIN_COMPRESSIBLE: u64 = 32;

/// What the uploads need from the preferences: the upload limit, 0 for none, the line's upload capacity used to size
/// automatic slots when no upload limit is set, optional maximum simultaneous slots and per-slot speed cap (0 for
/// automatic), how many clients may wait, whether queue waiting times are saved across restarts and brief
/// disconnections, whether the clients we call are reached obfuscated when they take it, and the friend served before
/// anyone else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub max_upload_kibps: u32,
    pub upload_capacity_kibps: u32,
    pub max_slots: usize,
    pub slot_speed_kibps: u32,
    pub queue_size: usize,
    pub save_wait_time: bool,
    pub obfuscation: bool,
    pub friend_slot: Option<[u8; 16]>,
}

/// A client whose turn came while it was not connected: we call it, obfuscated with its user hash when it takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call {
    pub user_hash: [u8; 16],
    pub address: SocketAddr,
    pub obfuscate_for: Option<[u8; 16]>,
}

/// A block read from its file at `path`, or why it could not be.
#[derive(Debug)]
pub struct BlockRead {
    pub link: LinkId,
    pub block: Block,
    pub path: PathBuf,
    pub packets: io::Result<Vec<Packet>>,
}

/// What a UDP re-ask is answered with, and the user hash that obfuscates the answer, when it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaskAnswer {
    pub packet: Packet,
    pub obfuscate_for: Option<[u8; 16]>,
}

/// Where the requests by name, the slots and the bytes sent of each file are counted.
pub trait FileCounts: Send {
    fn asked(&mut self, file: &[u8; 16]);
    fn accepted(&mut self, file: &[u8; 16]);
    fn sent(&mut self, file: &[u8; 16], bytes: u64);
}

/// A banned address, for IPv6 its /64, and the time left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ban {
    pub address: IpAddr,
    pub left: Duration,
}

/// A client of ours: waiting, or uploading with what it got in this slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadState {
    pub user_hash: [u8; 16],
    pub file: [u8; 16],
    /// None while it waits.
    pub sent: Option<u64>,
    /// Its address, with the port it listens on.
    pub address: SocketAddr,
    pub nick: Option<String>,
    /// Its program and version, as its hello tells them.
    pub software: String,
    /// Payload bytes per second its slot got of late; 0 while it waits.
    pub rate: u64,
    /// How long it waited for its slot, or has waited so far.
    pub waited: Duration,
}

type Priorities = Box<dyn Fn(&[u8; 16]) -> UploadPriority + Send>;
type PowerShared = Box<dyn Fn(&[u8; 16]) -> bool + Send>;

/// Our complete file of a hash.
pub use crate::upload::upload_session::Find;
/// The sources of a file we download, to tell clients asking for them: none for a file we do not download, the
/// sources of a running download (the list empty while it waits).
pub type Sources<'a> = &'a dyn Fn(&[u8; 16]) -> Option<Vec<exchange::ExtendedSource>>;

/// What clients that run Kad tell our Kad node over their upload connections, from their IPv4 address (in the order the
/// network gives it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KadRequest {
    /// The client confirms it reached our TCP port.
    Reached(u32),
    /// The client asks for the datagram of its UDP firewall test; `known` when it waits for or has an upload slot.
    UdpCheck { ip: u32, request: UdpCheckRequest, known: bool },
}

struct Client {
    user_hash: [u8; 16],
    ip: IpAddr,
    // The port it listens on, which tells its program apart from others at the address.
    port: u16,
    low_id: bool,
    // Whether it takes obfuscated connections.
    crypt: bool,
    // Where it takes UDP re-asks from, and their version.
    udp_port: u16,
    udp_version: u32,
    // We are calling it for its slot.
    connecting: bool,
    // A LowID we cannot call whose turn came while it was away: it gets a slot when it asks again.
    next_connect: bool,
    file: [u8; 16],
    // The connection it waits on.
    link: Option<LinkId>,
    wait_start: Instant,
    // Waiting time carried over from an earlier session or queue turn before a brief absence.
    carried_wait: Duration,
    // Whether we already checked for a saved waiting time for this queue entry.
    wait_restored: bool,
    // When it was last heard of, to forget it when it stops asking.
    last_ask: Instant,
    // Whether credits applied when it was last connected.
    trusted: bool,
    // What it told of itself when it first asked.
    hello: Hello,
    told: Told,
}

// What a client last told of the file it asks for: how many have it whole, and whether it has a part itself.
#[derive(Debug, Clone, Copy, Default)]
struct Told {
    complete_sources: Option<u32>,
    has_part: bool,
}

/// What the clients that wait for a file or get it told of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requesters {
    pub count: usize,
    /// Those with a part of the file.
    pub partial: u32,
    /// The clients with the whole file each of those that told knows.
    pub known_complete: Vec<u32>,
}

impl Requesters {
    /// The count in the middle, so that a few clients that tell wonders do not decide.
    pub fn complete_sources(&self) -> Option<u32> {
        let mut told = self.known_complete.clone();
        told.sort_unstable();
        told.get(told.len() / 2).copied()
    }
}

impl Client {
    fn waited(&self, now: Instant) -> Duration {
        self.carried_wait.saturating_add(now.saturating_duration_since(self.wait_start))
    }

    fn waited_until_last_ask(&self) -> Duration {
        self.carried_wait.saturating_add(self.last_ask.saturating_duration_since(self.wait_start))
    }
}

// Payload range of a requested block, credited to RepeatChunkGuard once its final packet leaves the socket.
#[derive(Clone, Copy)]
struct SentBlock {
    file: [u8; 16],
    file_size: u64,
    start: u64,
    end: u64,
}

// A packet to send and the file bytes it completes.
struct Item {
    packet: Packet,
    payload: u64,
    completed_block: Option<SentBlock>,
}

struct Slot {
    client: Client,
    link: LinkId,
    out: VecDeque<Item>,
    sent: u64,
    rate: Option<RateMeter>,
    // What of it left our queue, for the user: a slow client has minutes of data waiting there.
    gone: u64,
    shown: ShownRate,
    // Signed per-slot tick budget when a per-slot upload speed is configured; none otherwise.
    budget: Option<i64>,
    reading: bool,
    reading_size: u64,
    // The file it gets is a download of ours, still without some parts.
    partial: bool,
    // Whether the client asked for a block we have, and since when it has nothing to send.
    requested: bool,
    idle_since: Instant,
}

impl Slot {
    // Follows what left the queue, of which `queued` bytes still wait.
    fn follow(&mut self, queued: u64, clock: i64) {
        let gone = self.sent.saturating_sub(queued).max(self.gone);
        self.shown.add(gone.saturating_sub(self.gone), clock);
        self.gone = gone;
    }

    fn has_budget(&self) -> bool {
        self.budget.is_none_or(|left| left > 0)
    }
}

pub struct UploadManager {
    // When each client, by its address and the port it listens on, was last told sources.
    sources_answered: HashMap<(IpAddr, u16), Instant>,
    // What a firewalled client that asks for sources is offered, while we may be its Kad buddy.
    buddy_offer: Option<BuddyOffer>,
    sessions: HashMap<LinkId, UploadSession>,
    // The clients waiting for a slot, by user hash.
    waiting: IndexMap<[u8; 16], Client>,
    slots: Vec<Slot>,
    settings: Settings,
    // Bytes the slots may still send in this tick, signed so a packet larger than the remaining
    // allowance carries its debt into later ticks; none without a limit.
    budget: Option<i64>,
    refill: Refill,
    // The slot served first in the next round.
    turn: usize,
    reads: UnboundedSender<BlockRead>,
    credits: Credits,
    analyzer: ClientAnalyzer,
    // The clients we download from, while their behaviour counts.
    standings: SourceStandings,
    wait_times: WaitTimes,
    priorities: Priorities,
    power_shared: PowerShared,
    power_share_slot_percent: u32,
    next_credits_save: Option<Instant>,
    defer_credits_save: bool,
    pending_credits_save: Option<CreditsSnapshot>,
    pending_wait_times_save: Option<WaitTimesSnapshot>,
    // The start of the meters' clock.
    epoch: Instant,
    // Payload sent in this session, and its rate.
    sending: Option<RateMeter>,
    // Banned addresses, IPv6 ones by /64, until when.
    bans: HashMap<IpAddr, Instant>,
    requests: RequestTracker,
    repeat_chunks: RepeatChunkGuard,
    next_purge: Option<Instant>,
    // The clients to call, for the network.
    calls: Vec<Call>,
    // The requests of AICH recovery data, with the link to answer on.
    recoveries: Vec<(LinkHandle, RecoveryAsked)>,
    // What clients told our Kad node, for the network.
    kad_requests: Vec<KadRequest>,
    counts: Option<Box<dyn FileCounts>>,
    comments: Comments,
    // Whether the client with a user hash trades with us over `ed3k`, and so gets no slot here.
    over_ed3k: OverEd3k,
}

/// Whether the client with a user hash trades with us over `ed3k`.
pub type OverEd3k = Box<dyn Fn(&[u8; 16]) -> bool + Send>;

// Our comment of a shared file, which a client asking for it hears.
type Comments = Box<dyn Fn(&[u8; 16]) -> Option<FileComment> + Send>;

impl UploadManager {
    /// Blocks read go to `reads`, for [`Self::block_read`]; `credits` order the queue and count what is sent.
    pub fn new(reads: UnboundedSender<BlockRead>, credits: Credits, settings: Settings) -> Self {
        Self {
            sources_answered: HashMap::new(),
            buddy_offer: None,
            sessions: HashMap::new(),
            waiting: IndexMap::new(),
            slots: Vec::new(),
            settings,
            budget: (settings.max_upload_kibps > 0).then_some(0),
            refill: Refill::default(),
            turn: 0,
            reads,
            credits,
            analyzer: ClientAnalyzer::in_memory(),
            standings: SourceStandings::new(),
            wait_times: WaitTimes::in_memory(credits::system_clock()),
            priorities: Box::new(|_| UploadPriority::Auto),
            power_shared: Box::new(|_| false),
            power_share_slot_percent: power_share::DEFAULT_SLOT_PERCENT,
            next_credits_save: None,
            defer_credits_save: false,
            pending_credits_save: None,
            pending_wait_times_save: None,
            epoch: Instant::now(),
            sending: RateMeter::new(RATE_SECONDS),
            bans: HashMap::new(),
            requests: RequestTracker::new(MIN_REQUEST_TIME, IDLE_SLOTS_WINDOW),
            repeat_chunks: RepeatChunkGuard::new(),
            next_purge: None,
            calls: Vec::new(),
            recoveries: Vec::new(),
            kad_requests: Vec::new(),
            counts: None,
            comments: Box::new(|_| None),
            over_ed3k: Box::new(|_| false),
        }
    }

    /// Updates the manager's settings immediately so commands like setting the friend slot take effect before the next
    /// tick.
    pub fn set_settings(&mut self, settings: Settings) {
        let disabled_wait_times = self.settings.save_wait_time && !settings.save_wait_time;
        self.settings = settings;
        if disabled_wait_times {
            self.disable_wait_times();
        }
        if settings.max_upload_kibps == 0 {
            self.budget = None;
        } else if self.budget.is_none() {
            self.budget = Some(0);
        }
        for slot in &mut self.slots {
            if settings.slot_speed_kibps == 0 {
                slot.budget = None;
            } else if slot.budget.is_none() {
                slot.budget = Some(0);
            }
        }
    }

    /// Installs the persistent store for saved upload queue waiting times.
    /// Offers firewalled clients that ask for sources to be their Kad buddy, or no longer.
    pub fn set_buddy_offer(&mut self, offer: Option<BuddyOffer>) {
        self.buddy_offer = offer;
    }

    pub fn set_wait_times(&mut self, wait_times: WaitTimes) {
        self.wait_times = wait_times;
        if !self.settings.save_wait_time {
            self.disable_wait_times();
        }
    }

    /// Where our comments of the shared files come from; without it a client hears none.
    pub fn set_comments(&mut self, comments: impl Fn(&[u8; 16]) -> Option<FileComment> + Send + 'static) {
        self.comments = Box::new(comments);
    }

    /// Where the upload priority of a shared file comes from; without it every file is [`UploadPriority::Auto`].
    pub fn set_priorities(&mut self, priorities: impl Fn(&[u8; 16]) -> UploadPriority + Send + 'static) {
        self.priorities = Box::new(priorities);
    }

    /// Tells which shared files are currently actively PowerShared.
    pub fn set_power_shared(&mut self, power_shared: impl Fn(&[u8; 16]) -> bool + Send + 'static) {
        self.power_shared = Box::new(power_shared);
    }

    /// Sets the maximum share (percentage) of upload slots that PowerShare may occupy while
    /// normal-queue peers are waiting.
    pub fn set_power_share_slot_percent(&mut self, percent: u32) {
        self.power_share_slot_percent = percent.clamp(power_share::MIN_SLOT_PERCENT, power_share::MAX_SLOT_PERCENT);
    }

    /// Replaces the behavioural client analyzer (loaded from `clientanalyzer.met`).
    pub fn set_client_analyzer(&mut self, analyzer: ClientAnalyzer) {
        self.analyzer = analyzer;
    }

    /// Enables or disables behavioural queue scoring at runtime.
    pub fn set_client_analyzer_enabled(&mut self, enabled: bool) {
        self.analyzer.set_enabled(enabled);
    }

    pub fn analyzer(&self) -> &ClientAnalyzer {
        &self.analyzer
    }

    pub fn analyzer_mut(&mut self) -> &mut ClientAnalyzer {
        &mut self.analyzer
    }

    /// Tells what the clients we download from have for us, for their score.
    pub fn set_source_standings(&mut self, standings: SourceStandings) {
        self.standings = standings;
    }

    /// The behaviour of a client and its score in the queue, for the front ends.
    pub fn behaviour(&self, user_hash: &[u8; 16], now_unix: u64) -> Option<AnalyzerSummary> {
        self.analyzer.summary(user_hash, self.has_something_for_us(user_hash), now_unix)
    }

    fn has_something_for_us(&self, user_hash: &[u8; 16]) -> bool {
        self.standings.get(user_hash).is_some_and(|standing| standing.needed)
    }

    /// The files asked for, with what those that ask for them told.
    pub fn requesters(&self) -> HashMap<[u8; 16], Requesters> {
        let mut files: HashMap<[u8; 16], Requesters> = HashMap::new();
        for client in self.waiting.values().chain(self.slots.iter().map(|slot| &slot.client)) {
            let requesters = files.entry(client.file).or_default();
            requesters.count = requesters.count.saturating_add(1);
            requesters.partial = requesters.partial.saturating_add(u32::from(client.told.has_part));
            requesters.known_complete.extend(client.told.complete_sources);
        }
        files
    }

    /// The client with `user_hash` that waits for `file` or has a slot for it: whether its identity is trusted.
    pub fn requester_trusted(&self, user_hash: &[u8; 16], file: &[u8; 16]) -> Option<bool> {
        let slots = self.slots.iter().map(|slot| &slot.client);
        slots
            .chain(self.waiting.get(user_hash))
            .find(|client| client.user_hash == *user_hash && client.file == *file)
            .map(|client| client.trusted)
    }

    /// Counts the requests by name, the slots and the bytes sent of each file in `counts`.
    pub fn count_in(&mut self, counts: Box<dyn FileCounts>) {
        self.counts = Some(counts);
    }

    /// A client at `ip` asked again over UDP from `port`. One waiting for the file is told its place, with the parts we
    /// have to clients of UDP version 4 and up; anyone is told when we do not share the file, or when the queue is about
    /// full. A client we cannot tell apart from others at its address, waiting for another file or due for a slot it
    /// can only get over TCP is answered nothing, and so asks over TCP.
    pub fn reasked(
        &mut self,
        ip: IpAddr,
        port: u16,
        ping: &Packet,
        find: Find<'_>,
        now: Instant,
    ) -> Option<ReaskAnswer> {
        if self.is_banned(ip, now) {
            return None;
        }
        let hash = client_reasks::Ping::file(ping).ok()?;
        let waiting = self.waiting_at(ip, port);
        let key = waiting.and_then(|user_hash| self.waiting.get(&user_hash)).filter(|client| client.crypt);
        let key = key.map(|client| client.user_hash);
        if find(&hash).is_none() {
            return Some(ReaskAnswer { packet: client_reasks::file_not_found(), obfuscate_for: key });
        }
        let Some(user_hash) = waiting else {
            // Its user hash unknown, the answer goes plain.
            let full = self.waiting.len().saturating_add(QUEUE_FULL_MARGIN) > self.settings.queue_size;
            return full.then(|| ReaskAnswer { packet: client_reasks::queue_full(), obfuscate_for: None });
        };
        let client = self.waiting.get(&user_hash)?;
        if client.file != hash || client.next_connect {
            return None;
        }
        let (client_port, version, trusted, prev_ask) =
            (client.port, client.udp_version, client.trusted, client.last_ask);
        let interval_secs = now.saturating_duration_since(prev_ask).as_secs();
        self.analyzer.record_reask(user_hash, trusted, interval_secs, unix_now());
        if self.requests.asked(Key { ip, port: client_port }, hash, now) >= BAD_LIMIT
            && !self.has_friend_slot(&user_hash, trusted)
        {
            self.ban(ip, now, "asked again too often");
            return None;
        }
        let told = client_reasks::Ping::decode(ping, version).ok();
        if let Some(client) = self.waiting.get_mut(&user_hash) {
            client.last_ask = now;
            if let Some(told) = told {
                client.told = Told {
                    complete_sources: (version > 2).then_some(told.complete_sources),
                    has_part: told.parts.parts.contains(&true),
                };
            }
        }
        // Our shared files are complete.
        let parts = (version > 3).then_some(PartStatus::COMPLETE);
        let rank = u32::try_from(self.rank_of(&user_hash, now).unwrap_or(1)).unwrap_or(u32::MAX);
        let packet = Ack { parts, rank }.encode(version).ok()?;
        Some(ReaskAnswer { packet, obfuscate_for: key })
    }

    // The client waiting at this address and UDP port; none when it is not the only one there.
    fn waiting_at(&self, ip: IpAddr, port: u16) -> Option<[u8; 16]> {
        let mut found = None;
        for client in self.waiting.values().filter(|client| client.ip == ip && client.udp_port == port) {
            if found.is_some() {
                return None;
            }
            found = Some(client.user_hash);
        }
        found
    }

    pub fn credits(&self) -> &Credits {
        &self.credits
    }

    pub fn credits_mut(&mut self) -> &mut Credits {
        &mut self.credits
    }

    /// Defers periodic `clients.met` saves in [`Self::tick`] so the caller can write them off the engine's task via
    /// [`Self::take_credits_save`].
    pub fn defer_credits_save(&mut self) {
        self.defer_credits_save = true;
    }

    /// Takes a pending periodic `clients.met` snapshot when [`Self::defer_credits_save`] is enabled.
    pub fn take_credits_save(&mut self) -> Option<CreditsSnapshot> {
        self.pending_credits_save.take()
    }

    /// Marks credits dirty again when a deferred background write failed.
    pub fn restore_credits_dirty(&mut self) {
        self.credits.mark_dirty();
    }

    /// Takes a pending `upload_wait_times.dat` snapshot when deferred saving is enabled.
    pub fn take_wait_times_save(&mut self) -> Option<WaitTimesSnapshot> {
        self.pending_wait_times_save.take()
    }

    /// Marks saved wait times dirty again when a deferred background write failed.
    pub fn restore_wait_times_dirty(&mut self) {
        self.wait_times.mark_dirty();
    }

    /// Called once a connection finishes secure identification successfully: marks its session trusted and restores any
    /// saved queue waiting time that was held back while verification was pending.
    pub fn identified(&mut self, link: LinkId) {
        let mut verified_hash = None;
        if let Some(session) = self.sessions.get_mut(&link) {
            session.set_trusted(true);
            verified_hash = Some(session.user_hash());
        }
        for slot in &mut self.slots {
            if slot.link == link {
                slot.client.trusted = true;
                verified_hash = Some(slot.client.user_hash);
            }
        }
        if let Some(user_hash) = verified_hash {
            self.analyzer.merge_verified(user_hash, unix_now());
        }
        let target = self
            .waiting
            .values()
            .find(|client| client.link == Some(link))
            .map(|client| (client.user_hash, client.ip, client.wait_restored));
        if let Some((user_hash, ip, wait_restored)) = target {
            let restored = if !wait_restored { self.restore_wait(&user_hash, ip, true) } else { None };
            if let Some(client) = self.waiting.get_mut(&user_hash) {
                client.trusted = true;
                client.wait_restored = true;
                if let Some(saved) = restored {
                    client.carried_wait = client.carried_wait.saturating_add(saved).min(wait_times::MAX_WAITED);
                }
            }
        }
    }

    /// Clients waiting for a slot.
    pub fn waiting_count(&self) -> usize {
        self.waiting.len()
    }

    /// Clients with a slot.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Payload bytes sent in this session.
    pub fn uploaded(&self) -> u64 {
        self.sending.as_ref().map_or(0, RateMeter::total)
    }

    /// Payload bytes per second sent of late.
    pub fn rate(&mut self, now: Instant) -> u64 {
        let clock = self.clock(now);
        self.sending.as_mut().map_or(0, |meter| meter.rate(clock))
    }

    /// The banned addresses with the time left.
    pub fn bans(&self, now: Instant) -> Vec<Ban> {
        self.bans
            .iter()
            .map(|(address, until)| Ban { address: *address, left: until.saturating_duration_since(now) })
            .filter(|ban| !ban.left.is_zero())
            .collect()
    }

    /// Lifts the ban on `ip`, for IPv6 on its /64; false when it was not banned.
    pub fn unban(&mut self, ip: IpAddr) -> bool {
        self.bans.remove(&ipv6::network(ip)).is_some()
    }

    /// Whether `ip` is banned, with the rest of its /64 for IPv6.
    pub fn is_banned(&self, ip: IpAddr, now: Instant) -> bool {
        self.bans.get(&ipv6::network(ip)).is_some_and(|until| now < *until)
    }

    /// Bans `ip` for [`BAN_TIME`]. Clients waiting from it leave the queue; a slot it holds runs to its end, as other
    /// clients may share the address.
    pub fn ban(&mut self, ip: IpAddr, now: Instant, reason: &str) {
        tracing::debug!("Banning {ip}: {reason}");
        let banned = ipv6::network(ip);
        self.bans.insert(banned, now.checked_add(BAN_TIME).unwrap_or(now));
        for slot in &self.slots {
            if ipv6::network(slot.client.ip) == banned {
                self.wait_times.remove(&slot.client.user_hash);
            }
        }
        let gone: Vec<[u8; 16]> = self
            .waiting
            .values()
            .filter(|client| ipv6::network(client.ip) == banned)
            .map(|client| client.user_hash)
            .collect();
        for user_hash in gone {
            self.wait_times.remove(&user_hash);
            if let Some(link) = self.waiting.shift_remove(&user_hash).and_then(|client| client.link)
                && !self.slots.iter().any(|slot| slot.link == link)
                && let Some(session) = self.sessions.get(&link)
            {
                session.link().close();
            }
        }
        self.wait_times.remove_ip(banned);
    }

    /// Ends the uploads to and drops the waiting clients at the addresses `refused` takes; answers how many.
    pub fn drop_clients(&mut self, refused: &dyn Fn(IpAddr) -> bool) -> usize {
        let mut dropped = 0usize;
        let gone: Vec<(LinkId, [u8; 16])> = self
            .slots
            .iter()
            .filter(|slot| refused(slot.client.ip))
            .map(|slot| (slot.link, slot.client.user_hash))
            .collect();
        for (link, user_hash) in gone {
            self.wait_times.remove(&user_hash);
            self.slots.retain(|slot| slot.link != link);
            if let Some(session) = self.sessions.get(&link) {
                session.link().close();
            }
            dropped = dropped.saturating_add(1);
        }
        let waiting: Vec<[u8; 16]> =
            self.waiting.values().filter(|client| refused(client.ip)).map(|client| client.user_hash).collect();
        for user_hash in waiting {
            self.wait_times.remove(&user_hash);
            if let Some(link) = self.waiting.shift_remove(&user_hash).and_then(|client| client.link)
                && let Some(session) = self.sessions.get(&link)
            {
                session.link().close();
            }
            dropped = dropped.saturating_add(1);
        }
        dropped
    }

    /// Slots and waiting clients, for diagnostics.
    pub fn describe(&self) -> String {
        let called = self.waiting.values().filter(|client| client.next_connect).count();
        let mut text = format!(
            "waiting {}, {called} called when they ask, {} source answers",
            self.waiting.len(),
            self.sources_answered.len()
        );
        for slot in &self.slots {
            let pending = self.sessions.get(&slot.link).is_some_and(UploadSession::has_pending_blocks);
            text.push_str(&format!(
                "\nslot out {}{}{} payload {}",
                slot.out.len(),
                if slot.reading { " reading" } else { "" },
                if pending { " pending" } else { "" },
                slot.sent
            ));
        }
        text
    }

    /// The clients to call for their slots, since asked last.
    pub fn take_calls(&mut self) -> Vec<Call> {
        std::mem::take(&mut self.calls)
    }

    /// The clients with a slot that can be called again after a restart.
    pub fn saved_slots(&self) -> Vec<SavedSlot> {
        let clients = self.slots.iter().map(|slot| &slot.client).filter(|client| !client.low_id && client.port != 0);
        clients
            .map(|client| SavedSlot {
                address: SocketAddr::new(client.ip, client.port),
                file: client.file,
                hello: client.hello.clone(),
            })
            .collect()
    }

    /// Calls the clients that had a slot when njMule stopped, as many as slots are free, for a file we still share.
    pub fn recall(&mut self, saved: Vec<SavedSlot>, find: Find<'_>, now: Instant) {
        for SavedSlot { address, file, hello } in saved {
            let user_hash = hello.user_hash;
            let known = self.waiting.contains_key(&user_hash)
                || self.slots.iter().any(|slot| slot.client.user_hash == user_hash);
            if known
                || self.is_banned(address.ip(), now)
                || (self.over_ed3k)(&user_hash)
                || !find(&file).is_some_and(|file| file.is_shareable())
            {
                continue;
            }
            if !self.can_open_slot(false, now) {
                return;
            }
            let client = Client {
                user_hash,
                ip: address.ip(),
                port: address.port(),
                low_id: false,
                crypt: hello.misc_options2() & hello::MISC2_SUPPORTS_CRYPT != 0,
                udp_port: hello.udp_port(),
                udp_version: hello.udp_version(),
                connecting: false,
                next_connect: false,
                file,
                link: None,
                wait_start: now,
                carried_wait: Duration::ZERO,
                wait_restored: false,
                last_ask: now,
                trusted: false,
                hello,
                told: Told::default(),
            };
            self.waiting.insert(user_hash, client);
            self.call(&user_hash);
        }
    }

    /// The requests of AICH recovery data since asked last, each to answer on its link with
    /// [`recovery_answer`](crate::upload::upload_session::recovery_answer).
    pub fn take_recoveries(&mut self) -> Vec<(LinkHandle, RecoveryAsked)> {
        std::mem::take(&mut self.recoveries)
    }

    /// What clients told our Kad node, since asked last.
    pub fn take_kad_requests(&mut self) -> Vec<KadRequest> {
        std::mem::take(&mut self.kad_requests)
    }

    /// Whether a client at `ip` waits in our queue or has a slot.
    pub fn knows(&self, ip: IpAddr) -> bool {
        self.slots.iter().any(|slot| slot.client.ip == ip) || self.waiting.values().any(|client| client.ip == ip)
    }

    /// A client we called answered our hello over `link`: its slot, when it is the client we called.
    pub fn called(&mut self, user_hash: [u8; 16], link: &LinkHandle, peer: &Hello, trusted: bool, now: Instant) {
        let Some(client) = self.waiting.get_mut(&user_hash) else {
            link.close();
            return;
        };
        client.connecting = false;
        if peer.user_hash != user_hash {
            tracing::debug!("{} answered our call with another user hash", link.remote());
            link.close();
            return;
        }
        let mut session = UploadSession::new(link.clone(), peer.clone());
        session.set_trusted(trusted);
        self.sessions.insert(link.id(), session);
        if let Some(mut client) = self.waiting.shift_remove(&user_hash) {
            client.link = Some(link.id());
            client.trusted = trusted;
            self.open(client, link.id(), now);
        }
    }

    /// A client we called could not be reached, or left before its hello: it leaves the queue, keeping its waiting
    /// time up to its last ask when wait-time saving is enabled.
    pub fn call_failed(&mut self, user_hash: [u8; 16], reason: &str) {
        self.call_failed_at(user_hash, reason, Instant::now());
    }

    pub fn call_failed_at(&mut self, user_hash: [u8; 16], reason: &str, now: Instant) {
        if self.waiting.get(&user_hash).is_some_and(|client| client.connecting) {
            tracing::debug!("Cannot reach a client for its slot: {reason}");
            if let Some(client) = self.waiting.shift_remove(&user_hash)
                && !self.is_banned(client.ip, now)
            {
                self.remember_client(&client, true, now);
            }
        }
    }

    /// The clients with a slot, then the waiting ones from the best score down.
    pub fn uploads(&mut self, now: Instant) -> Vec<UploadState> {
        let clock = self.clock(now);
        let mut all: Vec<UploadState> = self
            .slots
            .iter_mut()
            .map(|slot| {
                let queued = self.sessions.get(&slot.link).map_or(0, |session| session.link().queued_data());
                slot.follow(queued, clock);
                let rate = slot.shown.rate(clock);
                state(&slot.client, Some(slot.gone), rate, now)
            })
            .collect();
        let scoring = Scoring::new(self, now);
        let mut waiting: Vec<(&Client, (u8, f64))> =
            self.waiting.values().map(|client| (client, scoring.rank_key(client))).collect();
        waiting.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| b.1.1.total_cmp(&a.1.1)));
        all.extend(waiting.into_iter().map(|(client, _)| state(client, None, 0, now)));
        all
    }

    /// The place in the queue of the client waiting with `user_hash`.
    pub fn rank_of(&self, user_hash: &[u8; 16], now: Instant) -> Option<usize> {
        self.waiting.get(user_hash).map(|client| self.rank(client, now))
    }

    /// A packet of a link's upload side, whose client greeted us as `peer`; `trusted` when credits apply to it.
    #[allow(clippy::too_many_arguments)]
    pub fn received(
        &mut self,
        link: &LinkHandle,
        peer: &Hello,
        trusted: bool,
        packet: &Packet,
        ours: &Hello,
        find: Find<'_>,
        visible: Visible<'_>,
        sources: Sources<'_>,
        now: Instant,
    ) {
        if !self.sessions.contains_key(&link.id()) && self.is_banned(link.remote().ip(), now) {
            return;
        }
        let session = self.sessions.entry(link.id()).or_insert_with(|| UploadSession::new(link.clone(), peer.clone()));
        session.set_trusted(trusted);
        match session.received(packet, ours, find, visible) {
            Ok(Some(Request::Upload(file))) => self.requested(link.id(), file, now),
            Ok(Some(Request::Named(file))) => {
                if let Some(counts) = &mut self.counts {
                    counts.asked(&file);
                }
                self.tell_comment(link.id(), &file);
            }
            Ok(Some(Request::Blocks)) => self.blocks_requested(link.id(), find, now),
            Ok(Some(Request::Sources(request))) => self.answer_sources(link.id(), &request, ours, find, sources, now),
            Ok(Some(Request::Reached)) => {
                if let IpAddr::V4(ip) = link.remote().ip() {
                    self.kad_requests.push(KadRequest::Reached(u32::from(ip)));
                }
            }
            Ok(Some(Request::UdpCheck(request))) => {
                let from = link.remote().ip();
                if let IpAddr::V4(ip) = from {
                    let known = self.knows(from);
                    self.kad_requests.push(KadRequest::UdpCheck { ip: u32::from(ip), request, known });
                }
            }
            Ok(Some(Request::Recovery(asked))) => self.recoveries.push((link.clone(), asked)),
            Ok(Some(Request::Stopped)) => self.slot_gone(link.id()),
            Ok(Some(Request::FileGone)) => {
                tracing::debug!("{} asked for blocks of a file we no longer share", link.remote());
                self.end_slot(link.id());
            }
            Ok(Some(Request::Misbehaved)) => {
                link.close();
                self.ban(link.remote().ip(), now, "changed its user hash");
            }
            Ok(Some(Request::UnknownFiles)) => {
                let ip = link.remote().ip();
                if self.requests.unknown_files(ip, now) >= UNKNOWN_FILES_DROPS {
                    self.ban(ip, now, "asked for files we do not have again and again");
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::debug!("Bad packet from {}: {e}", link.remote());
                link.close();
            }
        }
    }

    /// The connection of a link closed.
    pub fn closed(&mut self, link: LinkId) {
        let removed = self.sessions.remove(&link);
        let trusted = removed.as_ref().map(UploadSession::is_trusted);
        if let Some(session) = &removed
            && !session.is_trusted()
        {
            self.analyzer.discard_session(&session.user_hash());
        }
        self.slot_gone(link);
        for client in self.waiting.values_mut().filter(|client| client.link == Some(link)) {
            client.trusted = trusted.unwrap_or(client.trusted);
            client.link = None;
        }
    }

    /// Ends the uploads, saving the credits and any queued waiting times.
    pub fn close(&mut self) {
        self.close_at(Instant::now());
    }

    pub fn close_at(&mut self, now: Instant) {
        for slot in self.slots.drain(..) {
            if let Some(session) = self.sessions.get(&slot.link) {
                session.link().close();
            }
        }
        let waiting: Vec<Client> = self.waiting.drain(..).map(|(_, client)| client).collect();
        if self.settings.save_wait_time {
            for client in &waiting {
                if !self.is_banned(client.ip, now) {
                    self.remember_client(client, false, now);
                }
            }
        }
        self.wait_times.save_with(&[], self.settings.queue_size, false);
        self.credits.save();
        if let Err(e) = self.analyzer.save(unix_now()) {
            tracing::warn!("Cannot save {}: {e}", crate::upload::client_analyzer::FILE_NAME);
        }
    }

    /// Tells clients that trade with us over `ed3k`, whose upload requests are not taken here.
    pub fn set_over_ed3k(&mut self, over_ed3k: OverEd3k) {
        self.over_ed3k = over_ed3k;
    }

    /// Bytes uploaded over `ed3k` within the same limit.
    pub fn sent_over_ed3k(&mut self, bytes: u64, now: Instant) {
        if let Some(budget) = &mut self.budget {
            *budget = budget.saturating_sub(i64::try_from(bytes).unwrap_or(i64::MAX));
        }
        let at = self.clock(now);
        if let Some(meter) = &mut self.sending {
            meter.add(bytes, at);
        }
    }

    /// One step of the queue: the budget renewed, slots fed, ended and filled.
    pub fn tick(&mut self, settings: Settings, find: Find<'_>, now: Instant) {
        let disabled_wait_times = self.settings.save_wait_time && !settings.save_wait_time;
        self.settings = settings;
        if disabled_wait_times {
            self.disable_wait_times();
        }
        let elapsed = self.refill.elapsed(now, TICK);
        self.budget = refill_budget(self.budget, settings.max_upload_kibps, elapsed);
        for slot in &mut self.slots {
            slot.budget = refill_budget(slot.budget, settings.slot_speed_kibps, elapsed);
        }
        self.bans.retain(|_, until| now < *until);
        let expired: Vec<[u8; 16]> = self
            .waiting
            .values()
            .filter(|client| {
                now.saturating_duration_since(client.last_ask) > PURGE_AFTER || find(&client.file).is_none()
            })
            .map(|client| client.user_hash)
            .collect();
        for user_hash in expired {
            if let Some(client) = self.waiting.shift_remove(&user_hash)
                && !self.is_banned(client.ip, now)
            {
                self.remember_client(&client, true, now);
            }
        }
        let clock = self.clock(now);
        for slot in &mut self.slots {
            let queued = self.sessions.get(&slot.link).map_or(0, |session| session.link().queued_data());
            slot.follow(queued, clock);
        }
        // Spend the refreshed tick budget first so slots whose buffer drains start reading the next block in this tick.
        self.send(now);
        let waiting = !self.waiting.is_empty();
        let friend = self.settings.friend_slot;
        let mut requeued = Vec::new();
        let mut idle = Vec::new();
        for at in 0..self.slots.len() {
            let limit_reached = self.slots.get(at).is_some_and(|slot| self.session_limit_reached(slot));
            if !limit_reached {
                self.read(at, find, now);
            }
            let Some(slot) = self.slots.get_mut(at) else {
                continue;
            };
            let trusted = self.sessions.get(&slot.link).map_or(slot.client.trusted, UploadSession::is_trusted);
            let friend_slot = trusted && friend == Some(slot.client.user_hash);
            let busy = slot.reading
                || !slot.out.is_empty()
                || self
                    .sessions
                    .get(&slot.link)
                    .is_some_and(|session| session.has_pending_blocks() || session.link().queued_data() > 0);
            let wait = if slot.requested { IDLE_SLOT } else { FIRST_REQUEST_WAIT };
            if limit_reached && slot.out.is_empty() && !slot.reading {
                requeued.push(slot.link);
            } else if busy {
                slot.idle_since = now;
            } else if waiting && now.saturating_duration_since(slot.idle_since) > wait {
                // A client that holds a slot without asking for data we have keeps others waiting.
                tracing::debug!("A client left its upload slot idle");
                requeued.push(slot.link);
                if !slot.requested {
                    idle.push((Key { ip: slot.client.ip, port: slot.client.port }, friend_slot));
                }
            }
        }
        for link in requeued {
            self.requeue(link, now);
        }
        // Taking slots and asking for nothing, over and over, keeps others from them: the client is banned.
        for (key, friend_slot) in idle {
            if self.requests.idle_slot(key, now) >= IDLE_SLOTS_LIMIT && !friend_slot {
                self.ban(key.ip, now, "took slots and asked for nothing");
            }
        }
        let purge_at = *self.next_purge.get_or_insert(now);
        if now >= purge_at {
            self.next_purge = now.checked_add(REQUESTS_PURGE);
            self.requests.purge(now);
            self.repeat_chunks.prune(now);
            // An answer older than the longest wait no longer holds anyone back.
            self.sources_answered.retain(|_, at| now.saturating_duration_since(*at) < SX_INTERVAL);
        }
        self.fill_slots(now);
        let save_at = *self.next_credits_save.get_or_insert(now.checked_add(CREDITS_SAVE).unwrap_or(now));
        if now >= save_at {
            self.next_credits_save = now.checked_add(CREDITS_SAVE);
            if self.defer_credits_save {
                if let Some(snapshot) = self.credits.take_save() {
                    self.pending_credits_save = Some(snapshot);
                }
            } else {
                self.credits.save();
            }
            self.save_wait_times_periodic(now);
            if let Err(e) = self.analyzer.save(unix_now()) {
                tracing::warn!("Cannot save {}: {e}", crate::upload::client_analyzer::FILE_NAME);
            }
        }
    }

    /// A block read for a slot: its packets go out within what the budget of this tick has left. A file renamed, or a
    /// download completed, since the block was asked for is read where it is now.
    pub fn block_read(&mut self, read: BlockRead, find: Find<'_>, now: Instant) {
        let Some(at) = self.slots.iter().position(|slot| slot.link == read.link) else {
            return;
        };
        let packets = match read.packets {
            Ok(packets) => packets,
            Err(e) => {
                let moved = find(&read.block.file)
                    .filter(|file| file.data != read.path && file.has(read.block.start, read.block.end));
                match moved {
                    Some(file) => self.spawn_read(at, file, read.block),
                    None => {
                        tracing::warn!("Cannot read a block for an upload: {e}");
                        self.end_slot(read.link);
                    }
                }
                return;
            }
        };
        let Some(slot) = self.slots.get_mut(at) else {
            return;
        };
        slot.reading = false;
        let completed = SentBlock {
            file: read.block.file,
            file_size: slot.reading_size,
            start: read.block.start,
            end: read.block.end,
        };
        let length = read.block.end.saturating_sub(read.block.start);
        slot.out.extend(split_payload(packets, length, completed));
        // At once: waiting for the next tick would cap each slot at a block a tick, whatever the line.
        self.send(now);
        self.read(at, find, now);
    }

    // The client asks for an upload of `file`: a slot when one is free and nobody waits, else a place in the queue.
    fn requested(&mut self, link: LinkId, file: [u8; 16], now: Instant) {
        let Some(session) = self.sessions.get(&link) else {
            return;
        };
        let (user_hash, ip, trusted) = (session.user_hash(), session.link().remote().ip(), session.is_trusted());
        let port = session.peer().tcp_port;
        if self.is_banned(ip, now) || (self.over_ed3k)(&user_hash) {
            return;
        }
        let now_unix = unix_now();
        if self.analyzer.is_enabled()
            && self.analyzer.is_corrupt_sender(&user_hash, now_unix)
            && !self.has_friend_slot(&user_hash, trusted)
        {
            self.ban(ip, now, "remembered as a corrupt data sender");
            if let Some(session) = self.sessions.get(&link) {
                session.link().close();
            }
            return;
        }
        if trusted && let Some(credit) = self.credits.get(&user_hash) {
            self.analyzer.seed_from_credits(user_hash, credit.uploaded, credit.downloaded, now_unix);
        }
        let request = session.told(&file);
        let parts = request.and_then(|request| request.parts.as_ref());
        let told = Told {
            complete_sources: request.and_then(|request| request.complete_sources),
            has_part: parts.is_some_and(|parts| parts.parts.contains(&true)),
        };
        let claims_all = parts.is_some_and(PartStatus::claims_all);
        if claims_all || self.standings.get(&user_hash).is_some_and(|standing| standing.complete.contains(&file)) {
            self.analyzer.record_file_faker(user_hash, trusted, now_unix);
        } else {
            self.analyzer.record_honest_request(&user_hash, now_unix);
        }
        let holds_slot = self.slots.iter().any(|slot| slot.client.user_hash == user_hash);
        if self.waiting.get(&user_hash).is_some_and(|client| client.ip != ip)
            || self.slots.iter().any(|slot| slot.client.user_hash == user_hash && slot.client.ip != ip)
        {
            tracing::debug!("{ip} claims the user hash of a client from elsewhere");
            return;
        }
        // A client asking for the same file again too soon, with no slower ask between, is banned unless it holds the
        // friend slot, also when it left the queue meanwhile; a slot it holds runs on.
        if self.requests.asked(Key { ip, port }, file, now) >= BAD_LIMIT && !self.has_friend_slot(&user_hash, trusted) {
            self.ban(ip, now, "asked again too often");
            if !holds_slot && let Some(session) = self.sessions.get(&link) {
                session.link().close();
            }
            return;
        }
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.client.user_hash == user_hash) {
            // Already uploading to it, maybe over a new connection or for another file.
            slot.link = link;
            slot.client.file = file;
            slot.client.told = told;
            if let Some(session) = self.sessions.get_mut(&link) {
                session.link().set_timeout(SLOT_TIMEOUT);
                session.accept();
            }
            return;
        }
        if let Some(client) = self.waiting.get(&user_hash) {
            let interval_secs = now.saturating_duration_since(client.last_ask).as_secs();
            let needs_restore = trusted && !client.wait_restored;
            let restored = if needs_restore { self.restore_wait(&user_hash, ip, true) } else { None };
            self.analyzer.record_reask(user_hash, trusted, interval_secs, now_unix);
            let next_connect = if let Some(client) = self.waiting.get_mut(&user_hash) {
                client.last_ask = now;
                client.link = Some(link);
                client.file = file;
                client.told = told;
                client.trusted = trusted;
                if needs_restore {
                    client.wait_restored = true;
                    if let Some(saved) = restored {
                        client.carried_wait = client.carried_wait.saturating_add(saved).min(wait_times::MAX_WAITED);
                    }
                }
                client.next_connect
            } else {
                false
            };
            if next_connect && self.can_open_slot(true, now) {
                if let Some(client) = self.waiting.shift_remove(&user_hash) {
                    self.open(client, link, now);
                }
            } else {
                self.tell_rank(link, &user_hash, now);
            }
            return;
        }
        let same_ip = self.waiting.values().filter(|client| client.ip == ip).count();
        if (self.waiting.len() >= self.settings.queue_size && !self.has_friend_slot(&user_hash, trusted))
            || same_ip >= MAX_WAITING_PER_IP
        {
            return;
        }
        let low_id = session.peer().client_id != 0 && session.peer().client_id < 0x0100_0000;
        let crypt = session.peer().misc_options2() & hello::MISC2_SUPPORTS_CRYPT != 0;
        let (udp_port, udp_version) = (session.peer().udp_port(), session.peer().udp_version());
        let peer_hello = session.peer().clone();
        let immediate_slot = self.waiting.is_empty() && self.can_open_slot(false, now);
        let (carried_wait, wait_restored) = if immediate_slot {
            (Duration::ZERO, true)
        } else if trusted {
            (self.restore_wait(&user_hash, ip, true).unwrap_or(Duration::ZERO), true)
        } else {
            (Duration::ZERO, false)
        };
        let client = Client {
            user_hash,
            ip,
            port,
            low_id,
            crypt,
            udp_port,
            udp_version,
            connecting: false,
            next_connect: false,
            file,
            link: Some(link),
            wait_start: now,
            carried_wait,
            wait_restored,
            last_ask: now,
            trusted,
            hello: peer_hello,
            told,
        };
        if immediate_slot {
            self.open(client, link, now);
            return;
        }
        self.waiting.insert(user_hash, client);
        self.tell_rank(link, &user_hash, now);
    }

    fn tell_rank(&self, link: LinkId, user_hash: &[u8; 16], now: Instant) {
        let rank = self.rank_of(user_hash, now).unwrap_or(1);
        if let Some(session) = self.sessions.get(&link) {
            session.send_rank(u32::try_from(rank).unwrap_or(u32::MAX));
        }
    }

    // A client that asked for the file on this connection is told its other sources: those of our download, else the
    // clients that wait for or download it from us, not more often than a rare file needs. Firewalled and IPv6 sources
    // only the extended way, LAN and loopback ones only within the client's network.
    fn answer_sources(
        &mut self,
        id: LinkId,
        request: &exchange::Request,
        ours: &Hello,
        find: Find<'_>,
        sources: Sources<'_>,
        now: Instant,
    ) {
        let Some(session) = self.sessions.get(&id) else {
            return;
        };
        let ip = session.link().remote().ip();
        if !session.asked(&request.file) || self.is_banned(ip, now) || request.version < 1 {
            return;
        }
        if !find(&request.file).is_some_and(|file| file.is_shareable()) {
            return;
        }
        let trusted = session.is_trusted();
        let peer = session.peer().clone();
        let downloaded = sources(&request.file);
        let mut told = downloaded.clone().unwrap_or_default();
        let rare = downloaded.is_some() && told.len() <= SX_RARE_SOURCES;
        let asker = (ip, peer.tcp_port);
        let wait = if rare { SX_RARE_INTERVAL } else { SX_INTERVAL };
        if self.sources_answered.get(&asker).is_some_and(|at| now.saturating_duration_since(*at) < wait) {
            self.analyzer.record_fast_xs(peer.user_hash, trusted, unix_now());
            return;
        }
        if told.is_empty() {
            told = self.uploaders(&request.file);
        }
        let extended = peer.supports_extended_source_exchange() && ours.supports_extended_source_exchange();
        told.retain(|ExtendedSource { source, .. }| {
            source.user_hash != Some(peer.user_hash)
                && if source.ip == 0 { extended } else { crate::download::download_manager::passes_on(source.ip, ip) }
        });
        let offer = self.buddy_offer.filter(|_| extended && wants_buddy(&peer, ip));
        if told.is_empty() && offer.is_none() {
            return;
        }
        self.sources_answered.insert(asker, now);
        told.truncate(exchange::MAX_SOURCES.saturating_sub(usize::from(offer.is_some())));
        let answer = if extended {
            ExtendedAnswer { file: request.file, sources: told, offer }.encode(peer.supports_extxs_skiptags())
        } else {
            let sources = told.iter().map(|told| told.source).collect();
            exchange::Answer { version: request.version.min(exchange::VERSION), file: request.file, sources }.encode()
        };
        let Ok(answer) = answer else {
            return;
        };
        let answer =
            if answer.length() > SX_PACK_ABOVE { packing::pack(answer.clone()).unwrap_or(answer) } else { answer };
        if let Some(session) = self.sessions.get(&id) {
            session.link().send(answer);
        }
    }

    // The clients waiting for or downloading the file from us, which a client asking for sources may be told.
    fn uploaders(&self, file: &[u8; 16]) -> Vec<ExtendedSource> {
        self.waiting
            .values()
            .chain(self.slots.iter().map(|slot| &slot.client))
            .filter(|client| client.file == *file)
            .filter_map(|client| match client.ip {
                IpAddr::V4(ip) if client.low_id => ExtendedSource::firewalled(&client.hello, ip),
                _ if client.low_id => None,
                IpAddr::V4(ip) => Some(
                    exchange::Source {
                        ip: u32::from(ip),
                        low_id: 0,
                        port: client.port,
                        server_ip: 0,
                        server_port: 0,
                        user_hash: Some(client.user_hash),
                        crypt_options: 0,
                        ipv6: None,
                    }
                    .into(),
                ),
                IpAddr::V6(ip) if ipv6::is_public(&ip) => {
                    Some(exchange::Source::ipv6_only(ip, client.port, Some(client.user_hash)).into())
                }
                IpAddr::V6(_) => None,
            })
            .collect()
    }

    // A client that takes comments hears ours on a file it asks for, once a connection.
    fn tell_comment(&mut self, link: LinkId, file: &[u8; 16]) {
        let Some(session) = self.sessions.get_mut(&link) else {
            return;
        };
        if !session.comment_once(file) {
            return;
        }
        if let Some(comment) = (self.comments)(file) {
            match file_description::encode(&comment) {
                Ok(packet) => {
                    session.link().send(packet);
                }
                Err(e) => tracing::debug!("Cannot tell our comment: {e}"),
            }
        }
    }

    fn blocks_requested(&mut self, link: LinkId, find: Find<'_>, now: Instant) {
        let Some(at) = self.slots.iter().position(|slot| slot.link == link) else {
            return;
        };
        if let Some(slot) = self.slots.get_mut(at) {
            slot.requested = true;
            slot.idle_since = now;
        }
        self.read(at, find, now);
    }

    // The slot of the link ends: the client stopped, or left.
    fn slot_gone(&mut self, link: LinkId) {
        if let Some(at) = self.slots.iter().position(|slot| slot.link == link) {
            let slot = self.slots.remove(at);
            self.slot_ended(&slot);
        }
    }

    // A slot that sent data forgives the idle slots of its client.
    fn slot_ended(&mut self, slot: &Slot) {
        let trusted = self.sessions.get(&slot.link).map_or(slot.client.trusted, UploadSession::is_trusted);
        if slot.sent > 0 {
            self.requests.productive(Key { ip: slot.client.ip, port: slot.client.port });
            self.analyzer.record_upload_bytes(slot.client.user_hash, trusted, slot.sent, slot.partial, unix_now());
        } else {
            self.analyzer.record_failed_upload(slot.client.user_hash, trusted, unix_now());
        }
    }

    // The next block of a slot is read, and compressed, off the engine's task.
    fn read(&mut self, at: usize, find: Find<'_>, now: Instant) {
        if self.slots.get(at).is_none_or(|slot| self.session_limit_reached(slot)) {
            return;
        }
        let Some(slot) = self.slots.get_mut(at) else {
            return;
        };
        let Some(session) = self.sessions.get_mut(&slot.link) else {
            return;
        };
        if slot.reading || !slot.out.is_empty() || !session.link().is_open() {
            return;
        }
        let Some(block) = session.next_block() else {
            return;
        };
        let (link, user_hash, trusted) = (slot.link, slot.client.user_hash, session.is_trusted());
        if !self.has_friend_slot(&user_hash, trusted)
            && self.repeat_chunks.has_exceeded(&user_hash, &block.file, block.start, block.end, now)
        {
            // Its address is not banned, as other clients may share it: this one waits for its turn again.
            tracing::debug!(
                "A client asks again for a part it got {} times: its slot ends",
                repeat_chunk_guard::MAX_DELIVERIES
            );
            self.requeue(link, now);
            return;
        }
        let Some(file) = find(&block.file).filter(Uploadable::is_shareable) else {
            // Its file is no longer shared: the slot ends.
            tracing::debug!("The file of an upload slot is gone");
            self.end_slot(link);
            return;
        };
        self.spawn_read(at, file, block);
    }

    // The block is read, and compressed, off the engine's task.
    fn spawn_read(&mut self, at: usize, file: Uploadable, block: Block) {
        let Some(slot) = self.slots.get_mut(at) else {
            return;
        };
        let Some(session) = self.sessions.get(&slot.link) else {
            return;
        };
        slot.client.file = file.hash;
        slot.reading = true;
        slot.reading_size = file.size;
        slot.partial = file.parts.is_some();
        let length = block.end.saturating_sub(block.start);
        // A client tells in its hello which version of compression it takes.
        let compress =
            file.compressible() && length >= MIN_COMPRESSIBLE && session.peer().misc_options1() >> 20 & 0x0F != 0;
        let (link, reads) = (slot.link, self.reads.clone());
        tokio::task::spawn_blocking(move || {
            let packets = usize::try_from(length)
                .map_err(io::Error::other)
                .and_then(|length| blocks::read_packets(&file.data, file.hash, block.start, length, compress));
            let _ = reads.send(BlockRead { link, block, path: file.data, packets });
        });
    }

    // The slot ends and its connection closes, as when its file cannot be read.
    fn end_slot(&mut self, link: LinkId) {
        self.slot_gone(link);
        if let Some(session) = self.sessions.get(&link) {
            session.link().done();
        }
    }

    fn has_budget(&self) -> bool {
        self.budget.is_none_or(|left| left > 0)
    }

    fn session_limit_reached(&self, slot: &Slot) -> bool {
        if slot.sent < SESSION_LIMIT || self.waiting.is_empty() {
            return false;
        }
        let trusted = self.sessions.get(&slot.link).map_or(slot.client.trusted, UploadSession::is_trusted);
        !self.has_friend_slot(&slot.client.user_hash, trusted)
    }

    // One data packet per slot in turn, while the budget lasts: every slot whose client reads what it gets has an equal
    // share. The budget is spent on what goes out, as a slot holds little more than it sends.
    fn send(&mut self, now: Instant) {
        let clock = self.clock(now);
        let mut progress = true;
        while self.has_budget() && progress && !self.slots.is_empty() {
            progress = false;
            let count = self.slots.len();
            let start = self.turn.checked_rem(count).unwrap_or(0);
            let mut next_turn = start;
            for step in 0..count {
                if !self.has_budget() {
                    break;
                }
                let at = start.saturating_add(step).checked_rem(count).unwrap_or(0);
                let Some(slot) = self.slots.get_mut(at) else {
                    continue;
                };
                if !slot.has_budget() {
                    continue;
                }
                let Some(session) = self.sessions.get(&slot.link) else {
                    continue;
                };
                let rate = slot.rate.as_mut().map_or(0, |rate| rate.rate(clock));
                if session.link().queued_data() >= rate.clamp(MIN_QUEUED, MAX_QUEUED) {
                    continue;
                }
                let Some(item) = slot.out.pop_front() else {
                    continue;
                };
                progress = true;
                next_turn = at.saturating_add(1).checked_rem(count).unwrap_or(0);
                let wire = u64::try_from(item.packet.length()).unwrap_or(u64::MAX).saturating_add(HEADER);
                let spent = i64::try_from(wire).unwrap_or(i64::MAX);
                if let Some(left) = &mut self.budget {
                    *left = left.saturating_sub(spent);
                }
                if let Some(left) = &mut slot.budget {
                    *left = left.saturating_sub(spent);
                }
                if session.link().send_data(item.packet) {
                    slot.sent = slot.sent.saturating_add(item.payload);
                    slot.idle_since = now;
                    if let Some(sent) = item.completed_block {
                        self.repeat_chunks.note_sent(
                            slot.client.user_hash,
                            sent.file,
                            sent.file_size,
                            sent.start,
                            sent.end,
                            now,
                        );
                    }
                    if let Some(meter) = &mut self.sending {
                        meter.add(item.payload, clock);
                    }
                    if let Some(counts) = &mut self.counts
                        && item.payload > 0
                    {
                        counts.sent(&slot.client.file, item.payload);
                    }
                    if let Some(rate) = &mut slot.rate {
                        rate.add(item.payload, clock);
                    }
                    if session.is_trusted() {
                        self.credits.uploaded(slot.client.user_hash, wire);
                    }
                }
            }
            self.turn = next_turn;
        }
    }

    // About one part sent while others wait, or a slot left idle: the client waits again, from now.
    fn requeue(&mut self, link: LinkId, now: Instant) {
        let Some(at) = self.slots.iter().position(|slot| slot.link == link) else {
            return;
        };
        let slot = self.slots.remove(at);
        self.slot_ended(&slot);
        let mut client = slot.client;
        client.link = Some(link);
        client.wait_start = now;
        client.carried_wait = Duration::ZERO;
        client.wait_restored = true;
        client.last_ask = now;
        let user_hash = client.user_hash;
        self.waiting.insert(user_hash, client);
        let rank = self.rank_of(&user_hash, now).unwrap_or(1);
        if let Some(session) = self.sessions.get_mut(&link) {
            session.end_slot(u32::try_from(rank).unwrap_or(u32::MAX));
            session.link().set_timeout(WAITING_TIMEOUT);
        }
    }

    // The best client we can reach gets the slot; a LowID that is not connected cannot be called, so when it would have
    // been the best it gets a slot when it asks again. A HighID that is not connected is called.
    // Lanes are served in order: FriendSlot -> PowerShare (capped so at least 1 normal slot stays free) -> Normal.
    fn fill_slots(&mut self, now: Instant) {
        while !self.waiting.is_empty() && self.can_open_slot(false, now) {
            let total_slots = self.target_slots(false, now);
            let scoring = Scoring::new(self, now);
            let normal_waiting = self.waiting.values().any(|client| {
                !client.connecting
                    && (!client.low_id || client.link.is_some_and(|link| self.is_open(link)))
                    && scoring.lane(client) == LANE_NORMAL
            });
            let ps_cap = power_share::max_power_share_slots(total_slots, self.power_share_slot_percent, normal_waiting);
            let ps_allowed = self.power_share_slots_open() < ps_cap;
            let effective_lane = |lane: u8| -> u8 {
                if lane == LANE_POWERSHARE && !ps_allowed {
                    // Cap reached while normal peers wait: let normal peers take the remaining normal slot(s).
                    return 0;
                }
                match lane {
                    LANE_FRIEND => 3,
                    LANE_POWERSHARE => 2,
                    _ => 1,
                }
            };
            let mut best: Option<([u8; 16], (u8, f64))> = None;
            let mut away: Option<([u8; 16], (u8, f64))> = None;
            for client in self.waiting.values().filter(|client| !client.connecting) {
                let key = (effective_lane(scoring.lane(client)), scoring.of(client));
                let connected = client.link.is_some_and(|link| self.is_open(link));
                let trusted = client
                    .link
                    .and_then(|link| self.sessions.get(&link))
                    .map_or(client.trusted, UploadSession::is_trusted);
                let connected_only = client.low_id || self.analyzer.requires_connected_slot(&client.user_hash, trusted);
                if !connected_only || connected {
                    if best.is_none_or(|(_, top)| key.0 > top.0 || (key.0 == top.0 && key.1 > top.1)) {
                        best = Some((client.user_hash, key));
                    }
                } else if !client.next_connect
                    && away.is_none_or(|(_, top)| key.0 > top.0 || (key.0 == top.0 && key.1 > top.1))
                {
                    away = Some((client.user_hash, key));
                }
            }
            if let Some((user_hash, key)) = away
                && best.is_none_or(|(_, top)| key.0 > top.0 || (key.0 == top.0 && key.1 > top.1))
                && let Some(client) = self.waiting.get_mut(&user_hash)
            {
                client.next_connect = true;
            }
            let Some((user_hash, _)) = best else {
                return;
            };
            let connected =
                self.waiting.get(&user_hash).and_then(|client| client.link).filter(|link| self.is_open(*link));
            match connected {
                Some(link) => {
                    if let Some(client) = self.waiting.shift_remove(&user_hash) {
                        self.open(client, link, now);
                    }
                }
                None => {
                    self.call(&user_hash);
                    return;
                }
            }
        }
    }

    fn call(&mut self, user_hash: &[u8; 16]) {
        let obfuscation = self.settings.obfuscation;
        let Some(client) = self.waiting.get_mut(user_hash) else {
            return;
        };
        client.connecting = true;
        // Obfuscated only towards clients that said they take it.
        let obfuscate_for = (obfuscation && client.crypt).then_some(client.user_hash);
        self.calls.push(Call {
            user_hash: client.user_hash,
            address: SocketAddr::new(client.ip, client.port),
            obfuscate_for,
        });
    }

    fn open(&mut self, client: Client, link: LinkId, now: Instant) {
        let Some(session) = self.sessions.get_mut(&link) else {
            return;
        };
        self.wait_times.remove(&client.user_hash);
        session.link().set_timeout(SLOT_TIMEOUT);
        session.accept();
        tracing::debug!("Upload slot for {}", session.link().remote());
        if let Some(counts) = &mut self.counts {
            counts.accepted(&client.file);
        }
        let clock = self.clock(now);
        self.slots.push(Slot {
            client,
            link,
            out: VecDeque::new(),
            sent: 0,
            rate: RateMeter::new(RATE_SECONDS),
            gone: 0,
            shown: ShownRate::new(clock),
            budget: (self.settings.slot_speed_kibps > 0).then_some(0),
            reading: false,
            reading_size: 0,
            partial: false,
            requested: false,
            idle_since: now,
        });
    }

    // Clients being called count as slots; `extra` lets one more open for a firewalled client whose turn came.
    fn can_open_slot(&mut self, extra: bool, now: Instant) -> bool {
        let calling = self.waiting.values().filter(|client| client.connecting).count();
        let open = self.slots.len().saturating_add(calling);
        open < self.target_slots(extra, now)
    }

    fn target_slots(&mut self, extra: bool, now: Instant) -> usize {
        let calling = self.waiting.values().filter(|client| client.connecting).count();
        let open = self.slots.len().saturating_add(calling);
        let extra = usize::from(extra);
        let configured_cap = self.settings.max_slots > 0;
        let hard_cap = if configured_cap { self.settings.max_slots.min(MAX_SLOTS) } else { MAX_SLOTS };
        let limit = u64::from(self.settings.max_upload_kibps);
        let slot_speed = u64::from(self.settings.slot_speed_kibps);
        let bonus = if configured_cap { 0 } else { extra };
        let measured_kibps = self.rate(now).checked_div(1_024).unwrap_or(0);
        let target_kibps =
            if limit > 0 { limit } else { u64::from(self.settings.upload_capacity_kibps).max(measured_kibps) };
        if slot_speed > 0 {
            let allowed = if limit == 0 && configured_cap {
                hard_cap
            } else if target_kibps == 0 {
                UNLIMITED_SLOTS.saturating_add(bonus)
            } else {
                usize::try_from(target_kibps.checked_div(slot_speed).unwrap_or(0))
                    .unwrap_or(usize::MAX)
                    .max(1)
                    .saturating_add(bonus)
            };
            return allowed.min(hard_cap);
        }
        if limit == 0 && configured_cap {
            return hard_cap;
        }
        if target_kibps == 0 {
            return UNLIMITED_SLOTS.saturating_add(bonus).min(hard_cap);
        }
        let open_now = u64::try_from(open).unwrap_or(u64::MAX);
        let per_slot = if open <= 3 { 3_072 } else { open_now.saturating_mul(1_024).min(25_600) };
        let allowed = usize::try_from(target_kibps.saturating_mul(1_024).checked_div(per_slot).unwrap_or(0))
            .unwrap_or(usize::MAX);
        allowed.max(MIN_SLOTS).saturating_add(bonus).min(hard_cap)
    }

    fn power_share_slots_open(&self) -> usize {
        let active = self
            .slots
            .iter()
            .filter(|slot| {
                let trusted = self.sessions.get(&slot.link).map_or(slot.client.trusted, UploadSession::is_trusted);
                !self.has_friend_slot(&slot.client.user_hash, trusted) && (self.power_shared)(&slot.client.file)
            })
            .count();
        let calling = self
            .waiting
            .values()
            .filter(|client| {
                client.connecting
                    && !self.has_friend_slot(&client.user_hash, client.trusted)
                    && (self.power_shared)(&client.file)
            })
            .count();
        active.saturating_add(calling)
    }

    fn is_open(&self, link: LinkId) -> bool {
        self.sessions.get(&link).is_some_and(|session| session.link().is_open())
    }

    fn rank(&self, client: &Client, now: Instant) -> usize {
        let scoring = Scoring::new(self, now);
        let key = scoring.rank_key(client);
        let better = self
            .waiting
            .values()
            .filter(|other| {
                if other.user_hash == client.user_hash {
                    return false;
                }
                let other_key = scoring.rank_key(other);
                other_key.0 > key.0 || (other_key.0 == key.0 && other_key.1 > key.1)
            })
            .count();
        better.saturating_add(1)
    }

    // The friend with the friend slot comes before anyone and keeps its slot; only with its identity trusted, as
    // anyone can send a user hash.
    fn has_friend_slot(&self, user_hash: &[u8; 16], trusted: bool) -> bool {
        trusted && self.settings.friend_slot == Some(*user_hash)
    }

    // Monotonic nanoseconds for the meters.
    fn clock(&self, now: Instant) -> i64 {
        i64::try_from(now.saturating_duration_since(self.epoch).as_nanos()).unwrap_or(i64::MAX)
    }

    fn has_pinned_key(&self, user_hash: &[u8; 16]) -> bool {
        self.credits.get(user_hash).is_some_and(|credit| !credit.public_key.is_empty())
    }

    fn restore_wait(&mut self, user_hash: &[u8; 16], ip: IpAddr, trusted: bool) -> Option<Duration> {
        if !self.settings.save_wait_time || !trusted {
            return None;
        }
        let identified = self.has_pinned_key(user_hash);
        self.wait_times.take(user_hash, ip, identified)
    }

    fn remember_client(&mut self, client: &Client, at_last_ask: bool, now: Instant) {
        if !self.settings.save_wait_time {
            return;
        }
        let trusted =
            client.link.and_then(|link| self.sessions.get(&link)).map_or(client.trusted, UploadSession::is_trusted);
        if !trusted {
            return;
        }
        let (waited, age) = if at_last_ask {
            (client.waited_until_last_ask(), now.saturating_duration_since(client.last_ask))
        } else {
            (client.waited(now), Duration::ZERO)
        };
        let bound_ip = (!self.has_pinned_key(&client.user_hash)).then_some(client.ip);
        self.wait_times.record(client.user_hash, waited, age, bound_ip, self.settings.queue_size);
    }

    fn disable_wait_times(&mut self) {
        self.wait_times.clear();
        if self.defer_credits_save {
            self.pending_wait_times_save = self.wait_times.take_snapshot(&[], self.settings.queue_size, true);
        } else {
            self.wait_times.save_with(&[], self.settings.queue_size, true);
        }
    }

    fn save_wait_times_periodic(&mut self, now: Instant) {
        if !self.settings.save_wait_time {
            return;
        }
        let active: Vec<([u8; 16], Duration, Option<IpAddr>)> = self
            .waiting
            .values()
            .filter_map(|client| {
                let trusted = client
                    .link
                    .and_then(|link| self.sessions.get(&link))
                    .map_or(client.trusted, UploadSession::is_trusted);
                if !trusted || self.is_banned(client.ip, now) {
                    return None;
                }
                let bound_ip = (!self.has_pinned_key(&client.user_hash)).then_some(client.ip);
                Some((client.user_hash, client.waited(now), bound_ip))
            })
            .collect();
        if self.defer_credits_save {
            if let Some(snapshot) = self.wait_times.take_snapshot(&active, self.settings.queue_size, false) {
                self.pending_wait_times_save = Some(snapshot);
            }
        } else {
            self.wait_times.save_with(&active, self.settings.queue_size, false);
        }
    }
}

const LANE_NORMAL: u8 = 0;
const LANE_POWERSHARE: u8 = 1;
const LANE_FRIEND: u8 = 2;

/// Scores at one moment: waiting time times credits times the factor of the file's priority. The factors, which count
/// the clients of each file, are worked out once, so a pass over the queue costs a score per client.
struct Scoring<'a> {
    manager: &'a UploadManager,
    now: Instant,
    requesters: HashMap<[u8; 16], usize>,
}

impl<'a> Scoring<'a> {
    fn new(manager: &'a UploadManager, now: Instant) -> Self {
        let mut requesters: HashMap<[u8; 16], usize> = HashMap::new();
        let files =
            manager.waiting.values().map(|client| client.file).chain(manager.slots.iter().map(|slot| slot.client.file));
        for file in files {
            let count = requesters.entry(file).or_default();
            *count = count.saturating_add(1);
        }
        Self { manager, now, requesters }
    }

    fn lane(&self, client: &Client) -> u8 {
        let trusted = client
            .link
            .and_then(|link| self.manager.sessions.get(&link))
            .map_or(client.trusted, UploadSession::is_trusted);
        if !client.low_id && self.manager.has_friend_slot(&client.user_hash, trusted) {
            return LANE_FRIEND;
        }
        if (self.manager.power_shared)(&client.file) {
            return LANE_POWERSHARE;
        }
        LANE_NORMAL
    }

    fn rank_key(&self, client: &Client) -> (u8, f64) {
        (self.lane(client), self.of(client))
    }

    fn of(&self, client: &Client) -> f64 {
        let trusted = client
            .link
            .and_then(|link| self.manager.sessions.get(&link))
            .map_or(client.trusted, UploadSession::is_trusted);
        // The friend with the friend slot, unless it has a LowID, comes before anyone.
        if !client.low_id && self.manager.has_friend_slot(&client.user_hash, trusted) {
            return f64::MAX;
        }
        let waited = client.waited(self.now).as_secs_f64();
        let ratio = self.manager.credits.ratio(&client.user_hash, trusted);
        let needed = self.manager.has_something_for_us(&client.user_hash);
        let behavior = self.manager.analyzer.score_factor(&client.user_hash, trusted, needed);
        waited * ratio * behavior * f64::from(self.factor(&client.file)) / 10.0
    }

    // The factor of a file's level, in tenths.
    fn factor(&self, file: &[u8; 16]) -> u8 {
        match (self.manager.priorities)(file) {
            UploadPriority::VeryLow => 2,
            UploadPriority::Low => 6,
            UploadPriority::Normal => 7,
            UploadPriority::High => 9,
            UploadPriority::Release => 18,
            // Files many clients want get a lower priority, so rare files spread first.
            UploadPriority::Auto => match self.requesters.get(file).copied().unwrap_or(0) {
                count if count > 20 => 6,
                count if count > 1 => 7,
                _ => 9,
            },
        }
    }
}

fn refill_budget(current: Option<i64>, limit_kibps: u32, elapsed: Duration) -> Option<i64> {
    (limit_kibps > 0).then(|| rate_limit::refilled(current.unwrap_or(0), limit_kibps, elapsed))
}

fn split_payload(packets: Vec<Packet>, length: u64, completed: SentBlock) -> Vec<Item> {
    let total: u64 =
        packets.iter().fold(0u64, |sum, packet| sum.saturating_add(u64::try_from(packet.length()).unwrap_or(0)));
    let last = packets.len().saturating_sub(1);
    let mut remaining = length;
    packets
        .into_iter()
        .enumerate()
        .map(|(at, packet)| {
            let payload = if at == last || total == 0 {
                remaining
            } else {
                let size = u64::try_from(packet.length()).unwrap_or(0);
                let share = u64::try_from(
                    u128::from(length).saturating_mul(u128::from(size)).checked_div(u128::from(total)).unwrap_or(0),
                )
                .unwrap_or(remaining)
                .min(remaining);
                remaining = remaining.saturating_sub(share);
                share
            };
            Item { packet, payload, completed_block: (at == last).then_some(completed) }
        })
        .collect()
}

fn state(client: &Client, sent: Option<u64>, rate: u64, now: Instant) -> UploadState {
    UploadState {
        user_hash: client.user_hash,
        file: client.file,
        sent,
        address: SocketAddr::new(client.ip, client.port),
        nick: client.hello.nick().map(str::to_owned),
        software: peer_software::describe(&client.hello),
        rate,
        waited: client.waited(now),
    }
}

// A client only a buddy makes reachable, on Kad and without one.
fn wants_buddy(peer: &Hello, ip: IpAddr) -> bool {
    peer.supports_extxs_skiptags()
        && (1..LOW_ID_LIMIT).contains(&peer.client_id)
        && peer.kad_port() != 0
        && peer.buddy_ip() == 0
        && !peer.supports_direct_callback()
        && ip.to_canonical().is_ipv4()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
