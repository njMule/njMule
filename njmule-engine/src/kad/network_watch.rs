// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Distinguishes a local uplink outage from contacts disappearing.
//!
//! Without this, a node whose connection drops or that resumes from sleep ages every contact to dead and empties its
//! routing table within an hour. When no counted packet arrives for [`OFFLINE_SILENCE`] while requests to at least
//! [`OFFLINE_SITES`] distinct networks go unanswered for [`OFFLINE_REPLY_WAIT`], the watch declares the local network
//! offline until a counted packet arrives again.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::util::ipv4;

/// Silence before unanswered requests across several networks indicate a local outage.
pub const OFFLINE_SILENCE: Duration = Duration::from_secs(120);
/// Distinct networks that must go unanswered before declaring the local network down.
pub const OFFLINE_SITES: usize = 4;
/// Wait after a request to a network before counting it as unanswered.
pub const OFFLINE_REPLY_WAIT: Duration = Duration::from_secs(10);

const MAX_TRACKED_SITES: usize = 64;
const SUBNET_MASK: u32 = 0xFFFF_FF00;

/// Transition reported by [`NetworkWatch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    None,
    WentOffline,
    BackOnline,
}

/// Tracks silence and unanswered Kad requests across distinct `/24` networks.
pub struct NetworkWatch {
    trusted: Arc<dyn Fn(u32) -> bool + Send + Sync>,
    asked_sites: HashMap<u32, Instant>,
    last_received: Instant,
    offline: bool,
    evidence: bool,
}

impl NetworkWatch {
    pub fn new(trusted: Arc<dyn Fn(u32) -> bool + Send + Sync>, now: Instant) -> Self {
        Self { trusted, asked_sites: HashMap::new(), last_received: now, offline: false, evidence: false }
    }

    /// Starts a fresh silence window (for example after a wake from sleep or network switch), preserving
    /// [`Self::has_evidence`].
    pub fn reset(&mut self, now: Instant) {
        self.last_received = now;
        self.asked_sites.clear();
        self.offline = false;
    }

    /// Records a Kad packet arriving from `ip` (host order); returns [`WatchEvent::BackOnline`] when it ends an
    /// offline phase.
    pub fn packet_received(&mut self, ip: u32, now: Instant) -> WatchEvent {
        if !self.counts(ip) {
            return WatchEvent::None;
        }
        self.last_received = now;
        self.asked_sites.clear();
        self.evidence = true;
        if !self.offline {
            return WatchEvent::None;
        }
        self.offline = false;
        WatchEvent::BackOnline
    }

    /// Records an outbound Kad request expecting an answer from `ip` (host order).
    pub fn request_sent(&mut self, ip: u32, now: Instant) {
        if self.offline || !self.counts(ip) {
            return;
        }
        let site = self.site_of(ip);
        if self.asked_sites.contains_key(&site) || self.asked_sites.len() >= MAX_TRACKED_SITES {
            return;
        }
        self.asked_sites.insert(site, now);
    }

    /// Evaluates whether the silence and unanswered networks now indicate a local outage.
    pub fn update(&mut self, now: Instant) -> WatchEvent {
        if self.offline || now.saturating_duration_since(self.last_received) < OFFLINE_SILENCE {
            return WatchEvent::None;
        }
        if self.failed_sites(now) < OFFLINE_SITES {
            return WatchEvent::None;
        }
        self.offline = true;
        self.asked_sites.clear();
        WatchEvent::WentOffline
    }

    /// Whether the local network is currently considered down.
    pub fn is_offline(&self) -> bool {
        self.offline
    }

    /// Whether at least one counted packet arrived since creation: an offline verdict then points to an outage rather
    /// than permanently blocked UDP.
    pub fn has_evidence(&self) -> bool {
        self.evidence
    }

    /// Timestamp of the last counted packet (or creation/reset); contact checks started after it are blamed on the
    /// outage.
    pub fn silence_since(&self) -> Instant {
        self.last_received
    }

    /// Distinct networks asked since [`Self::silence_since`] whose reply is overdue.
    pub fn failed_sites(&self, now: Instant) -> usize {
        self.asked_sites.values().filter(|sent| now.saturating_duration_since(**sent) >= OFFLINE_REPLY_WAIT).count()
    }

    fn counts(&self, ip: u32) -> bool {
        let [a, ..] = ip.to_be_bytes();
        if a == 0 || a >= 224 {
            return false;
        }
        if (self.trusted)(ip) {
            return true;
        }
        a != 127 && !ipv4::is_lan(ip)
    }

    fn site_of(&self, ip: u32) -> u32 {
        let [a, ..] = ip.to_be_bytes();
        if ipv4::is_lan(ip) || a == 127 { ip } else { ip & SUBNET_MASK }
    }
}
