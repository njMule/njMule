// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Server-assisted NAT traversal coordinator.
//!
//! Orders the available traversal paths for a firewalled peer (`Ed2kServer` -> `PrNat` -> `Lugdunum` ->
//! `ForeignCallback` -> `KadBuddy` -> `DirectUdp`), tracks attempt timeouts (45 s, stretched to 25 s once the peer's
//! endpoint arrives), enforces concurrency/rate limits and failure cooldowns, manages `SERVER_NATT_KEEPALIVE` (`0x9F`)
//! authentication state (`ST_NATT_TOKEN` / `ST_NATT_PROOF`), and maintains per-peer key IPs for split TCP/UDP NATs.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use crate::config::obfuscation_mode::ObfuscationMode;
use crate::protocol::ed2k::nat_traversal_messages::{FAIL_NO_SHARED_TRANSPORT, FAIL_NO_SUCH_BUDDY, FAIL_RATE_LIMITED};
use crate::protocol::ed2k::server_messages::{TCP_LOWID_HOLEPUNCH, TCP_NAT_PR_V4, TCP_NAT_PR_V6, TCP_NATT_EXTENSION};
use crate::protocol::ed2k::server_nat_messages::{ServerNatTags, ServerNattKeepAlive};
use crate::util::instants;

/// Initial attempt timeout before a peer endpoint arrives.
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(45);
/// Stretched timeout once the peer's UDP endpoint has arrived.
pub const ENDPOINT_STRETCH_TIMEOUT: Duration = Duration::from_secs(25);
/// Maximum concurrent rendezvous attempts.
pub const MAX_CONCURRENT_ATTEMPTS: usize = 32;
/// Minimum spacing between new target attempts from the same peer IP.
pub const TARGET_PER_IP_GAP: Duration = Duration::from_secs(5);
/// Cool-down before retrying a peer after a rate-limit or no-such-buddy failure frame (reasons 2 / 3).
pub const RETRY_LATER_COOLDOWN: Duration = Duration::from_secs(10 * 60);
/// Cool-down after a failed target attempt before accepting new notices from that peer.
pub const FAILED_TARGET_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// Deduplication window after an attempt ends (servers may re-send notices for ~3 s).
pub const ENDED_DEDUP_WINDOW: Duration = Duration::from_secs(10);
/// Minimum spacing between outgoing `0xB2 0x04` failure frames to the same address.
pub const FAILURE_FRAME_GAP: Duration = Duration::from_secs(3);
/// Retention window for per-peer split TCP/UDP key IPs.
pub const KEY_IP_TTL: Duration = Duration::from_secs(60 * 60);
/// Maximum cached per-peer key IPs.
pub const MAX_KEY_IPS: usize = 256;
/// Freshness window during which a peer-echoed key IP overrides a server-reported one.
pub const ECHO_PRIORITY_WINDOW: Duration = Duration::from_secs(60);
/// Cadence for `SERVER_NATT_KEEPALIVE` (`0x9F`) packets to the connected server.
pub const SERVER_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);

// Connect-option bit masks for peer obfuscation compatibility checks.
const CRYPT_SUPPORTED: u8 = 0x01;
const CRYPT_REQUIRED: u8 = 0x04;

/// Ordered NAT traversal paths tried by the coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NatPath {
    /// Same-server `LOWID_HOLEPUNCH_REQUEST` (`0x60`) / `LOWID_HOLEPUNCH_INFO` (`0x61`).
    Ed2kServer,
    /// Same-server `PR_NAT` (`0xF1`) UDP rendezvous (`REGISTER` / `SYNC2` / `SYNC_EX` / `SYNC_IPV6`).
    PrNat,
    /// Same-server UDP `NAT_CALLBACKREQUEST` (`0xA6`) / `NAT_CALLBACKREQUESTED` (`0xA7` / `0x37`).
    Lugdunum,
    /// Cross-server `NAT_CALLBACKREQUEST` (`0xA6` with `our_id == 0`) to a remote `0x100000`-capable server.
    ForeignCallback,
    /// Kad serving-buddy rendezvous (`OP_REASKCALLBACKUDP` carrying `0xA0`).
    KadBuddy,
    /// Direct UDP callback (`OP_DIRECTCALLBACKREQ` with QUIC bit `0x40`) for Kad type-6 sources.
    DirectUdp,
}

/// Capabilities describing which server-side and Kad-side paths can serve a target peer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PathCapabilities {
    /// Connected server flags (from `IDCHANGE`), when both peers share the same server.
    pub same_server_flags: u32,
    /// Whether the connected server advertised Lugdunum-style NAT callbacks (`CAP_NAT_TRAVERSAL` / 24-byte `IDCHANGE`).
    pub same_server_lugdunum: bool,
    /// Whether the target lives on a different server known to support foreign callbacks (`0x100000`).
    pub foreign_server_natt: bool,
    /// Whether the target has a usable Kad serving buddy.
    pub has_kad_buddy: bool,
    /// Whether the target is a Kad type-6 source advertising QUIC direct UDP callbacks.
    pub has_direct_udp: bool,
}

impl PathCapabilities {
    /// Returns the ordered list of usable NAT traversal paths for a peer.
    pub fn ordered_paths(&self) -> Vec<NatPath> {
        let mut paths = Vec::with_capacity(6);
        if self.same_server_flags & TCP_LOWID_HOLEPUNCH != 0 {
            paths.push(NatPath::Ed2kServer);
        }
        if self.same_server_flags & (TCP_NAT_PR_V4 | TCP_NAT_PR_V6) != 0 {
            paths.push(NatPath::PrNat);
        }
        if self.same_server_lugdunum || (self.same_server_flags & TCP_NATT_EXTENSION != 0) {
            paths.push(NatPath::Lugdunum);
        }
        if self.foreign_server_natt {
            paths.push(NatPath::ForeignCallback);
        }
        if self.has_kad_buddy {
            paths.push(NatPath::KadBuddy);
        }
        if self.has_direct_udp {
            paths.push(NatPath::DirectUdp);
        }
        paths
    }
}

/// Checks whether our obfuscation preference is compatible with a peer's advertised `crypt_options` byte.
pub fn crypt_compatible(our_mode: ObfuscationMode, peer_crypt: u8) -> bool {
    let peer_supports = peer_crypt & CRYPT_SUPPORTED != 0;
    let peer_requires = peer_crypt & CRYPT_REQUIRED != 0;
    match our_mode {
        ObfuscationMode::Disabled => !peer_requires,
        ObfuscationMode::Supported | ObfuscationMode::Requested => true,
        ObfuscationMode::Required => peer_supports,
    }
}

/// Role of a tracked NAT rendezvous attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptRole {
    Requester,
    Target,
}

/// State of an in-flight NAT rendezvous attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub peer_hash: [u8; 16],
    pub role: AttemptRole,
    pub paths: Vec<NatPath>,
    pub active_index: usize,
    pub endpoint: Option<SocketAddr>,
    pub started_at: Instant,
    pub deadline: Instant,
}

impl Attempt {
    pub fn current_path(&self) -> Option<NatPath> {
        self.paths.get(self.active_index).copied()
    }
}

/// Result of polling expired NAT rendezvous attempts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimeoutPoll {
    pub fallbacks: Vec<([u8; 16], NatPath)>,
    pub failed: Vec<[u8; 16]>,
}

/// Decision returned when a path failure or failure frame is reported on a running attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureOutcome {
    /// No running attempt matched.
    Ignored,
    /// Switched to the next untried path before any endpoint arrived.
    Fallback(NatPath),
    /// Attempt ended; peer may be retried after `RETRY_LATER_COOLDOWN` (10 min).
    RetryLater,
    /// Attempt ended permanently for this session (e.g. no shared transport or all paths exhausted).
    FailedSession,
}

/// Source of a per-peer split TCP/UDP key IP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyIpSource {
    Server,
    PeerEcho,
}

#[derive(Debug, Clone, Copy)]
struct KeyIpEntry {
    ip: Ipv4Addr,
    source: KeyIpSource,
    updated_at: Instant,
    last_used: Instant,
}

/// Stateful coordinator for server-side NAT traversal paths, keepalives, rate limits, and split-NAT key IPs.
pub struct ServerNatCoordinator {
    attempts: HashMap<[u8; 16], Attempt>,
    session_failed_requesters: HashSet<[u8; 16]>,
    retry_later_until: HashMap<[u8; 16], Instant>,
    failed_targets_until: HashMap<[u8; 16], Instant>,
    ended_until: HashMap<[u8; 16], Instant>,
    last_target_by_ip: HashMap<IpAddr, Instant>,
    last_failure_frame_by_addr: HashMap<SocketAddr, Instant>,
    key_ips: HashMap<IpAddr, KeyIpEntry>,
    server_nat_tags: ServerNatTags,
    keepalive_counter: u32,
    last_keepalive: Option<Instant>,
}

impl Default for ServerNatCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerNatCoordinator {
    pub fn new() -> Self {
        Self {
            attempts: HashMap::new(),
            session_failed_requesters: HashSet::new(),
            retry_later_until: HashMap::new(),
            failed_targets_until: HashMap::new(),
            ended_until: HashMap::new(),
            last_target_by_ip: HashMap::new(),
            last_failure_frame_by_addr: HashMap::new(),
            key_ips: HashMap::new(),
            server_nat_tags: ServerNatTags::default(),
            keepalive_counter: 0,
            last_keepalive: None,
        }
    }

    /// Updates the connected server's NAT-T authentication tags (`ST_NATT_TOKEN` / `ST_NATT_PROOF`) and resets the
    /// keepalive cadence for the new session.
    pub fn set_server_nat_tags(&mut self, tags: ServerNatTags) {
        self.server_nat_tags = tags;
        self.last_keepalive = None;
    }

    /// Produces the next `SERVER_NATT_KEEPALIVE` (`0x9F`) packet if `SERVER_KEEPALIVE_INTERVAL` has elapsed (or if
    /// `force` is true, e.g. on initial login or foreign-callback burst), advancing the monotonic proof counter.
    pub fn next_keepalive(&mut self, user_hash: [u8; 16], force: bool, now: Instant) -> Option<ServerNattKeepAlive> {
        if !force
            && let Some(last) = self.last_keepalive
            && now.saturating_duration_since(last) < SERVER_KEEPALIVE_INTERVAL
        {
            return None;
        }
        self.keepalive_counter = self.keepalive_counter.wrapping_add(1);
        self.last_keepalive = Some(now);
        Some(self.server_nat_tags.build_keepalive(user_hash, self.keepalive_counter))
    }

    /// Starts a requester attempt for `peer_hash`, returning the first [`NatPath`] to try or `None` if blocked by
    /// limits, cooldowns, or lack of paths.
    pub fn start_requester(&mut self, peer_hash: [u8; 16], caps: &PathCapabilities, now: Instant) -> Option<NatPath> {
        self.prune_expired(now);
        if self.attempts.contains_key(&peer_hash)
            || self.attempts.len() >= MAX_CONCURRENT_ATTEMPTS
            || self.session_failed_requesters.contains(&peer_hash)
            || self.retry_later_until.get(&peer_hash).is_some_and(|&until| now < until)
            || self.ended_until.get(&peer_hash).is_some_and(|&until| now < until)
        {
            return None;
        }
        let paths = caps.ordered_paths();
        let first = *paths.first()?;
        self.attempts.insert(
            peer_hash,
            Attempt {
                peer_hash,
                role: AttemptRole::Requester,
                paths,
                active_index: 0,
                endpoint: None,
                started_at: now,
                deadline: instants::later(now, ATTEMPT_TIMEOUT),
            },
        );
        Some(first)
    }

    /// Admits a target attempt triggered by a server/buddy/direct notice from `peer_ip`.
    pub fn admit_target(
        &mut self,
        peer_hash: [u8; 16],
        peer_ip: IpAddr,
        path: NatPath,
        endpoint: Option<SocketAddr>,
        now: Instant,
    ) -> bool {
        self.prune_expired(now);
        if self.attempts.contains_key(&peer_hash)
            || self.attempts.len() >= MAX_CONCURRENT_ATTEMPTS
            || self.failed_targets_until.get(&peer_hash).is_some_and(|&until| now < until)
            || self.ended_until.get(&peer_hash).is_some_and(|&until| now < until)
        {
            return false;
        }
        if let Some(&last) = self.last_target_by_ip.get(&peer_ip)
            && now.saturating_duration_since(last) < TARGET_PER_IP_GAP
        {
            return false;
        }
        self.last_target_by_ip.insert(peer_ip, now);
        let deadline = if endpoint.is_some() {
            instants::later(now, ENDPOINT_STRETCH_TIMEOUT)
        } else {
            instants::later(now, ATTEMPT_TIMEOUT)
        };
        self.attempts.insert(
            peer_hash,
            Attempt {
                peer_hash,
                role: AttemptRole::Target,
                paths: vec![path],
                active_index: 0,
                endpoint,
                started_at: now,
                deadline,
            },
        );
        true
    }

    /// Records the peer's observed UDP endpoint on a running attempt and stretches its deadline to 25 s from `now`.
    pub fn endpoint_arrived(&mut self, peer_hash: &[u8; 16], endpoint: SocketAddr, now: Instant) -> bool {
        let Some(attempt) = self.attempts.get_mut(peer_hash) else {
            return false;
        };
        attempt.endpoint = Some(endpoint);
        let stretched = instants::later(now, ENDPOINT_STRETCH_TIMEOUT);
        if stretched > attempt.deadline {
            attempt.deadline = stretched;
        }
        true
    }

    /// Marks an attempt as succeeded (connection established) and arms the 10 s dedup window.
    pub fn mark_connected(&mut self, peer_hash: &[u8; 16], now: Instant) -> bool {
        if self.attempts.remove(peer_hash).is_some() {
            self.ended_until.insert(*peer_hash, instants::later(now, ENDED_DEDUP_WINDOW));
            true
        } else {
            false
        }
    }

    /// Handles a path failure or `0xB2 0x04` failure frame on a running attempt: advances to the next untried path
    /// while no endpoint has arrived yet, otherwise ends the attempt with the appropriate cooldown.
    pub fn report_failure(&mut self, peer_hash: &[u8; 16], failure_reason: Option<u8>, now: Instant) -> FailureOutcome {
        let Some(attempt) = self.attempts.get_mut(peer_hash) else {
            return FailureOutcome::Ignored;
        };
        if attempt.role == AttemptRole::Requester
            && attempt.endpoint.is_none()
            && failure_reason != Some(FAIL_NO_SHARED_TRANSPORT)
            && let Some(next_index) = attempt.active_index.checked_add(1)
            && let Some(&next_path) = attempt.paths.get(next_index)
        {
            attempt.active_index = next_index;
            attempt.deadline = instants::later(now, ATTEMPT_TIMEOUT);
            return FailureOutcome::Fallback(next_path);
        }
        let Some(removed) = self.attempts.remove(peer_hash) else {
            return FailureOutcome::Ignored;
        };
        self.ended_until.insert(*peer_hash, instants::later(now, ENDED_DEDUP_WINDOW));
        match removed.role {
            AttemptRole::Target => {
                self.failed_targets_until.insert(*peer_hash, instants::later(now, FAILED_TARGET_COOLDOWN));
                FailureOutcome::FailedSession
            }
            AttemptRole::Requester => match failure_reason {
                Some(FAIL_RATE_LIMITED | FAIL_NO_SUCH_BUDDY) => {
                    self.retry_later_until.insert(*peer_hash, instants::later(now, RETRY_LATER_COOLDOWN));
                    FailureOutcome::RetryLater
                }
                _ => {
                    self.session_failed_requesters.insert(*peer_hash);
                    FailureOutcome::FailedSession
                }
            },
        }
    }

    /// Advances expired attempts: requester attempts without an endpoint fall back to the next untried path; all other
    /// expired attempts are closed and returned.
    pub fn poll_timeouts(&mut self, now: Instant) -> TimeoutPoll {
        let expired: Vec<[u8; 16]> =
            self.attempts.iter().filter_map(|(&hash, attempt)| (now >= attempt.deadline).then_some(hash)).collect();
        let mut out = TimeoutPoll::default();
        for hash in expired {
            match self.report_failure(&hash, None, now) {
                FailureOutcome::Fallback(path) => out.fallbacks.push((hash, path)),
                FailureOutcome::RetryLater | FailureOutcome::FailedSession => out.failed.push(hash),
                FailureOutcome::Ignored => {}
            }
        }
        self.prune_expired(now);
        out
    }

    /// Rate-limits outgoing `0xB2 0x04` failure frames to at most 1 per address every 3 s.
    pub fn allow_failure_frame(&mut self, to: SocketAddr, now: Instant) -> bool {
        if let Some(&last) = self.last_failure_frame_by_addr.get(&to)
            && now.saturating_duration_since(last) < FAILURE_FRAME_GAP
        {
            return false;
        }
        self.last_failure_frame_by_addr.insert(to, now);
        true
    }

    /// Records a split-NAT key IP for `peer_ip`. A peer echo replaces a server value; a server value does not replace
    /// an echo younger than 60 s. Setting `key_ip == our_public_ip` clears the override.
    pub fn record_key_ip(
        &mut self,
        peer_ip: IpAddr,
        key_ip: Ipv4Addr,
        our_public_ip: Option<Ipv4Addr>,
        source: KeyIpSource,
        now: Instant,
    ) -> bool {
        if our_public_ip == Some(key_ip) {
            self.key_ips.remove(&peer_ip);
            return false;
        }
        if source == KeyIpSource::Server
            && let Some(existing) = self.key_ips.get(&peer_ip)
            && existing.source == KeyIpSource::PeerEcho
            && now.saturating_duration_since(existing.updated_at) < ECHO_PRIORITY_WINDOW
        {
            return false;
        }
        self.prune_key_ips(now);
        if self.key_ips.len() >= MAX_KEY_IPS
            && !self.key_ips.contains_key(&peer_ip)
            && let Some(oldest_key) =
                self.key_ips.iter().min_by_key(|(_, entry)| entry.last_used).map(|(&addr, _)| addr)
        {
            self.key_ips.remove(&oldest_key);
        }
        self.key_ips.insert(peer_ip, KeyIpEntry { ip: key_ip, source, updated_at: now, last_used: now });
        true
    }

    /// Looks up the active split-NAT key IP for `peer_ip` (refreshing its 1 h TTL), or `None` if expired/absent.
    pub fn key_ip_for(&mut self, peer_ip: IpAddr, now: Instant) -> Option<Ipv4Addr> {
        let entry = self.key_ips.get_mut(&peer_ip)?;
        if now.saturating_duration_since(entry.last_used) >= KEY_IP_TTL {
            self.key_ips.remove(&peer_ip);
            return None;
        }
        entry.last_used = now;
        Some(entry.ip)
    }

    pub fn active_attempt(&self, peer_hash: &[u8; 16]) -> Option<&Attempt> {
        self.attempts.get(peer_hash)
    }

    pub fn active_count(&self) -> usize {
        self.attempts.len()
    }

    fn prune_key_ips(&mut self, now: Instant) {
        self.key_ips.retain(|_, entry| now.saturating_duration_since(entry.last_used) < KEY_IP_TTL);
    }

    fn prune_expired(&mut self, now: Instant) {
        self.retry_later_until.retain(|_, &mut until| now < until);
        self.failed_targets_until.retain(|_, &mut until| now < until);
        self.ended_until.retain(|_, &mut until| now < until);
        self.last_target_by_ip.retain(|_, &mut at| now.saturating_duration_since(at) < TARGET_PER_IP_GAP);
        self.last_failure_frame_by_addr.retain(|_, &mut at| now.saturating_duration_since(at) < FAILURE_FRAME_GAP);
        self.prune_key_ips(now);
    }
}
