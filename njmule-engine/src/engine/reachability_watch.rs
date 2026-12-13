// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Notices when our listening port becomes reachable after start and promotes a LowID / firewalled session without
//! waiting for a manual reconnect.
//!
//! Some VPNs, NAT routers and ISPs open a port mapping minutes after start. While enabled (opt-in via
//! `net.reachabilityWatch`, off by default) and eD2K holds a LowID or Kad TCP is firewalled:
//! - at 2, 10, 30 and 60 minutes after entering that state, asks Kad to recheck its firewall and, when reachability is
//!   expected (a port mapping is active or a HighID was seen within the last 7 days), asks the eD2K server to recheck;
//! - real reachability evidence (Kad UDP check passing, Kad TCP opening, a public inbound IPv4 peer, or an open port
//!   test) triggers a server HighID recheck and a rate-limited Kad firewall recheck;
//! - a changed external mapped port restarts the cadence and notifies the server.

use std::time::{Duration, Instant};

/// Minutes after entering LowID / Kad firewalled at which scheduled rechecks run.
pub const STEP_MINUTES: [u64; 4] = [2, 10, 30, 60];
/// Minimum gap between evidence- or step-driven Kad firewall rechecks.
pub const KAD_RECHECK_GAP: Duration = Duration::from_secs(120);
/// Window during which a past HighID counts as expecting the port to be normally reachable.
pub const RECENT_HIGH_ID_WINDOW: Duration = Duration::from_secs(7 * 24 * 3600);
/// How often the engine ticks the watch.
pub const TICK_INTERVAL_SECONDS: u64 = 15;

/// Snapshot of network reachability fed to [`ReachabilityWatch`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub ed2k_low_id: bool,
    pub kad_running: bool,
    pub kad_tcp_firewalled: bool,
    pub kad_udp_open: bool,
    pub lan_mode: bool,
    pub port_mapped: bool,
    pub had_recent_high_id: bool,
}

/// Request to ask the eD2K server to re-test our TCP port for HighID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighIdTrigger {
    pub reason: &'static str,
    pub port_changed: bool,
}

/// What the engine should do in response to a watch event or tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Actions {
    pub recheck_kad: bool,
    pub request_high_id: Option<HighIdTrigger>,
}

impl Actions {
    pub fn is_empty(&self) -> bool {
        !self.recheck_kad && self.request_high_id.is_none()
    }
}

/// State machine tracking LowID / firewalled recovery steps and evidence.
#[derive(Debug)]
pub struct ReachabilityWatch {
    enabled: bool,
    since: Option<Instant>,
    step: usize,
    last_kad_recheck: Option<Instant>,
    last_kad_udp_open: bool,
    mapped_port: u16,
}

impl ReachabilityWatch {
    pub fn new(enabled: bool) -> Self {
        Self { enabled, since: None, step: 0, last_kad_recheck: None, last_kad_udp_open: false, mapped_port: 0 }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }
        self.enabled = enabled;
        self.reset();
    }

    /// Network, interface or port change: restart the scheduled steps from scratch.
    pub fn reset(&mut self) {
        self.since = None;
        self.step = 0;
    }

    /// Number of scheduled steps already fired in the current LowID / firewalled spell.
    pub fn steps_done(&self) -> usize {
        self.step
    }

    /// When the current LowID / firewalled spell began, if active.
    pub fn watching_since(&self) -> Option<Instant> {
        self.since
    }

    /// Periodic check driven by the engine.
    pub fn tick(&mut self, state: &State, now: Instant) -> Actions {
        if !self.enabled {
            self.last_kad_udp_open = state.kad_udp_open;
            return Actions::default();
        }
        let udp_opened = state.kad_udp_open && !self.last_kad_udp_open;
        self.last_kad_udp_open = state.kad_udp_open;

        if !needs_watch(state) {
            if self.since.is_some() {
                tracing::debug!("Reachability watch: reachable, stopping steps");
            }
            self.since = None;
            self.step = 0;
            return Actions::default();
        }

        let since = *self.since.get_or_insert_with(|| {
            self.step = 0;
            tracing::debug!(
                "Reachability watch: {} — rechecking after 2, 10, 30, 60 min",
                if state.ed2k_low_id { "LowID" } else { "Kad firewalled" }
            );
            now
        });

        if udp_opened && state.ed2k_low_id {
            return self.on_reachable(state, "Kad UDP check passed", now);
        }

        if let Some(&minutes) = STEP_MINUTES.get(self.step)
            && now.saturating_duration_since(since) >= Duration::from_secs(minutes.saturating_mul(60))
        {
            self.step = self.step.saturating_add(1);
            tracing::debug!("Reachability watch: step {} ({minutes} min)", self.step);
            return self.step_actions(state, now);
        }

        Actions::default()
    }

    /// External evidence indicates the port is reachable now (inbound IPv4 peer, Kad opening, port test).
    pub fn on_reachable(&mut self, state: &State, reason: &'static str, now: Instant) -> Actions {
        if !self.enabled || !needs_watch(state) {
            return Actions::default();
        }
        let mut actions = Actions::default();
        if state.ed2k_low_id {
            actions.request_high_id = Some(HighIdTrigger { reason, port_changed: false });
        }
        if state.kad_running && state.kad_tcp_firewalled && self.allow_kad_recheck(now) {
            actions.recheck_kad = true;
        }
        actions
    }

    /// Records the router/VPN mapped external TCP port; a change restarts the steps and notifies the server.
    pub fn on_mapped_port_changed(&mut self, external_port: u16) -> Actions {
        if external_port == 0 {
            return Actions::default();
        }
        let previous = self.mapped_port;
        self.mapped_port = external_port;
        if !self.enabled || previous == 0 || previous == external_port {
            return Actions::default();
        }
        self.reset();
        tracing::info!("Mapped eD2K port changed {previous} -> {external_port}");
        Actions {
            recheck_kad: false,
            request_high_id: Some(HighIdTrigger { reason: "mapped port changed", port_changed: true }),
        }
    }

    fn step_actions(&mut self, state: &State, now: Instant) -> Actions {
        let mut actions = Actions::default();
        if state.kad_running && state.kad_tcp_firewalled && self.allow_kad_recheck(now) {
            actions.recheck_kad = true;
        }
        if state.ed2k_low_id && expect_reachable(state) {
            actions.request_high_id =
                Some(HighIdTrigger { reason: "scheduled reachability recheck", port_changed: false });
        }
        actions
    }

    fn allow_kad_recheck(&mut self, now: Instant) -> bool {
        if let Some(last) = self.last_kad_recheck
            && now.saturating_duration_since(last) < KAD_RECHECK_GAP
        {
            return false;
        }
        self.last_kad_recheck = Some(now);
        true
    }
}

fn needs_watch(state: &State) -> bool {
    !state.lan_mode && (state.ed2k_low_id || (state.kad_running && state.kad_tcp_firewalled))
}

fn expect_reachable(state: &State) -> bool {
    state.port_mapped || state.had_recent_high_id
}
