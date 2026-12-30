// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reach tests (`Protocol.md` §9.3): another node asks a third one to send us a `PROBE`, which only arrives when
//! nodes we never wrote to can reach us.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand::RngExt;
use rand::seq::SliceRandom;
use tokio::sync::oneshot;

use crate::ed3k::dht::Dht;
use crate::ed3k::exchange::Fault;
use crate::ed3k::identity::NodeId;
use crate::ed3k::lock;
use crate::ed3k::node::{Node, Peer};
use crate::ed3k::socket::Probe;
use crate::ed3k::tls::Expected;
use crate::ed3k::transport::{HostGroup, SiteGroup};
use crate::ed3k::wire::{ErrorCode, ReachTest, decode_endpoint, encode_endpoint, frame_type};
use crate::util::instants;

const ANSWER_WAIT: Duration = Duration::from_secs(10);
const PROBE_WAIT: Duration = Duration::from_secs(5);
const FORWARD_WAIT: Duration = Duration::from_secs(3);
const FORWARD_TRIES: usize = 3;
const MINUTE: Duration = Duration::from_secs(60);
const SITE_MEMORY: Duration = Duration::from_secs(60 * 60);
const NO_PROBER_AGAIN: Duration = Duration::from_secs(30);
const NO_PROBER_MOST: Duration = Duration::from_secs(60 * 60);
const ASKS_PER_MINUTE: usize = 1;
const PROBES_PER_TARGET: usize = 2;
const PROBES_PER_FORWARDER: usize = 4;

/// Runs our reach tests, and takes part in those of others.
pub struct Reach {
    node: Arc<Node>,
    dht: Arc<Dht>,
    // Our tests under way, by their nonce.
    awaited: Mutex<HashMap<u64, oneshot::Sender<Probe>>>,
    // Sites asked within the hour, when the next test of each family is due, and the wait after one without a prober.
    asked: Mutex<HashMap<SiteGroup, Instant>>,
    due: Mutex<[(Option<Instant>, Duration); 2]>,
    served: Mutex<HashMap<(Role, HostGroup), Vec<Instant>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Asker,
    Target,
    Forwarder,
}

impl Reach {
    pub fn new(node: Arc<Node>, dht: Arc<Dht>) -> Self {
        Self {
            node,
            dht,
            awaited: Mutex::default(),
            asked: Mutex::default(),
            due: Mutex::new([(None, NO_PROBER_AGAIN); 2]),
            served: Mutex::default(),
        }
    }

    pub fn probed(&self, probe: Probe) {
        if let Some(awaited) = lock(&self.awaited).remove(&probe.nonce) {
            let _ = awaited.send(probe);
        }
    }

    /// Runs the tests that are due, one per family at most.
    pub async fn run_due(&self) {
        for (at, ipv6) in [false, true].into_iter().enumerate() {
            let now = Instant::now();
            let waits = lock(&self.due).get(at).is_some_and(|(due, _)| due.is_some_and(|due| now < due));
            if waits || !self.node.speaks(ipv6) {
                continue;
            }
            let wait = match self.test(ipv6).await {
                Some(came) => self.node.nat(ipv6, |nat| {
                    if !came {
                        nat.probe_missed();
                    }
                    nat.next_test()
                }),
                None => {
                    let mut due = lock(&self.due);
                    let wait = due.get(at).map_or(NO_PROBER_AGAIN, |(_, wait)| *wait);
                    if let Some((_, next)) = due.get_mut(at) {
                        *next = wait.saturating_mul(2).min(NO_PROBER_MOST);
                    }
                    wait
                }
            };
            if let Some((due, _)) = lock(&self.due).get_mut(at) {
                *due = Some(instants::later(Instant::now(), wait));
            }
        }
    }

    // One test: whether its probe came, or none when nobody could send one.
    async fn test(&self, ipv6: bool) -> Option<bool> {
        let now = Instant::now();
        let peer = {
            let mut asked = lock(&self.asked);
            asked.retain(|_, at| now.saturating_duration_since(*at) < SITE_MEMORY);
            let peers = self.node.peers();
            let untried = |peer: &&Arc<Peer>| {
                peer.outbound
                    && peer.is_router()
                    && peer.address.is_ipv6() == ipv6
                    && !asked.contains_key(&SiteGroup::of(peer.address.ip()))
            };
            let peer = peers.iter().find(untried)?.clone();
            asked.insert(SiteGroup::of(peer.address.ip()), now);
            peer
        };
        let nonce: u64 = rand::rng().random();
        let (came_in, came) = oneshot::channel();
        lock(&self.awaited).insert(nonce, came_in);
        let request = ReachTest { nonce, ..ReachTest::default() };
        let answer: Result<ReachTest, Fault> =
            peer.request(frame_type::REACH_TEST, &request, frame_type::REACH_TEST, ANSWER_WAIT).await;
        let sent = answer.is_ok_and(|answer| answer.ok);
        let probe = tokio::time::timeout(if sent { PROBE_WAIT } else { Duration::ZERO }, came).await;
        lock(&self.awaited).remove(&nonce);
        match probe {
            // A probe from a host we wrote to may have come through the hole that left in a router.
            Ok(Ok(probe)) if probe.unasked && probe.from.is_ipv6() == ipv6 => {
                self.node.nat(ipv6, |nat| nat.probe_came(peer.address.ip(), Instant::now()));
                Some(true)
            }
            Ok(Ok(_)) => None,
            _ => sent.then_some(false),
        }
    }

    // Counts one more of a kind from a host; false beyond `most` in a minute.
    fn may(&self, role: Role, ip: IpAddr, most: usize) -> bool {
        let now = Instant::now();
        let mut served = lock(&self.served);
        served.retain(|_, times| {
            times.retain(|at| now.saturating_duration_since(*at) < MINUTE);
            !times.is_empty()
        });
        let times = served.entry((role, HostGroup::of(ip))).or_default();
        let may = times.len() < most;
        if may {
            times.push(now);
        }
        may
    }

    /// Answers a `ReachTest`: one that names a target is for us to probe, any other for us to pass on.
    pub async fn answer(&self, peer: &Arc<Peer>, test: &ReachTest) -> Result<ReachTest, ErrorCode> {
        let answered = |ok| ReachTest { ok, ..ReachTest::default() };
        if test.target_id.is_empty() && test.target_ep.is_empty() {
            if !self.may(Role::Asker, peer.address.ip(), ASKS_PER_MINUTE) {
                return Err(ErrorCode::Busy);
            }
            return Ok(answered(self.pass_on(peer, test.nonce).await));
        }
        let id: [u8; 16] = test.target_id.as_slice().try_into().map_err(|_| ErrorCode::Malformed)?;
        let target = decode_endpoint(&test.target_ep).ok_or(ErrorCode::Malformed)?;
        if !self.node.is_acceptable(target) || !self.node.speaks(target.is_ipv6()) {
            return Ok(answered(false));
        }
        if !self.may(Role::Forwarder, peer.address.ip(), PROBES_PER_FORWARDER)
            || !self.may(Role::Target, target.ip(), PROBES_PER_TARGET)
        {
            return Err(ErrorCode::Busy);
        }
        self.node.probe(target, &NodeId(id).obf_id(), test.nonce);
        Ok(answered(true))
    }

    // Asks routers we know, other than the asker, to send it a probe.
    async fn pass_on(&self, asker: &Arc<Peer>, nonce: u64) -> bool {
        let test =
            ReachTest { target_id: asker.id.0.to_vec(), target_ep: encode_endpoint(asker.address), nonce, ok: false };
        let known = self.dht.routers(asker.address.is_ipv6());
        let mut others: Vec<&(NodeId, SocketAddr)> = known.iter().filter(|(id, _)| *id != asker.id).collect();
        others.shuffle(&mut rand::rng());
        for (id, address) in others.into_iter().take(FORWARD_TRIES) {
            let asking = async {
                let prober = self.node.connect(Expected::Node(*id), *address).await.ok()?;
                let answer: Result<ReachTest, Fault> =
                    prober.request(frame_type::REACH_TEST, &test, frame_type::REACH_TEST, FORWARD_WAIT).await;
                answer.ok()
            };
            if tokio::time::timeout(FORWARD_WAIT, asking).await.ok().flatten().is_some_and(|answer| answer.ok) {
                return true;
            }
        }
        false
    }
}
