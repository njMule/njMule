// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How other nodes see us (`Protocol.md` §9.2): our endpoint as they name it, and whether they reach us unasked.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use crate::ed3k::kad::is_routable_ip;
use crate::ed3k::transport::SiteGroup;

/// Sites that must name our endpoint before it is adopted.
pub const REPORTS_NEEDED: usize = 3;
// How long a report, a probe or an unasked connection counts.
const EVIDENCE_KEPT: Duration = Duration::from_secs(60 * 60);
const OPEN_EVIDENCE: usize = 2;
const MISSES_THAT_CLOSE: u32 = 2;
const TEST_INTERVAL: Duration = Duration::from_secs(60 * 60);
const TEST_RETRY: Duration = Duration::from_secs(5 * 60);

/// NAT reachability class advertised in `Hello.nat` (`Protocol.md` §9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum NatClass {
    #[default]
    Unknown = 0,
    Open = 1,
    Cone = 2,
    Symmetric = 3,
}

impl NatClass {
    pub fn from_wire(code: u32) -> Self {
        match code {
            1 => Self::Open,
            2 => Self::Cone,
            3 => Self::Symmetric,
            _ => Self::Unknown,
        }
    }

    pub fn is_open(self) -> bool {
        self == Self::Open
    }
}

/// How other nodes see us in one address family (`Protocol.md` §9.2).
#[derive(Debug, Default)]
pub struct FamilyNatTracker {
    // The newest report of our endpoint from each site, on connections we opened.
    reports: HashMap<SiteGroup, (SocketAddr, Instant)>,
    // Sites whose reach test or own connection got through, and when.
    reached: HashMap<SiteGroup, Instant>,
    class: NatClass,
    adopted: Option<SocketAddr>,
    declared_open: bool,
    // Reach tests in a row whose probe was sent and never came.
    missed: u32,
}

impl FamilyNatTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn class(&self) -> NatClass {
        if self.declared_open { NatClass::Open } else { self.class }
    }

    /// Our endpoint, once enough sites agree on it.
    pub fn adopted_endpoint(&self) -> Option<SocketAddr> {
        self.adopted
    }

    /// The operator says other nodes reach us, at `socket` when no router is in front.
    pub fn declare_open(&mut self, socket: Option<SocketAddr>) {
        self.declared_open = true;
        self.adopted = self.adopted.or(socket);
    }

    /// Takes the socket's own address as ours, where no router can be in front.
    pub fn adopt(&mut self, socket: SocketAddr) {
        self.adopted = Some(socket);
    }

    /// Whether it is known that nobody reaches us unasked: no record should name our address then.
    pub fn is_proven_closed(&self) -> bool {
        self.class() != NatClass::Open && (self.class == NatClass::Symmetric || self.missed > 0)
    }

    /// What we tell others: the adopted endpoint, else the address most sites name with our own `port`.
    pub fn best_endpoint(&self, port: u16) -> Option<SocketAddr> {
        self.adopted.or_else(|| {
            let mut named: HashMap<IpAddr, usize> = HashMap::new();
            for (endpoint, _) in self.reports.values() {
                let count = named.entry(endpoint.ip()).or_default();
                *count = count.saturating_add(1);
            }
            named.into_iter().max_by_key(|(_, count)| *count).map(|(ip, _)| SocketAddr::new(ip, port))
        })
    }

    /// A node at `reporter`, which we dialled, sees us at `observed`.
    pub fn observe(&mut self, reporter: IpAddr, observed: SocketAddr, now: Instant) {
        if !is_routable_ip(reporter) || !is_routable_ip(observed.ip()) {
            return;
        }
        self.reports.retain(|_, (_, at)| now.saturating_duration_since(*at) < EVIDENCE_KEPT);
        self.reports.insert(SiteGroup::of(reporter), (observed, now));
        if let Some(endpoint) = lead(self.reports.values().map(|(endpoint, _)| *endpoint)) {
            self.adopted = Some(endpoint);
            if self.class != NatClass::Open {
                self.class = NatClass::Cone;
            }
        } else if let Some(address) = lead(self.reports.values().map(|(endpoint, _)| endpoint.ip()))
            && self.adopted.is_none_or(|adopted| adopted.ip() != address)
            && self.class != NatClass::Open
        {
            self.class = NatClass::Symmetric;
            self.adopted = None;
        }
    }

    /// A connection came from a host we had sent nothing to: two of different sites prove that we are open.
    pub fn reached_unasked(&mut self, from: IpAddr, now: Instant) {
        self.evidence(SiteGroup::of(from), now);
    }

    /// The `PROBE` of a reach test asked of the node at `asked` came.
    pub fn probe_came(&mut self, asked: IpAddr, now: Instant) {
        self.evidence(SiteGroup::of(asked), now);
    }

    fn evidence(&mut self, site: SiteGroup, now: Instant) {
        self.missed = 0;
        self.reached.retain(|_, at| now.saturating_duration_since(*at) < EVIDENCE_KEPT);
        self.reached.insert(site, now);
        if self.reached.len() >= OPEN_EVIDENCE {
            self.class = NatClass::Open;
        }
    }

    /// A reach test had its probe sent, which never came: the second in a row ends `open`.
    pub fn probe_missed(&mut self) {
        self.missed = self.missed.saturating_add(1);
        if self.class == NatClass::Open && self.missed >= MISSES_THAT_CLOSE {
            self.reached.clear();
            self.class = if self.adopted.is_some() { NatClass::Cone } else { NatClass::Unknown };
        }
    }

    /// When the next reach test is due after one that ended now.
    pub fn next_test(&self) -> Duration {
        match (self.class(), self.missed) {
            (NatClass::Open, 0) => TEST_INTERVAL,
            // The first probe asks for the second at once.
            (_, 0) => Duration::ZERO,
            (NatClass::Open, _) | (_, 2) => TEST_RETRY,
            (_, 1) => Duration::ZERO,
            _ => TEST_INTERVAL,
        }
    }
}

// What at least three name, and twice as many as name any other.
fn lead<T: Copy + Eq + std::hash::Hash>(named: impl Iterator<Item = T>) -> Option<T> {
    let mut counts: HashMap<T, usize> = HashMap::new();
    for value in named {
        let count = counts.entry(value).or_default();
        *count = count.saturating_add(1);
    }
    let (&first, &most) = counts.iter().max_by_key(|(_, count)| **count)?;
    let second = counts.iter().filter(|(value, _)| **value != first).map(|(_, count)| *count).max().unwrap_or(0);
    (most >= REPORTS_NEEDED && most >= second.saturating_mul(2)).then_some(first)
}
