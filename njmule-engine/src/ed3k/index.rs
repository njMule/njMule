// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Index nodes (`Protocol.md` §11): nodes that hold records under every target, as a server does. We keep a connection with
//! one at a time of those the user lists, or the eD2K server names, and search there besides Kad.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::ed3k::dht::{Member, Outcome};
use crate::ed3k::exchange::{Fault, Hold};
use crate::ed3k::links::Ed3kNodeLink;
use crate::ed3k::lock;
use crate::ed3k::node::{Node, Peer};
use crate::ed3k::tls::Expected;
use crate::ed3k::wire::{ErrorCode, KadAnswer, KadRequest, caps, frame_type};
use crate::util::instants;

const ANSWER_WAIT: Duration = Duration::from_secs(5);
// How long a busy node is left alone when it does not say.
const BUSY: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_secs(5);
const DIAL_AGAIN: Duration = Duration::from_secs(30);
const DIAL_MOST: Duration = Duration::from_secs(10 * 60);
// A connection that lasted this long was no failed try.
const SETTLED: Duration = Duration::from_secs(60);

struct Listed {
    link: Ed3kNodeLink,
    next_try: Instant,
    wait: Duration,
}

/// What an index node answered to a store.
pub enum Stored {
    /// One result for each record.
    Answered(Vec<i32>),
    /// It does not hold records of this kind.
    NotHeld,
    /// It is asked again after a while.
    Busy(Duration),
    /// The connection is over, or the node refuses us.
    Gone,
}

pub struct IndexNodes {
    node: Arc<Node>,
    // The links as they were given, and what they say.
    listed: Mutex<(Vec<String>, Vec<Listed>)>,
    current: Mutex<Option<Hold>>,
    changed: Notify,
}

impl IndexNodes {
    pub fn new(node: Arc<Node>) -> Self {
        Self { node, listed: Mutex::default(), current: Mutex::default(), changed: Notify::new() }
    }

    /// Uses the nodes of these `ed3k:node` links, the first one that answers; others are passed over.
    pub fn set(&self, links: Vec<String>) {
        let mut listed = lock(&self.listed);
        if listed.0 == links {
            return;
        }
        let now = Instant::now();
        let mut before = std::mem::take(&mut listed.1);
        let parsed = links.iter().filter_map(|link| Ed3kNodeLink::parse(link)).map(|link| {
            match before.iter().position(|known| known.link == link) {
                Some(at) => before.swap_remove(at),
                None => Listed { link, next_try: now, wait: DIAL_AGAIN },
            }
        });
        listed.1 = parsed.collect();
        listed.0 = links;
        drop(listed);
        self.changed.notify_waiters();
    }

    /// The connection with the index node in use.
    pub fn current(&self) -> Option<Arc<Peer>> {
        lock(&self.current).as_ref().map(|hold| hold.peer().clone()).filter(|peer| peer.is_open())
    }

    /// Keeps a connection with one index node, for as long as it is polled.
    pub async fn run(self: Arc<Self>) {
        loop {
            let changed = self.changed.notified();
            let Some(link) = self.next() else {
                let _ = tokio::time::timeout(LOOK_AGAIN, changed).await;
                continue;
            };
            let Some(peer) = self.dial(&link).await else {
                self.ended(&link, true);
                continue;
            };
            let since = Instant::now();
            tracing::info!("Using the ed3k index node {} at {}", peer.id, peer.address);
            *lock(&self.current) = Some(Hold::of(&peer));
            loop {
                let changed = self.changed.notified();
                if self.current().is_none() || !self.is_listed(&link) {
                    break;
                }
                tokio::select! {
                    () = peer.closed() => break,
                    () = changed => {}
                }
            }
            // Gone already when it refused us.
            let refused = lock(&self.current).take().is_none();
            self.ended(&link, refused || since.elapsed() < SETTLED);
        }
    }

    fn next(&self) -> Option<Ed3kNodeLink> {
        let now = Instant::now();
        lock(&self.listed).1.iter().find(|listed| listed.next_try <= now).map(|listed| listed.link.clone())
    }

    fn is_listed(&self, link: &Ed3kNodeLink) -> bool {
        lock(&self.listed).1.iter().any(|listed| listed.link == *link)
    }

    fn ended(&self, link: &Ed3kNodeLink, failed: bool) {
        if let Some(listed) = lock(&self.listed).1.iter_mut().find(|listed| listed.link == *link) {
            if !failed {
                listed.wait = DIAL_AGAIN;
            }
            listed.next_try = instants::later(Instant::now(), listed.wait);
            if failed {
                listed.wait = listed.wait.saturating_mul(2).min(DIAL_MOST);
            }
        }
    }

    async fn dial(&self, link: &Ed3kNodeLink) -> Option<Arc<Peer>> {
        let mut endpoints: Vec<SocketAddr> = link.endpoints.clone();
        endpoints.retain(|at| self.node.is_acceptable(*at) && self.node.speaks(at.is_ipv6()));
        endpoints.sort_by_key(SocketAddr::is_ipv4);
        for endpoint in endpoints {
            match self.node.connect_to_index(Expected::Node(link.id), endpoint).await {
                Ok(peer) if peer.greeting().is_some_and(|hello| hello.caps & caps::INDEX != 0) => return Some(peer),
                Ok(_) => tracing::info!("The ed3k node {} at {endpoint} is no index node", link.id),
                Err(e) => tracing::debug!("No ed3k index node at {endpoint}: {e}"),
            }
        }
        None
    }

    fn refused(&self, peer: &Arc<Peer>) {
        let mut current = lock(&self.current);
        if current.as_ref().is_some_and(|hold| Arc::ptr_eq(hold.peer(), peer)) {
            tracing::info!("The ed3k index node {} refuses us", peer.id);
            *current = None;
            drop(current);
            self.changed.notify_waiters();
        }
    }

    /// What the index node in use holds for a search.
    pub async fn search(&self, request: &KadRequest) -> Option<Outcome> {
        let peer = self.current()?;
        match ask(&peer, request).await {
            Ok(answer) => Some(Outcome { members: vec![Member { peer, answer }], reach: None }),
            Err(Fault::Refused(ErrorCode::Denied, _)) => {
                self.refused(&peer);
                None
            }
            Err(_) => None,
        }
    }

    /// Stores records at `peer`, the index node in use.
    pub async fn store(&self, peer: &Arc<Peer>, request: &KadRequest) -> Stored {
        match ask(peer, request).await {
            Ok(answer) if answer.responsible => Stored::Answered(answer.results),
            Ok(_) => Stored::NotHeld,
            Err(Fault::Refused(ErrorCode::Denied, _)) => {
                self.refused(peer);
                Stored::Gone
            }
            Err(Fault::Refused(_, wait)) if wait > 0 => Stored::Busy(Duration::from_secs(u64::from(wait))),
            Err(_) if peer.is_open() => Stored::Busy(BUSY),
            Err(_) => Stored::Gone,
        }
    }
}

async fn ask(peer: &Arc<Peer>, request: &KadRequest) -> Result<KadAnswer, Fault> {
    peer.request(frame_type::KAD_REQUEST, request, frame_type::KAD_ANSWER, ANSWER_WAIT).await
}
