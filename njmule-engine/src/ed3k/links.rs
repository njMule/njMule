// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ed3k:` links: a file, a node (`Protocol.md` §13.2) and a source of node lists (`extensions/bootstrap.md` §3).

use std::net::SocketAddr;

use data_encoding::{BASE32_NOPAD, HEXLOWER, HEXLOWER_PERMISSIVE};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use url::Url;

use crate::ed3k::identity::NodeId;

const MAX_LINK: usize = 8 * 1024;
// What RFC 3986 leaves unreserved.
const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

/// A file by its BLAKE3 root and size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed3kFileLink {
    pub root: [u8; 32],
    pub size: u64,
    pub name: Option<String>,
    pub ed2k: Option<[u8; 16]>,
}

/// A node and where it listens, one endpoint per family at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed3kNodeLink {
    pub id: NodeId,
    pub endpoints: Vec<SocketAddr>,
}

/// Where signed node lists are found, and the key that signs them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed3kNodesLink {
    pub url: String,
    pub public_key: [u8; 32],
}

/// The `ed3k:node` links of a text with one on each line.
pub fn node_links(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// The first line of such a text that is no link to a node, if any.
pub fn invalid_node_link(text: &str) -> Option<&str> {
    node_links(text).find(|link| Ed3kNodeLink::parse(link).is_none())
}

impl Ed3kFileLink {
    pub fn parse(link: &str) -> Option<Self> {
        let parameters = Parameters::of(link, "file")?;
        let digits = parameters.one("sz")??;
        let plain = digits == "0" || (!digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit()));
        Some(Self {
            root: key(&parameters.one("b3")??)?,
            size: plain.then(|| digits.parse().ok())??,
            name: parameters.one("dn")?,
            ed2k: match parameters.one("ed2k")? {
                Some(hex) => Some(HEXLOWER_PERMISSIVE.decode(hex.as_bytes()).ok()?.try_into().ok()?),
                None => None,
            },
        })
    }

    pub fn to_uri(&self) -> String {
        let mut link = format!("ed3k:file?b3={}&sz={}", base32(&self.root), self.size);
        if let Some(name) = &self.name {
            link.push_str(&format!("&dn={}", utf8_percent_encode(name, ESCAPED)));
        }
        if let Some(hash) = &self.ed2k {
            link.push_str(&format!("&ed2k={}", HEXLOWER.encode(hash)));
        }
        link
    }
}

impl Ed3kNodeLink {
    pub fn parse(link: &str) -> Option<Self> {
        let parameters = Parameters::of(link, "node")?;
        let endpoints: Vec<SocketAddr> =
            parameters.all("ep").map(|text| endpoint(&text?)).collect::<Option<Vec<SocketAddr>>>()?;
        let one_each = |ipv6| endpoints.iter().filter(|at| at.is_ipv6() == ipv6).count() <= 1;
        if endpoints.is_empty() || !one_each(false) || !one_each(true) {
            return None;
        }
        Some(Self { id: NodeId::parse_hex(&parameters.one("id")??)?, endpoints })
    }
}

impl Ed3kNodesLink {
    pub fn parse(link: &str) -> Option<Self> {
        let parameters = Parameters::of(link, "nodes")?;
        let url = parameters.one("url")??;
        Url::parse(&url).ok().filter(|url| url.scheme() == "https" && url.has_host())?;
        Some(Self { url, public_key: key(&parameters.one("key")??)? })
    }

    pub fn to_uri(&self) -> String {
        format!("ed3k:nodes?url={}&key={}", utf8_percent_encode(&self.url, ESCAPED), base32(&self.public_key))
    }
}

// The parameters of a link, in order, their values not decoded yet.
struct Parameters<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Parameters<'a> {
    fn of(link: &'a str, kind: &str) -> Option<Self> {
        let link = link.trim();
        if link.len() > MAX_LINK || link.contains('#') {
            return None;
        }
        let (scheme, rest) = link.split_once(':')?;
        let (named, query) = rest.split_once('?')?;
        if !scheme.eq_ignore_ascii_case("ed3k") || named != kind {
            return None;
        }
        Some(Self(query.split('&').filter_map(|parameter| parameter.split_once('=')).collect()))
    }

    fn all(&self, name: &str) -> impl Iterator<Item = Option<String>> {
        self.0.iter().filter(move |(known, _)| *known == name).map(|(_, value)| decoded(value))
    }

    // None for a link that is invalid, as it gives the parameter twice or wrongly.
    fn one(&self, name: &str) -> Option<Option<String>> {
        let mut values = self.all(name);
        match (values.next(), values.next()) {
            (None, _) => Some(None),
            (Some(value), None) => value.map(Some),
            _ => None,
        }
    }
}

fn decoded(value: &str) -> Option<String> {
    let mut rest = value;
    while let Some((_, escape)) = rest.split_once('%') {
        if !escape.get(..2)?.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        rest = escape;
    }
    percent_decode_str(value).decode_utf8().ok().map(|text| text.into_owned())
}

// 32 bytes in base32, in either case, whose padding may be there.
fn key(text: &str) -> Option<[u8; 32]> {
    let text = text.to_ascii_uppercase();
    let bare = text.trim_end_matches('=');
    if bare.len() != text.len() && !text.len().is_multiple_of(8) {
        return None;
    }
    BASE32_NOPAD.decode(bare.as_bytes()).ok()?.try_into().ok()
}

fn base32(key: &[u8; 32]) -> String {
    BASE32_NOPAD.encode(key).to_ascii_lowercase()
}

// An address and port written one way only: no zone, no leading zero.
fn endpoint(text: &str) -> Option<SocketAddr> {
    let address: SocketAddr = text.parse().ok()?;
    let port = text.rsplit_once(':')?.1;
    let plain = address.port() != 0 && !port.starts_with('0') && !text.contains('%');
    (plain && address.ip().to_canonical() == address.ip()).then_some(address)
}
