// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Source exchange, second form: clients ask each other for more sources of a file. Answers of version 1 and 2 carry
//! eD2K ids, versions 3 and 4 the address in host order; version 2 adds the user hash and version 4 the connect
//! options. Between clients that both announce it, the extended form of version 1 gives each source tags instead: its
//! IPv6 address, and for a firewalled one the ways to it.

use std::net::{Ipv4Addr, Ipv6Addr};

use crate::protocol::ed2k::hello::{Hello, NO_IPV4};
use crate::protocol::ed2k::nat_traversal_messages::OPTION_DIRECT_CALLBACK;
use crate::protocol::ed2k::server_messages::LOW_ID_LIMIT;
use crate::protocol::io::{DecodeError, EncodeError, PacketWriter, StringEncoding};
use crate::protocol::packet::opcodes::extended;
use crate::protocol::packet::{Packet, protocol};
use crate::protocol::tag::tag_codec::{read_ed2k_list, write_ed2k_list};
use crate::protocol::tag::{Ed2kTagFormat, Tag, TagName, client_tag, tags};
use crate::util::{ipv4, ipv6};

/// The highest version we speak.
pub const VERSION: u8 = 4;
/// The version of the extended form.
pub const EXTENDED_VERSION: u8 = 1;
/// Sources per answer at most.
pub const MAX_SOURCES: usize = 501;

// Tags of one source of an extended answer at most.
const MAX_SOURCE_TAGS: usize = 16;

/// How a firewalled source is reached besides through its server: by a datagram to it, or through its Kad buddy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Route {
    /// The IPv4 address it connects from, 0 when unknown, and its UDP ports there.
    pub ip: u32,
    pub udp_port: u16,
    pub kad_port: u16,
    pub buddy: Option<BuddyRoute>,
}

/// The Kad buddy of a firewalled source, which knows it by `id`: the complement of its Kad id, big-endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuddyRoute {
    pub ip: u32,
    pub udp_port: u16,
    pub id: [u8; 16],
}

/// Who answers offers a firewalled asker to be its Kad buddy, over the same connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuddyOffer {
    pub ip: u32,
    pub tcp_port: u16,
    pub kad_port: u16,
}

/// A source with the ways to it that only the extended form carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtendedSource {
    pub source: Source,
    pub route: Route,
}

impl From<Source> for ExtendedSource {
    fn from(source: Source) -> Self {
        Self { source, route: Route::default() }
    }
}

impl ExtendedSource {
    /// A client that greeted us from `seen`, as others may be told of it: none unless it has a LowID.
    pub fn firewalled(hello: &Hello, seen: Ipv4Addr) -> Option<Self> {
        if hello.client_id == 0 || hello.client_id >= LOW_ID_LIMIT {
            return None;
        }
        let public = ipv4::is_unicast_public_candidate(u32::from(seen)) && !ipv4::is_lan(u32::from(seen));
        let route = Route {
            ip: if public { u32::from(seen) } else { 0 },
            udp_port: hello.udp_port(),
            kad_port: hello.kad_port(),
            buddy: None,
        };
        let mut crypt_options = hello.connect_options();
        if public && route.kad_port != 0 && hello.supports_direct_callback() {
            crypt_options |= OPTION_DIRECT_CALLBACK;
        }
        let source = Source {
            ip: 0,
            low_id: hello.client_id,
            port: hello.listen_port(),
            server_ip: hello.server_ip,
            server_port: hello.server_port,
            user_hash: Some(hello.user_hash),
            crypt_options,
            ipv6: hello.ipv6(),
        };
        Some(Self { source, route })
    }

    // Some clients give up on the whole answer at a tag they do not know: the user hash, which they have no tag for,
    // goes only to those that skip them.
    fn tags(&self, skips_tags: bool) -> Vec<Tag> {
        let Self { source, route } = self;
        let mut tags = Vec::with_capacity(10);
        if source.server_ip != 0 {
            tags.push(address(client_tag::EMULE_SERVERIP, source.server_ip));
            tags.push(int(client_tag::EMULE_SERVERTCP, source.server_port.into()));
        }
        if let Some(address) = source.ipv6 {
            tags.push(hash(client_tag::MOD_IP_V6, address.octets()));
        }
        if route.ip != 0 {
            tags.push(address(client_tag::EMULE_ADDRESS, route.ip));
            if route.udp_port != 0 || route.kad_port != 0 {
                let ports = u64::from(route.kad_port) << 16 | u64::from(route.udp_port);
                tags.push(int(client_tag::EMULE_UDPPORTS, ports));
            }
        }
        if let Some(buddy) = &route.buddy {
            tags.push(address(client_tag::EMULE_BUDDYIP, buddy.ip));
            tags.push(int(client_tag::EMULE_BUDDYUDP, buddy.udp_port.into()));
            tags.push(hash(client_tag::EMULE_SERVINGBUDDYID, buddy.id));
        }
        if skips_tags {
            if let Some(user_hash) = source.user_hash {
                tags.push(hash(client_tag::EMULE_USERHASH, user_hash));
            }
            if source.crypt_options != 0 {
                tags.push(int(client_tag::EMULE_CONOPTS, source.crypt_options.into()));
            }
        }
        tags
    }
}

/// An answer of the extended form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtendedAnswer {
    pub file: [u8; 16],
    pub sources: Vec<ExtendedSource>,
    pub offer: Option<BuddyOffer>,
}

impl From<Answer> for ExtendedAnswer {
    fn from(answer: Answer) -> Self {
        Self { file: answer.file, sources: answer.sources.into_iter().map(Into::into).collect(), offer: None }
    }
}

impl ExtendedAnswer {
    /// Per source its id, port and tags, those every client knows unless it `skips_tags`; an offer goes last, as a
    /// source at the address of who makes it.
    pub fn encode(&self, skips_tags: bool) -> Result<Packet, EncodeError> {
        let count = self.sources.len().saturating_add(usize::from(self.offer.is_some()));
        let mut out = PacketWriter::new();
        out.u8(EXTENDED_VERSION).hash16(&self.file).count16(at_most(count)?)?;
        for told in &self.sources {
            let source = &told.source;
            // A LowID goes in network order, as the bytes of an address do.
            let id = if source.is_low_id() {
                source.low_id.swap_bytes()
            } else if source.is_ipv6_only() {
                source.low_id
            } else {
                ipv4::to_ed2k(source.ip)
            };
            write_record(&mut out, id, source.port, &told.tags(skips_tags))?;
        }
        if let Some(offer) = &self.offer {
            let tag = int(client_tag::MOD_BUDDY_OFFER, offer.kad_port.into());
            write_record(&mut out, ipv4::to_ed2k(offer.ip), offer.tcp_port, &[tag])?;
        }
        Ok(Packet::written(protocol::EMULE, extended::ANSWERSOURCES2, out))
    }

    /// Reads an answer, skipping the tags it does not know. The buddy of a source is taken only from a client that
    /// `skips_tags`: others tell ids that buddies do not know their clients by.
    pub fn decode(packet: &Packet, skips_tags: bool) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let version = input.u8()?;
        if version != EXTENDED_VERSION {
            return Err(DecodeError::new(format!("extended source exchange version {version}")));
        }
        let file = input.hash16()?;
        let count = usize::from(input.u16()?);
        if count > MAX_SOURCES {
            return Err(DecodeError::new(format!("{count} sources in one answer")));
        }
        let mut answer = Self { file, sources: Vec::with_capacity(count), offer: None };
        for _ in 0..count {
            let id = input.u32()?;
            let port = input.u16()?;
            let tag_count = input.u8()?;
            let tags = read_ed2k_list(&mut input, u64::from(tag_count), MAX_SOURCE_TAGS)?;
            if let Some(kad_port) = tags::int_value(&tags, client_tag::MOD_BUDDY_OFFER) {
                answer.offer = Some(BuddyOffer { ip: ipv4::from_ed2k(id), tcp_port: port, kad_port: low16(kad_port) });
                continue;
            }
            let (ip, low_id) = decode_extended_id(id);
            let ports = tags::int_value(&tags, client_tag::EMULE_UDPPORTS).unwrap_or(0);
            let source = Source {
                ip,
                low_id,
                port,
                server_ip: address_of(&tags, client_tag::EMULE_SERVERIP),
                server_port: port_of(&tags, client_tag::EMULE_SERVERTCP),
                user_hash: tags::hash_value(&tags, client_tag::EMULE_USERHASH),
                crypt_options: u8::try_from(tags::int_value(&tags, client_tag::EMULE_CONOPTS).unwrap_or(0))
                    .unwrap_or(0),
                ipv6: tags::hash_value(&tags, client_tag::MOD_IP_V6).and_then(|hash| ipv6::public_of(&hash)),
            };
            // A source with an address of its own is connected to.
            let route = if source.is_low_id() {
                Route {
                    ip: address_of(&tags, client_tag::EMULE_ADDRESS),
                    udp_port: low16(ports),
                    kad_port: low16(ports >> 16),
                    buddy: buddy_of(&tags).filter(|_| skips_tags),
                }
            } else {
                Route::default()
            };
            answer.sources.push(ExtendedSource { source, route });
        }
        Ok(answer)
    }
}

fn write_record(out: &mut PacketWriter, id: u32, port: u16, tags: &[Tag]) -> Result<(), EncodeError> {
    out.u32(id).u16(port).count8(tags.len())?;
    write_ed2k_list(out, tags, Ed2kTagFormat::New, StringEncoding::Utf8)
}

fn buddy_of(tags: &[Tag]) -> Option<BuddyRoute> {
    let buddy = BuddyRoute {
        ip: address_of(tags, client_tag::EMULE_BUDDYIP),
        udp_port: port_of(tags, client_tag::EMULE_BUDDYUDP),
        id: tags::hash_value(tags, client_tag::EMULE_SERVINGBUDDYID)?,
    };
    (buddy.ip != 0 && buddy.udp_port != 0).then_some(buddy)
}

fn address_of(tags: &[Tag], id: u8) -> u32 {
    ipv4::from_ed2k(low32(tags::int_value(tags, id).unwrap_or(0)))
}

fn port_of(tags: &[Tag], id: u8) -> u16 {
    low16(tags::int_value(tags, id).unwrap_or(0))
}

fn decode_extended_id(raw_id: u32) -> (u32, u32) {
    if raw_id == NO_IPV4 {
        return (0, NO_IPV4);
    }
    if raw_id < LOW_ID_LIMIT {
        return (0, raw_id);
    }
    // Extended source exchange encodes LowIDs in network byte order (`htonl(LowID)`), which reads as a value whose
    // least-significant byte is 0 (ending in `.0`, never a valid public IPv4).
    let swapped = raw_id.swap_bytes();
    if swapped < LOW_ID_LIMIT {
        return (0, swapped);
    }
    (ipv4::from_ed2k(raw_id), 0)
}

/// A source; `ip` is in host order, zero for a LowID with `low_id` set or, with [`NO_IPV4`], for a source at its IPv6
/// address alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub ip: u32,
    pub low_id: u32,
    pub port: u16,
    pub server_ip: u32,
    pub server_port: u16,
    pub user_hash: Option<[u8; 16]>,
    pub crypt_options: u8,
    pub ipv6: Option<Ipv6Addr>,
}

impl Source {
    /// A source reached at its IPv6 address alone.
    pub fn ipv6_only(address: Ipv6Addr, port: u16, user_hash: Option<[u8; 16]>) -> Self {
        Self {
            ip: 0,
            low_id: NO_IPV4,
            port,
            server_ip: 0,
            server_port: 0,
            user_hash,
            crypt_options: 0,
            ipv6: Some(address),
        }
    }

    pub fn is_low_id(&self) -> bool {
        self.ip == 0 && self.low_id != NO_IPV4
    }

    pub fn is_ipv6_only(&self) -> bool {
        self.ip == 0 && self.low_id == NO_IPV4
    }
}

/// An answer with the sources of `file`, in a version from 1 to [`VERSION`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub version: u8,
    pub file: [u8; 16],
    pub sources: Vec<Source>,
}

impl Answer {
    /// The answer of its version; sources at an IPv6 address alone are left out.
    pub fn encode(&self) -> Result<Packet, EncodeError> {
        if !(1..=VERSION).contains(&self.version) {
            return Err(EncodeError::new(format!("source exchange version {}", self.version)));
        }
        let sent: Vec<&Source> = self.sources.iter().filter(|s| !s.is_ipv6_only()).collect();
        let mut out = PacketWriter::new();
        out.u8(self.version).hash16(&self.file).count16(at_most(sent.len())?)?;
        for s in sent {
            let id = if s.is_low_id() {
                s.low_id
            } else if self.version >= 3 {
                s.ip
            } else {
                ipv4::to_ed2k(s.ip)
            };
            out.u32(id).u16(s.port).u32(ipv4::to_ed2k(s.server_ip)).u16(s.server_port);
            if self.version >= 2 {
                out.hash16(&s.user_hash.unwrap_or_default());
            }
            if self.version >= 4 {
                out.u8(s.crypt_options);
            }
        }
        Ok(Packet::written(protocol::EMULE, extended::ANSWERSOURCES2, out))
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let version = input.u8()?;
        if !(1..=VERSION).contains(&version) {
            return Err(DecodeError::new(format!("source exchange version {version}")));
        }
        let file = input.hash16()?;
        let count = usize::from(input.u16()?);
        if count > MAX_SOURCES || count.checked_mul(entry_size(version)) != Some(input.remaining()) {
            return Err(DecodeError::new(format!("{count} sources do not fill the answer")));
        }
        let mut sources = Vec::with_capacity(count);
        for _ in 0..count {
            let mut id = input.u32()?;
            let port = input.u16()?;
            let server_ip = ipv4::from_ed2k(input.u32()?);
            let server_port = input.u16()?;
            let user_hash = if version >= 2 { Some(input.hash16()?) } else { None };
            let crypt_options = if version >= 4 { input.u8()? } else { 0 };
            let mut low = id < LOW_ID_LIMIT;
            // Some clients send a LowID in versions 3 and 4 with its bytes swapped, which reads as an address ending
            // in .0, where no client is reachable.
            if !low && version >= 3 && id & 0xFF == 0 {
                low = true;
                id = id.swap_bytes();
            }
            let ip = match (low, version >= 3) {
                (true, _) => 0,
                (false, true) => id,
                (false, false) => ipv4::from_ed2k(id),
            };
            sources.push(Source {
                ip,
                low_id: if low { id } else { 0 },
                port,
                server_ip,
                server_port,
                user_hash,
                crypt_options,
                ipv6: None,
            });
        }
        Ok(Self { version, file, sources })
    }
}

/// OP_REQUESTSOURCES2: the version we take, no options, then the file.
pub fn request(file: &[u8; 16]) -> Packet {
    request_in_version(file, VERSION)
}

/// As [`request`], for answers of `version`: [`EXTENDED_VERSION`] asks for the extended form.
pub fn request_in_version(file: &[u8; 16], version: u8) -> Packet {
    let mut out = PacketWriter::new();
    out.u8(version).u16(0).hash16(file);
    Packet::written(protocol::EMULE, extended::REQUESTSOURCES2, out)
}

/// A request: the version the asker takes, and the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub version: u8,
    pub file: [u8; 16],
}

impl Request {
    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let version = input.u8()?;
        input.u16()?;
        Ok(Self { version, file: input.hash16()? })
    }
}

fn at_most(count: usize) -> Result<usize, EncodeError> {
    if count > MAX_SOURCES {
        return Err(EncodeError::new(format!("{count} sources exceed the {MAX_SOURCES} of an answer")));
    }
    Ok(count)
}

fn entry_size(version: u8) -> usize {
    match version {
        1 => 12,
        2 | 3 => 28,
        _ => 29,
    }
}

fn int(id: u8, value: u64) -> Tag {
    Tag::Int { name: TagName::id(id), value }
}

fn address(id: u8, ip: u32) -> Tag {
    int(id, ipv4::to_ed2k(ip).into())
}

fn hash(id: u8, value: [u8; 16]) -> Tag {
    Tag::Hash { name: TagName::id(id), value }
}

// A field of 32 or 16 bits keeps the low half of a wider tag.
fn low32(value: u64) -> u32 {
    u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX)
}

fn low16(value: u64) -> u16 {
    u16::try_from(value & u64::from(u16::MAX)).unwrap_or(u16::MAX)
}
