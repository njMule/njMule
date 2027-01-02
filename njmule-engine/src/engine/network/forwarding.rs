// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The network's side of the forwarding of our ports: the router asked as the preferences and the ports say, its
//! answer in the user's log, the status and a port test, and the server and Kad asked to check our ports again once a
//! router answers a later search.

use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinHandle;

use super::{Network, Tick};
use crate::api::engine_event::EngineEvent;
use crate::api::engine_status::GluetunStatus;
use crate::api::log_line::Level as LogLevel;
use crate::api::port_test::Forwarding;
use crate::engine::port_check;
use crate::engine::switches::Upnp as UpnpSwitch;
use crate::persist::preferences_codec;
use crate::upnp::gluetun_port_sync::{self, GluetunConfig, GluetunPortSync, GluetunUpdate};
use crate::upnp::port_forwarding::{Outcome, PortForwarding, Report, Routers};

// How long the end waits for the router to remove our mappings.
const UNMAP_WAIT: Duration = Duration::from_secs(15);

/// Where the router is looked for, and how it answered the mappings asked last.
pub(super) struct Upnp {
    routers: Option<Routers>,
    wanted: bool,
    // Counts the starts: an answer to mappings asked before the last ones no longer tells how the router stands.
    run: u64,
    pub(super) answer: Forwarding,
    pub(super) router: String,
    // The changes one after the other, each giving the forwarding it leaves running: a change waits for the removals
    // of the one before, so that no mapping is left behind.
    changes: Option<JoinHandle<Option<PortForwarding>>>,
}

impl Upnp {
    pub(super) fn new(switch: UpnpSwitch) -> Self {
        let routers = match switch {
            UpnpSwitch::Off => None,
            UpnpSwitch::ThisComputer => Some(Routers::of_this_computer()),
            UpnpSwitch::At(ssdp, retry) => Some(Routers::upnp_only(ssdp).retrying_after(retry)),
        };
        Self { routers, wanted: false, run: 0, answer: Forwarding::Off, router: String::new(), changes: None }
    }

    /// Whether the router can be asked at all.
    pub(super) fn available(&self) -> bool {
        self.routers.is_some()
    }
}

/// Port forwarding synchronisation with a Gluetun VPN sidecar, when enabled.
#[derive(Default)]
pub(super) struct Gluetun {
    active: Option<GluetunConfig>,
    run: u64,
    sync: Option<GluetunPortSync>,
    pub(super) status: Option<GluetunStatus>,
}

impl Gluetun {
    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

impl Network {
    /// Asks the router for our ports again, as the preferences and the ports are now; the mappings follow the ports.
    pub(super) fn restart_forwarding(&mut self) {
        let wanted =
            self.preferences().upnp && !self.gluetun.is_active() && self.accepting.is_some() && self.upnp.available();
        if !wanted && !self.upnp.wanted {
            return;
        }
        self.upnp.wanted = wanted;
        self.upnp.run = self.upnp.run.wrapping_add(1);
        self.upnp.answer = if wanted { Forwarding::Asking } else { Forwarding::Off };
        self.upnp.router.clear();
        let run = self.upnp.run;
        let tcp = self.shared.listen_port();
        let mut udp: Vec<u16> = Some(self.kad_udp_port()).filter(|port| *port != 0).into_iter().collect();
        udp.extend(self.ed3k_udp_port());
        let routers = self.upnp.routers.clone().filter(|_| wanted);
        let ticks = self.ticks.clone();
        let before = self.upnp.changes.take();
        self.upnp.changes = Some(tokio::spawn(async move {
            if let Some(Ok(Some(running))) = match before {
                Some(before) => Some(before.await),
                None => None,
            } {
                running.close().await;
            }
            let routers = routers?;
            let report: Report = Arc::new(move |outcome, router: &str, line: &str| {
                let _ = ticks.send(Tick::Forwarded(run, outcome, router.to_owned(), line.to_owned()));
            });
            Some(PortForwarding::start(routers, tcp, &udp, report))
        }));
    }

    /// What the router made of the mappings asked in the run `run`.
    pub(super) fn forwarded(&mut self, run: u64, outcome: Outcome, router: String, line: String) {
        let level = if outcome == Outcome::Forwarded { LogLevel::Success } else { LogLevel::Warning };
        self.user_log(level, line);
        let testing = self.port_check.as_ref().is_some_and(|check| !check.is_over());
        if run == self.upnp.run {
            let before = self.upnp.answer;
            self.upnp.answer = port_check::forwarding(outcome);
            self.upnp.router.clone_from(&router);
            let late = matches!(before, Forwarding::NoRouter | Forwarding::Failed);
            let open = matches!(outcome, Outcome::Forwarded | Outcome::Partly);
            if open && before != self.upnp.answer {
                self.reachability.reset();
            }
            if late && open && !testing {
                self.check_reach_again();
            }
        }
        if testing && let Some(check) = &mut self.port_check {
            check.forwarded(outcome, &router);
        }
    }

    // The router answered a later search: the server and Kad check our ports again, as in a port test.
    fn check_reach_again(&mut self) {
        let low_id = self.session.id().is_some_and(|id| id.is_low_id());
        let kad_firewalled = self.kad_info().is_some_and(|kad| kad.firewalled);
        if !low_id && !kad_firewalled {
            return;
        }
        self.user_log(LogLevel::Info, "UPnP: the router answered at last, checking the ports again".to_owned());
        if low_id {
            self.with_session(|session, ctx| {
                session.request_high_id_recheck("the router forwards the port", false, ctx);
            });
        }
        if kad_firewalled {
            self.recheck_kad();
        }
    }

    /// The end: the router is asked to remove our mappings once the rest is saved, a slow one holding the end back
    /// no longer than a while.
    pub(super) async fn unmap(&mut self) {
        let Some(changes) = self.upnp.changes.take() else {
            return;
        };
        let removed = async {
            if let Ok(Some(running)) = changes.await {
                running.close().await;
            }
        };
        if tokio::time::timeout(UNMAP_WAIT, removed).await.is_err() {
            tracing::info!("UPnP: the router did not remove our mappings in time; they end with their lease");
        }
    }

    /// Starts, restarts or stops the Gluetun port sync loop to match the effective configuration.
    pub(super) fn restart_gluetun(&mut self) {
        let config = gluetun_port_sync::effective_config(&self.preferences());
        if !config.enabled {
            let was_active = self.gluetun.active.take().is_some();
            self.gluetun.sync = None;
            self.gluetun.status = None;
            if was_active {
                self.restart_forwarding();
            }
            return;
        }
        if self.gluetun.active.as_ref() == Some(&config) {
            return;
        }
        let was_active = self.gluetun.active.is_some();
        self.gluetun.run = self.gluetun.run.wrapping_add(1);
        let run = self.gluetun.run;
        self.gluetun.status = Some(GluetunStatus { port: None, vpn_status: None, public_ip: None, error: None });
        let ticks = self.ticks.clone();
        let report: gluetun_port_sync::Report = Arc::new(move |update| {
            let _ = ticks.send(Tick::Gluetun(run, update));
        });
        let sync = GluetunPortSync::start(
            config.url.clone(),
            config.api_key.clone(),
            gluetun_port_sync::POLL_INTERVAL,
            report,
        );
        self.gluetun.active = Some(config);
        self.gluetun.sync = Some(sync);
        if !was_active {
            self.restart_forwarding();
        }
    }

    /// Handles a state change reported by the Gluetun port sync task.
    pub(super) fn gluetun_updated(&mut self, run: u64, update: GluetunUpdate) {
        if run != self.gluetun.run || !self.gluetun.is_active() {
            return;
        }
        let prev_error = self.gluetun.status.as_ref().and_then(|s| s.error.clone());
        let prev_port = self.gluetun.status.as_ref().and_then(|s| s.port);
        self.gluetun.status = Some(GluetunStatus {
            port: update.port,
            vpn_status: update.vpn_status.clone(),
            public_ip: update.public_ip.clone(),
            error: update.error.clone(),
        });
        if let Some(error) = &update.error {
            if prev_error.as_deref() != Some(error.as_str()) {
                self.user_log(LogLevel::Warning, format!("Gluetun: {error}"));
            }
            return;
        }
        if let Some(port) = update.port {
            if prev_port != Some(port) {
                let ip_note = update.public_ip.as_deref().map(|ip| format!(" (VPN IP {ip})")).unwrap_or_default();
                self.user_log(
                    LogLevel::Success,
                    format!("Gluetun: synced forwarded port {port} for TCP and UDP{ip_note}"),
                );
            }
            if self.applied.tcp_port != port || self.applied.udp_port != port {
                // Those kept, without what a rule of the schedule changes for a while.
                let mut changed = self.shared.preferences.borrow().clone();
                changed.tcp_port = port;
                changed.udp_port = port;
                let file = self.shared.dirs.config.join(preferences_codec::FILE_NAME);
                if let Err(e) = preferences_codec::save(&file, &changed) {
                    tracing::warn!("Cannot save {}: {e}", file.display());
                }
                self.shared.preferences.send_replace(changed);
                self.publish(EngineEvent::PreferencesChanged);
            }
            let actions = self.reachability.on_mapped_port_changed(port);
            self.apply_reachability_actions(actions);
        }
    }

    /// Stops the Gluetun port sync background loop on shutdown.
    pub(super) async fn stop_gluetun(&mut self) {
        self.gluetun.active = None;
        if let Some(sync) = self.gluetun.sync.take() {
            sync.stop().await;
        }
    }
}
