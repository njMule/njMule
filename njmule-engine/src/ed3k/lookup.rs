// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The walk of a Kad lookup in one address family (`Protocol.md` §10.4, `extensions/ip-diversity.md` §2.2): which
//! nodes are asked, which answers count, and when it is over. It asks nobody itself.

use std::collections::HashMap;
use std::net::SocketAddr;

use crate::ed3k::identity::{NodeId, RoutingId};
use crate::ed3k::transport::{BlockGroup, HostGroup, SiteGroup};

/// Nodes asked at a time.
pub const ALPHA: usize = 3;
/// Contacts per family in an answer.
pub const MAX_CONTACTS: usize = 16;

/// How many nodes the walk wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goal {
    /// The closest nodes that hold, or take, the records.
    pub closest: usize,
    /// Nodes that must answer before it may end.
    pub answers: usize,
}

impl Goal {
    pub const SEARCH: Self = Self { closest: 4, answers: 5 };
    pub const STORE: Self = Self { closest: 8, answers: 9 };
}

/// A node an answer, or the routing table, named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    pub id: NodeId,
    pub address: SocketAddr,
    pub routing: RoutingId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    New,
    Asked,
    /// Answered; `member` when it may be among the closest: a router that says it is responsible.
    Answered {
        member: bool,
    },
    Failed,
}

struct Candidate {
    found: Found,
    distance: [u8; 16],
    state: State,
}

/// The walk towards one target.
pub struct Walk {
    target: [u8; 16],
    goal: Goal,
    // Ordered by distance to the target.
    candidates: Vec<Candidate>,
    // Whether the addresses are private ones of a named network, which no diversity limit counts.
    exempt: bool,
}

// How many of the nodes taken so far share a group with an address.
#[derive(Default)]
struct Groups {
    hosts: HashMap<HostGroup, usize>,
    sites: HashMap<SiteGroup, usize>,
    blocks: HashMap<BlockGroup, usize>,
}

/// The most nodes of one host, site and block in a set.
#[derive(Debug, Clone, Copy)]
struct Limits(usize, usize, usize);

impl Groups {
    fn take(&mut self, address: SocketAddr, limits: Limits) -> bool {
        if !self.has_room(address, limits) {
            return false;
        }
        let ip = address.ip();
        for count in [
            self.hosts.entry(HostGroup::of(ip)).or_default(),
            self.sites.entry(SiteGroup::of(ip)).or_default(),
            self.blocks.entry(BlockGroup::of(ip)).or_default(),
        ] {
            *count = count.saturating_add(1);
        }
        true
    }

    fn has_room(&self, address: SocketAddr, Limits(hosts, sites, blocks): Limits) -> bool {
        let ip = address.ip();
        let under = |count: Option<&usize>, most: usize| count.copied().unwrap_or(0) < most;
        under(self.hosts.get(&HostGroup::of(ip)), hosts)
            && under(self.sites.get(&SiteGroup::of(ip)), sites)
            && under(self.blocks.get(&BlockGroup::of(ip)), blocks)
    }
}

/// Of the contacts of one answer, closest first, those within the limits of an answer: one per host, two per site, four
/// per block, none at the answerer's host.
pub fn diverse(contacts: Vec<Found>, answerer: SocketAddr) -> Vec<Found> {
    let mut groups = Groups::default();
    contacts
        .into_iter()
        .filter(|contact| HostGroup::of(contact.address.ip()) != HostGroup::of(answerer.ip()))
        .filter(|contact| groups.take(contact.address, Limits(1, 2, 4)))
        .collect()
}

impl Walk {
    pub fn new(target: [u8; 16], goal: Goal, exempt: bool) -> Self {
        Self { target, goal, candidates: Vec::new(), exempt }
    }

    fn limits(&self) -> Limits {
        if self.exempt {
            return Limits(usize::MAX, usize::MAX, usize::MAX);
        }
        Limits(1, 2, self.goal.closest / 2)
    }

    /// Takes a node not known yet as a candidate.
    pub fn add(&mut self, found: Found) {
        if self.candidates.iter().any(|known| known.found.id == found.id) {
            return;
        }
        let distance = found.routing.xor_distance(&self.target);
        let at = self.candidates.partition_point(|known| known.distance < distance);
        self.candidates.insert(at, Candidate { found, distance, state: State::New });
    }

    fn set(&mut self, id: &NodeId, state: State) {
        if let Some(candidate) = self.candidates.iter_mut().find(|candidate| candidate.found.id == *id) {
            candidate.state = state;
        }
    }

    /// The node answered; `member` when it may hold records: a router that says it is responsible.
    pub fn answered(&mut self, id: &NodeId, member: bool) {
        self.set(id, State::Answered { member });
    }

    pub fn failed(&mut self, id: &NodeId) {
        self.set(id, State::Failed);
    }

    fn count(&self, wanted: impl Fn(State) -> bool) -> usize {
        self.candidates.iter().filter(|candidate| wanted(candidate.state)).count()
    }

    fn members(&self) -> Vec<&Candidate> {
        let mut groups = Groups::default();
        let limits = self.limits();
        self.candidates
            .iter()
            .filter(|candidate| candidate.state == State::Answered { member: true })
            .filter(|candidate| groups.take(candidate.found.address, limits))
            .take(self.goal.closest)
            .collect()
    }

    /// The closest nodes that answered and may hold records, closest first.
    pub fn closest(&self) -> Vec<NodeId> {
        self.members().iter().map(|member| member.found.id).collect()
    }

    /// How far the furthest of the closest nodes is from the target, once there are as many as wanted.
    pub fn reach(&self) -> Option<[u8; 16]> {
        let members = self.members();
        (members.len() >= self.goal.closest).then(|| members.last().map(|member| member.distance)).flatten()
    }

    // The closest node not asked yet, leaving out those of networks that closer members, or nodes being asked, fill.
    fn closest_new(&self) -> Option<&Candidate> {
        let mut groups = Groups::default();
        let limits = self.limits();
        for candidate in &self.candidates {
            match candidate.state {
                State::New if groups.has_room(candidate.found.address, limits) => return Some(candidate),
                State::Asked | State::Answered { member: true } => {
                    groups.take(candidate.found.address, limits);
                }
                _ => {}
            }
        }
        None
    }

    /// The next node to ask, if one is to be asked now.
    pub fn next_to_ask(&mut self) -> Option<Found> {
        let asking = self.count(|state| state == State::Asked);
        let next = self.closest_new()?;
        let (found, distance) = (next.found, next.distance);
        let wanted = match self.reach() {
            // Nothing closer is left to ask: one more at a time, until enough nodes answered.
            Some(reach) if distance > reach => {
                asking == 0 && self.count(|state| matches!(state, State::Answered { .. })) < self.goal.answers
            }
            _ => asking < ALPHA,
        };
        if !wanted {
            return None;
        }
        self.set(&found.id, State::Asked);
        Some(found)
    }
}
