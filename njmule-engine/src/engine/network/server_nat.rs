// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Firewalled clients met with the help of eD2K servers while we are firewalled too: what
//! [`ServerNat`](crate::peer::server_nat::ServerNat) asks for goes out over the server session and the client UDP port,
//! and the connections it opens go through the routers as those of a rendezvous on Kad do.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use super::{Network, Notice, Tick};
use crate::config::obfuscation_mode::ObfuscationMode;
use crate::peer::nat_traversal::Told;
use crate::peer::server_nat::{Action, Home, Meeting, Now, ServerNat};
use crate::persist::format::server_met::Server;
use crate::protocol::ed2k::server_datagrams;
use crate::protocol::ed2k::server_nat_messages::{NatCallbackRequested, PrNatMessage};
use crate::protocol::packet::opcodes::server_udp;
use crate::protocol::packet::{Packet, protocol};
use crate::server::server_list::{self, Address, ServerList};
use crate::server::server_route::ServerRoute;

/// The servers whose datagrams the client UDP port takes, by address, with the key they come obfuscated with (0: plain).
pub(super) type Introducers = Arc<Mutex<HashMap<u32, u32>>>;

impl Network {
    /// Our client UDP port while servers may introduce firewalled clients to us on it, else 0.
    pub(super) fn traversal_port(&self) -> u16 {
        if self.preferences().router_traversal() && self.traversal().is_some() { self.kad_udp_port() } else { 0 }
    }

    /// Once a second: what servers ask of us to introduce clients, and those we asked for.
    pub(super) fn server_nat_second(&mut self) {
        self.introducer_changed();
        self.with_server_nat(|nat, now| nat.tick(now));
    }

    /// Our session with the server, or whether clients can be met, may have changed.
    pub(super) fn introducer_changed(&mut self) {
        let home = self.session.introducer().filter(|_| self.traversal_port() != 0);
        self.take_datagrams_of(home);
        self.with_server_nat(|nat, now| nat.logged_in(home, now.at));
    }

    /// What a server says of firewalled clients over our session.
    pub(super) fn server_introduces(&mut self, notice: &Notice) {
        let server = self.session.server().map_or(Ipv4Addr::UNSPECIFIED, |server| Ipv4Addr::from(server.ip));
        self.with_server_nat(|nat, now| match notice {
            Notice::ServerNatConfig(tags) => nat.take_tags(*tags, now.at),
            Notice::LowIdHolePunchInfo(info) => nat.hole_punch_info(info, now),
            Notice::LowIdHolePunchFail(failed) => nat.hole_punch_failed(failed, now),
            Notice::NatCallbackRequested(callback) => nat.callback(server, callback, now),
            Notice::NatWake(wake) => nat.wake(*wake),
            _ => {}
        });
    }

    /// A server's packet on the client UDP port.
    pub(super) fn introducer_datagram(&mut self, from: SocketAddr, packet: &Packet) {
        let SocketAddr::V4(server) = from else {
            return;
        };
        let heard = match (packet.protocol(), packet.opcode()) {
            (protocol::NAT, _) => PrNatMessage::from_packet(packet)
                .map(|message| self.with_server_nat(|nat, now| nat.registry(from, &message, now))),
            (protocol::EDONKEY, server_udp::NAT_CALLBACKREQUESTED_UDP) => NatCallbackRequested::decode(packet)
                .map(|callback| self.with_server_nat(|nat, now| nat.callback(*server.ip(), &callback, now))),
            _ => Ok(()),
        };
        if let Err(e) = heard {
            tracing::debug!("Bad introduction from {from}: {e}");
        }
    }

    /// Works with what servers say of firewalled clients, then does what that asks for.
    pub(super) fn with_server_nat(&mut self, work: impl FnOnce(&mut ServerNat, &Now<'_>)) {
        let our_ip = self.address_seen_by_server();
        let servers = &self.servers;
        let now = Now {
            at: Instant::now(),
            udp_port: self.kad_udp_port(),
            crypt_options: super::kad::callback_options(self.preferences().obfuscation),
            sealed: &|server| sealed_route(servers, server, our_ip),
            takes_foreign: &|server| takes_foreign(servers, server),
        };
        work(&mut self.server_nat, &now);
        self.introduce();
    }

    /// Does what the meetings with firewalled clients ask for.
    pub(super) fn introduce(&mut self) {
        for action in self.server_nat.take_actions() {
            match action {
                Action::Session(packet) => {
                    self.session.send(packet);
                }
                Action::Datagram(route, packet) => {
                    if let (true, SocketAddr::V4(server)) = (route.is_obfuscated(), route.target) {
                        self.introducers().insert(u32::from(*server.ip()), route.key);
                    }
                    self.send_on_client_port(|socket| socket.send_to_server(&route, &packet));
                }
                Action::Registry(to, message) => {
                    self.send_on_client_port(|socket| socket.send_to_registry(to, &message));
                }
                Action::AskKey(server) => {
                    if let Some(server) = known(&self.servers, server) {
                        let address = server_list::address_of(&server);
                        let effects = self.pinger.ping(&address, &self.servers, &mut self.random);
                        self.effects(effects);
                    }
                }
                Action::Meet(meeting) => self.meet(meeting),
                Action::Unreachable(target) => self.downloads.not_met(target.server, target.low_id),
            }
        }
    }

    // The connection, when it opens, goes to the greetings; what we asked for is told how it ended.
    fn meet(&mut self, meeting: Meeting) {
        let Meeting { target, at, user_hash, dials } = meeting;
        let Some(traversal) = self.traversal().filter(|_| self.may_meet(at)) else {
            tracing::debug!("Not meeting the client a server told of at {at}");
            if let Some(target) = target {
                self.with_server_nat(|nat, _| nat.met(target, false));
            }
            return;
        };
        let opening = traversal.meet(Told { at, user_hash, asked: target.is_some(), dials });
        let ticks = self.ticks.clone();
        tokio::spawn(async move {
            let opened = opening.await;
            if let Err(e) = &opened {
                tracing::debug!("No connection with a client a server told of: {e}");
            }
            if let Some(target) = target {
                let _ = ticks.send(Tick::Met(target, opened.is_ok()));
            }
        });
    }

    // A server must not have us send to our LAN, to ourselves, or to whom we refuse.
    fn may_meet(&self, at: SocketAddr) -> bool {
        let IpAddr::V4(address) = at.ip() else {
            return false;
        };
        let ip = u32::from(address);
        at.port() != 0
            && server_list::is_usable(ip)
            && !self.is_filtered_lan(ip)
            && !(self.ip_blocks())(ip)
            && !self.uploads.is_banned(at.ip(), Instant::now())
            && SocketAddr::from((Ipv4Addr::from(self.our_public_ip()), self.kad_udp_port())) != at
    }

    // The datagrams of the server we are logged in to come on the client UDP port, with the key it gave us last. Those
    // of other servers are taken from when they are asked, until the session ends.
    fn take_datagrams_of(&self, home: Option<Home>) {
        let mut introducers = self.introducers();
        let Some(home) = home else {
            introducers.clear();
            return;
        };
        let key = sealed_route(&self.servers, home.server, self.address_seen_by_server()).map_or(0, |route| route.key);
        introducers.insert(u32::from(*home.server.ip()), key);
    }

    fn introducers(&self) -> std::sync::MutexGuard<'_, HashMap<u32, u32>> {
        self.introducers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How a server takes obfuscated datagrams from us: none until it gave the key for our address.
pub(super) fn sealed_route(servers: &ServerList, server: SocketAddrV4, our_ip: u32) -> Option<ServerRoute> {
    ServerRoute::of(&known(servers, server)?, our_ip, ObfuscationMode::Required)
}

/// Whether a known server passes on requests of clients that are not logged in to it.
pub(super) fn takes_foreign(servers: &ServerList, server: SocketAddrV4) -> bool {
    known(servers, server)
        .is_some_and(|server| server.udp_flags().unwrap_or(0) & u64::from(server_datagrams::UDP_NATT_EXTENSION) != 0)
}

fn known(servers: &ServerList, server: SocketAddrV4) -> Option<Server> {
    let (ip, port) = (u32::from(*server.ip()), server.port());
    // A server known by its host name is kept under that.
    let by_name = || servers.all().into_iter().find(|known| known.ip == ip && known.port == port);
    servers.get(&Address::new(ip, port)).cloned().or_else(by_name)
}
