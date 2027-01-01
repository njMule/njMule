// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The engine's side of the `ed3k` node: what the node asks of the downloads, the shared files and the searches, and
//! what it is told.

use std::fmt;
use std::net::IpAddr;
use std::time::Instant;

use super::{Network, Rater, Tick, filter};
use crate::ed3k::host::{HostRequest, News};
use crate::ed3k::links::node_links;
use crate::ed3k::session::{Handle, Limits};
use crate::ed3k::shares::SharedEntry;
use crate::ed3k::socket::Blocked;
use crate::files::shared_files::SharedFile;
use crate::search::search_expr::SearchExpr;
use crate::search::search_manager::StartError;
use crate::search::search_parser;

/// Which hosts the IP filter blocks, as it stands at each call.
#[derive(Clone)]
pub struct IpBlocks(pub Blocked);

impl fmt::Debug for IpBlocks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("IpBlocks")
    }
}

impl Network {
    pub(super) fn ip_blocks_for_ed3k(&self) -> IpBlocks {
        let blocks = filter::ip_test(&self.ip_filter);
        IpBlocks(std::sync::Arc::new(move |ip| matches!(ip, IpAddr::V4(ip) if blocks(u32::from(ip)))))
    }

    /// The `ed3k` node started, or stopped.
    pub(super) fn ed3k_runs(&mut self, node: Option<Handle>) {
        let (for_downloads, for_uploads) = (node.clone(), node.clone());
        let trades = |node: Option<Handle>| {
            move |user_hash: &[u8; 16]| node.as_ref().is_some_and(|node| node.trades_with(user_hash))
        };
        self.downloads.set_over_ed3k(Box::new(trades(for_downloads)));
        self.uploads.set_over_ed3k(Box::new(trades(for_uploads)));
        self.ed3k = node;
        self.ed3k_second();
        self.settle_ed3k_port();
        self.restart_forwarding();
    }

    /// The port the `ed3k` node listens at by itself.
    pub(super) fn ed3k_udp_port(&self) -> Option<u16> {
        let node = self.ed3k.as_ref().filter(|node| !node.is_guest())?;
        node.local_addr().map(|address| address.port())
    }

    /// Has the `ed3k` node use the client UDP port while its number is the one others look for `ed3k` at, and a port of
    /// its own otherwise (`Protocol.md` §14.1).
    pub(super) fn settle_ed3k_port(&mut self) {
        let Some(node) = self.ed3k.clone() else {
            return;
        };
        let wanted = self.preferences().ed3k_port();
        if let Some(port) = self.client_port_for_guest(wanted) {
            node.share_port(port);
            tracing::info!("ed3k shares UDP port {wanted} with eD2K and Kad");
        } else if node.is_guest() {
            self.own_port_for(node, wanted);
        }
    }

    /// The `ed3k` node let its port go for Kad: Kad starts there, or the node takes it back.
    pub(super) fn ed3k_left_port(&mut self) {
        if self.kad_is_wanted() {
            self.start_kad();
        }
        if let Some(node) = self.ed3k.clone().filter(|node| !node.has_port()) {
            self.own_port_for(node, self.preferences().ed3k_port());
        }
    }

    fn own_port_for(&self, node: Handle, wanted: u16) {
        let ticks = self.ticks.clone();
        tokio::spawn(async move {
            node.leave_shared_port(wanted).await;
            let _ = ticks.send(Tick::Ed3kPortChanged);
        });
    }

    /// Whether the `ed3k` node holds the port Kad is about to open: it lets it go then, and Kad starts after that.
    pub(super) fn ed3k_lets_go_of(&self, port: u16) -> bool {
        let Some(node) = self.ed3k.clone().filter(|node| node.owns_port(port)) else {
            return false;
        };
        let ticks = self.ticks.clone();
        tokio::spawn(async move {
            node.let_port_go().await;
            let _ = ticks.send(Tick::Ed3kLeftPort);
        });
        true
    }

    pub(super) fn tell_ed3k(&self, news: News) {
        if let Some(node) = &self.ed3k {
            node.tell(news);
        }
    }

    /// Has a search the user started looked for on `ed3k` too.
    pub(super) fn search_on_ed3k(&mut self, search: u64, expression: SearchExpr) {
        if self.ed3k.is_some() {
            self.searches.also_on_ed3k(search);
            self.tell_ed3k(News::Search { search, expression });
        }
    }

    /// Without a server and Kad, a search goes to `ed3k` alone.
    pub(super) fn start_search_on_ed3k(&mut self, query: &str) -> Result<u64, StartError> {
        if self.ed3k.is_none() {
            return Err(StartError::Unavailable("Not connected to a server or to Kad.".to_owned()));
        }
        let expression = search_parser::parse(query).map_err(StartError::Syntax)?;
        let mut effects = Vec::new();
        let search = self.searches.start_on_ed3k(expression.clone(), &mut effects);
        self.known_searches.insert(search);
        self.tell_ed3k(News::Search { search, expression });
        self.search_effects(effects);
        Ok(search)
    }

    /// Once a second: the index nodes to use, and the limits in force, half of each for `ed3k` while eD2K uses the line
    /// too.
    pub(super) fn ed3k_second(&mut self) {
        let Some(node) = &self.ed3k else {
            return;
        };
        let preferences = self.preferences();
        node.set_limits(Limits {
            joint_downloads: preferences.ed3k_joint_downloads,
            max_upload_kibps: preferences.max_upload_kibps,
            max_download_kibps: preferences.max_download_kibps,
            ed2k_uploads: self.uploads.slot_count() > 0,
            ed2k_downloads: self.downloads.is_receiving(),
        });
        node.set_disk_load(preferences.hashing_disk_load);
        let of_server = self.server_index_node.clone().filter(|_| preferences.ed3k_server_index_node);
        node.set_index_nodes(node_links(&preferences.ed3k_index_nodes).map(str::to_owned).chain(of_server).collect());
    }

    /// What `ed3k` moved since the last time counts in the limits and rates of eD2K.
    pub(super) fn count_ed3k(&mut self) {
        let Some(node) = &self.ed3k else {
            return;
        };
        let (sent, received) = node.take_moved();
        if sent > 0 {
            self.uploads.sent_over_ed3k(sent, Instant::now());
        }
        if received > 0 {
            self.downloads.charge(received);
        }
    }

    pub(super) fn ed3k_request(&mut self, request: HostRequest) {
        match request {
            HostRequest::Shares(answer) => {
                let _ = answer.send(self.shared_files.files().map(shared).collect());
            }
            HostRequest::Wanted(answer) => {
                let _ = answer.send(self.downloads.wanted_on_ed3k());
            }
            HostRequest::Reserve { file, pieces, part, most, answer } => {
                let blocks = self.downloads.reserve_blocks(&file, &pieces, part, most);
                if let Err(unheard) = answer.send(blocks) {
                    let ours = self.shared.our_hello();
                    self.downloads.release_blocks(&file, &unheard, &ours);
                }
            }
            HostRequest::Release { file, blocks } => {
                let ours = self.shared.our_hello();
                self.downloads.release_blocks(&file, &blocks, &ours);
                self.after_downloads();
            }
            HostRequest::Deliver { file, start, data } => {
                let ours = self.shared.our_hello();
                self.downloads.received_block(&file, start, &data, &ours);
                self.after_downloads();
            }
            HostRequest::HashSet { file, hashes, answer } => {
                let _ = answer.send(self.downloads.supply_hash_set(&file, hashes));
                self.after_downloads();
            }
            HostRequest::Discard { file, ranges } => {
                let ours = self.shared.our_hello();
                self.downloads.discard_unchecked(&file, &ranges, &ours);
                self.after_downloads();
            }
            HostRequest::Found { search, results } => {
                let mut effects = Vec::new();
                let preferences = self.preferences();
                let rater = &mut Rater::of(&mut self.spam, &preferences);
                self.searches.ed3k_results(search, results, rater, &mut effects);
                self.search_effects(effects);
            }
        }
    }
}

fn shared(file: &SharedFile) -> SharedEntry {
    SharedEntry {
        ed2k: file.hash,
        size: file.size,
        name: file.name.clone(),
        path: file.path.clone(),
        mtime: file.mtime,
    }
}
