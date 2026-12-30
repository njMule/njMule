// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! First contact with the network: signed node lists and the nodes taken from them (`extensions/bootstrap.md`).

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::Path;

use prost::Message;
use rand::seq::SliceRandom;

use crate::ed3k::identity::{NodeId, verify_strict};
use crate::ed3k::links::Ed3kNodesLink;
use crate::ed3k::node::Node;
use crate::ed3k::obfs::NetworkId;
use crate::ed3k::transport::{BlockGroup, HostGroup, SiteGroup};
use crate::ed3k::wire::{NodeFile, NodeList, decode_compact_nodes};
use crate::persist::atomic_files;

/// The public list of the `ed3k` network any client may use (§3.1 of the extension).
pub const PUBLIC_SOURCE: &str = "ed3k:nodes?url=https%3A%2F%2Femule-qt.org%2Fpub%2Fnodes.ed3knod&key=davfofchnzlgiiosx4wofu7zdxhaquqqzmwrk5g6v3tz4bgrnn2a";
/// The sources of node lists the user added, one link per line.
pub const SOURCES_FILE: &str = "node-sources.txt";

const HEADER: &[u8; 8] = b"ed3knod\x01";
const SIGNED_PREFIX: &[u8] = b"ed3k v1 nodes";
const NET_TAG_CONTEXT: &str = "ed3k v1 nodes net";
const MAX_LIST: usize = 32 * 1024;
const MAX_AHEAD: u64 = 60 * 60;
const MAX_AGE: u64 = 30 * 24 * 60 * 60;
const MAX_NODES: usize = 200;
const TAKEN: usize = 50;
const PER_SITE: usize = 2;
const PER_BLOCK: usize = 8;

/// The nodes of a list signed with `key` for our network, not older than a month at `now`, in Unix time.
pub fn read_list(
    data: &[u8],
    key: &[u8; 32],
    net: NetworkId,
    now: u64,
) -> Result<Vec<(NodeId, SocketAddr)>, &'static str> {
    let signed = data.strip_prefix(HEADER).filter(|_| data.len() <= MAX_LIST).ok_or("not a node list")?;
    let file = NodeFile::decode(signed).map_err(|_| "the node list cannot be read")?;
    let signature = file.sigs.iter().find(|sig| sig.alg == 1).and_then(|sig| sig.sig.as_slice().try_into().ok());
    let message = [SIGNED_PREFIX, &file.body].concat();
    if file.key != key || !signature.is_some_and(|signature| verify_strict(key, &message, &signature)) {
        return Err("the node list is not signed by its source");
    }
    let list = NodeList::decode(file.body.as_slice()).map_err(|_| "the node list cannot be read")?;
    let tag = net.0.map(|id| blake3::derive_key(NET_TAG_CONTEXT, &id));
    if list.net_tag != tag.as_ref().and_then(|tag| tag.get(..16)).unwrap_or_default() {
        return Err("the node list is of another network");
    }
    if list.created > now.saturating_add(MAX_AHEAD) || list.created < now.saturating_sub(MAX_AGE) {
        return Err("the node list is too old, or from the future");
    }
    let mut nodes = Vec::new();
    for (bytes, ipv6) in [(&list.nodes4, false), (&list.nodes6, true)] {
        let family = decode_compact_nodes(bytes, ipv6).map_err(|_| "the node list cannot be read")?;
        nodes.extend(family.into_iter().take(MAX_NODES).map(|(id, address)| (NodeId(id), address)));
    }
    Ok(nodes)
}

/// Some nodes of a list to dial, drawn by chance: one per host, few per network.
pub fn sample(node: &Node, mut nodes: Vec<(NodeId, SocketAddr)>) -> Vec<(NodeId, SocketAddr)> {
    nodes.shuffle(&mut rand::rng());
    let (mut hosts, mut sites, mut blocks) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut taken = Vec::new();
    for (id, address) in nodes {
        let ours = id == node.id() || node.adopted_endpoint(address.is_ipv6()) == Some(address);
        if ours || !node.is_acceptable(address) || !node.speaks(address.is_ipv6()) {
            continue;
        }
        let ip = address.ip();
        let host: &mut usize = hosts.entry(HostGroup::of(ip)).or_default();
        let site: &mut usize = sites.entry(SiteGroup::of(ip)).or_default();
        let block: &mut usize = blocks.entry(BlockGroup::of(ip)).or_default();
        if !node.is_named_network() && (*host >= 1 || *site >= PER_SITE || *block >= PER_BLOCK) {
            continue;
        }
        for count in [host, site, block] {
            *count = count.saturating_add(1);
        }
        taken.push((id, address));
        if taken.len() >= TAKEN {
            break;
        }
    }
    taken
}

/// The sources of node lists: the public one, then those the user added.
pub fn sources(directory: &Path) -> Vec<Ed3kNodesLink> {
    let added =
        atomic_files::read(&directory.join(SOURCES_FILE), |data| Ok(String::from_utf8_lossy(data).into_owned()))
            .unwrap_or_default();
    let mut all: Vec<Ed3kNodesLink> = Vec::new();
    for source in std::iter::once(PUBLIC_SOURCE).chain(added.lines()).filter_map(Ed3kNodesLink::parse) {
        if !all.contains(&source) {
            all.push(source);
        }
    }
    all
}

/// Keeps a source the user added; false when it was known.
pub fn add_source(directory: &Path, source: &Ed3kNodesLink) -> io::Result<bool> {
    let known = sources(directory);
    if known.contains(source) {
        return Ok(false);
    }
    let lines: Vec<String> = known.iter().skip(1).chain(std::iter::once(source)).map(Ed3kNodesLink::to_uri).collect();
    atomic_files::write(&directory.join(SOURCES_FILE), lines.join("\n").as_bytes())?;
    Ok(true)
}
