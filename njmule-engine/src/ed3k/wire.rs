// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Normative `ed3k` wire version 1 Protobuf messages, varint frame codec, and bounded zstd compression
//! (`Protocol.md` §5.1–§5.6, `proto/ed3k.proto`).

use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};

use prost::Message;

/// Maximum uncompressed (and compressed) frame body length (`Protocol.md` §5.1, §5.2): 1 MiB.
pub const MAX_FRAME_BODY_LEN: usize = 1024 * 1024;

/// Core frame type numbers (`Protocol.md` §5.1).
pub mod frame_type {
    pub const HELLO: u64 = 1;
    pub const ERROR: u64 = 2;
    pub const KAD_REQUEST: u64 = 3;
    pub const KAD_ANSWER: u64 = 4;
    pub const FILE_REQUEST: u64 = 5;
    pub const FILE_STATUS: u64 = 6;
    pub const BLOCK_REQUEST: u64 = 7;
    pub const BLOCK: u64 = 8;
    pub const HASH_REQUEST: u64 = 9;
    pub const HASH_ANSWER: u64 = 10;
    pub const PUNCH: u64 = 11;
    pub const RELAY: u64 = 12;
    pub const REACH_TEST: u64 = 13;
    pub const BROWSE: u64 = 14;
    pub const BROWSE_ANSWER: u64 = 15;
    pub const CHAT: u64 = 16;
    pub const SLOT_OFFER: u64 = 17;
    pub const CHAT_ACK: u64 = 18;
    pub const BAD_BLOCK: u64 = 38;
}

/// Capability flags carried in `Hello.caps` (`Protocol.md` §2).
pub mod caps {
    pub const ROUTER: u64 = 1 << 0;
    pub const RELAY: u64 = 1 << 1;
    pub const INDEX: u64 = 1 << 2;
    pub const ED2K: u64 = 1 << 6;
}

/// Wire framing errors mapped to §4.1 `PROTOCOL` vs §5.6 `Error{MALFORMED}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameError {
    /// Header varint malformed or declared `len > 1 MiB` -> caller MUST close connection with `PROTOCOL`.
    Protocol(&'static str),
    /// Body truncated, invalid zstd stream, output > 1 MiB, or invalid protobuf -> `Error{MALFORMED}`.
    Malformed(&'static str),
    /// A zstd dictionary we do not hold -> `Error{UNSUPPORTED}`.
    Unsupported(&'static str),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Protocol(msg) | Self::Malformed(msg) | Self::Unsupported(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for FrameError {}

/// Decoded `ed3k` wire frame (`type`, whether wire body was compressed, and uncompressed protobuf bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub frame_type: u64,
    pub compressed: bool,
    pub body: Vec<u8>,
}

/// Encodes an uncompressed `ed3k` frame `<tag varint><len varint><body>`.
pub fn encode_frame(frame_type: u64, body: &[u8]) -> Result<Vec<u8>, FrameError> {
    if body.len() > MAX_FRAME_BODY_LEN {
        return Err(FrameError::Protocol("frame body exceeds 1 MiB limit"));
    }
    let tag = frame_type.checked_shl(1).ok_or(FrameError::Protocol("frame type overflow"))?;
    let mut out = Vec::with_capacity(10usize.saturating_add(body.len()));
    prost::encoding::encode_varint(tag, &mut out);
    prost::encoding::encode_varint(body.len() as u64, &mut out);
    out.extend_from_slice(body);
    Ok(out)
}

/// Encodes a protobuf message as a frame. Never compressed, which a sender may always choose (§5.3): the pure-Rust
/// zstd encoder writes frames with a magic number and a checksum, which the profile leaves out.
pub fn encode_message<M: Message>(frame_type: u64, msg: &M) -> Result<Vec<u8>, FrameError> {
    encode_frame(frame_type, &msg.encode_to_vec())
}

/// Decodes one frame from the start of `input`, returning it with the bytes it takes.
pub fn decode_frame(input: &[u8]) -> Result<(Frame, usize), FrameError> {
    let (tag, after_tag) = decode_varint_strict(input)?;
    let (length, after_header) = decode_varint_strict(after_tag)?;
    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length <= MAX_FRAME_BODY_LEN)
        .ok_or(FrameError::Protocol("frame length exceeds 1 MiB limit"))?;
    let body = after_header.get(..length).ok_or(FrameError::Malformed("truncated frame body"))?;
    let consumed = input.len().saturating_sub(after_header.len()).saturating_add(length);
    Ok((inflate_body(tag, body.to_vec())?, consumed))
}

/// The frame of `tag` whose body arrived as `body`, decompressed when its tag says so.
pub fn inflate_body(tag: u64, body: Vec<u8>) -> Result<Frame, FrameError> {
    let compressed = tag & 1 == 1;
    let body = if compressed { zstd_decompress_bounded(&body, MAX_FRAME_BODY_LEN)? } else { body };
    Ok(Frame { frame_type: tag >> 1, compressed, body })
}

fn decode_varint_strict(mut slice: &[u8]) -> Result<(u64, &[u8]), FrameError> {
    if slice.is_empty() {
        return Err(FrameError::Protocol("empty frame varint"));
    }
    let value = prost::encoding::decode_varint(&mut slice).map_err(|_| FrameError::Protocol("malformed varint"))?;
    Ok((value, slice))
}

/// Decompresses exactly one magicless zstd frame of the §5.3 profile, refusing an output above `max_bytes`, a window
/// above 1 MiB, a dictionary, and a content size or checksum that does not match.
pub fn zstd_decompress_bounded(input: &[u8], max_bytes: usize) -> Result<Vec<u8>, FrameError> {
    const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
    const MAX_WINDOW: u64 = 1024 * 1024;
    const RESERVED: u8 = 0x08;
    const TELLS_SIZE: u8 = 0xE0;
    let &descriptor = input.first().ok_or(FrameError::Malformed("empty zstd frame"))?;
    if descriptor & RESERVED != 0 {
        return Err(FrameError::Malformed("not a magicless zstd frame"));
    }
    // The decoder wants the magic number, and no dictionary ID, which may be there as 0.
    let (header, rest) = without_dictionary(input, descriptor)?;
    let start = [MAGIC.as_slice(), &header].concat();
    let source = start.as_slice().chain(rest);
    let mut decoder = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(source, MAX_WINDOW)
        .map_err(|_| FrameError::Malformed("bad zstd header"))?;
    let told = decoder.decoder.content_size();
    if descriptor & TELLS_SIZE != 0 && told > max_bytes as u64 {
        return Err(FrameError::Malformed("zstd content size exceeds the limit"));
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = decoder.read(&mut chunk).map_err(|_| FrameError::Malformed("zstd decode error"))?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read) > max_bytes {
            return Err(FrameError::Malformed("zstd output exceeds the limit"));
        }
        out.extend_from_slice(chunk.get(..read).unwrap_or_default());
    }
    let (source, state) = decoder.into_parts();
    if !state.is_finished() || !source.into_inner().1.is_empty() {
        return Err(FrameError::Malformed("not exactly one zstd frame"));
    }
    if descriptor & TELLS_SIZE != 0 && told != out.len() as u64 {
        return Err(FrameError::Malformed("wrong zstd content size"));
    }
    if state.get_checksum_from_data().is_some_and(|sum| state.get_calculated_checksum() != Some(sum)) {
        return Err(FrameError::Malformed("wrong zstd checksum"));
    }
    Ok(out)
}

// The header of a magicless frame up to its dictionary ID, which must be 0, and what follows.
fn without_dictionary(input: &[u8], descriptor: u8) -> Result<(Vec<u8>, &[u8]), FrameError> {
    const SINGLE_SEGMENT: u8 = 0x20;
    const DICTIONARY: u8 = 0x03;
    let fixed = if descriptor & SINGLE_SEGMENT == 0 { 2 } else { 1 };
    let length = match descriptor & DICTIONARY {
        3 => 4,
        length => usize::from(length),
    };
    let short = FrameError::Malformed("bad zstd header");
    let (header, rest) = input.split_at_checked(fixed).ok_or(short.clone())?;
    let (id, rest) = rest.split_at_checked(length).ok_or(short)?;
    if id.iter().any(|byte| *byte != 0) {
        return Err(FrameError::Unsupported("zstd dictionaries are not held"));
    }
    let mut header = header.to_vec();
    if let Some(first) = header.first_mut() {
        *first = descriptor & !DICTIONARY;
    }
    Ok((header, rest))
}

/// Encodes a [`SocketAddr`] into the §5.4 compact endpoint representation: 6 bytes (IPv4) or 18 bytes (IPv6),
/// big-endian port.
pub fn encode_endpoint(addr: SocketAddr) -> Vec<u8> {
    match addr {
        SocketAddr::V4(v4) => {
            let mut out = Vec::with_capacity(6);
            out.extend_from_slice(&v4.ip().octets());
            out.extend_from_slice(&v4.port().to_be_bytes());
            out
        }
        SocketAddr::V6(v6) => {
            let mut out = Vec::with_capacity(18);
            out.extend_from_slice(&v6.ip().octets());
            out.extend_from_slice(&v6.port().to_be_bytes());
            out
        }
    }
}

/// Decodes a §5.4 compact endpoint (6 bytes = IPv4, 18 bytes = IPv6).
pub fn decode_endpoint(bytes: &[u8]) -> Option<SocketAddr> {
    match bytes.len() {
        6 => {
            let ip: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
            let port_bytes: [u8; 2] = bytes.get(4..6)?.try_into().ok()?;
            Some(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::from(ip), u16::from_be_bytes(port_bytes))))
        }
        18 => {
            let ip: [u8; 16] = bytes.get(..16)?.try_into().ok()?;
            let port_bytes: [u8; 2] = bytes.get(16..18)?.try_into().ok()?;
            Some(SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::from(ip), u16::from_be_bytes(port_bytes), 0, 0)))
        }
        _ => None,
    }
}

/// Encodes a compact node (`node_id(16) || endpoint`, 22 B IPv4 or 34 B IPv6).
pub fn encode_compact_node(node_id: &[u8; 16], addr: SocketAddr) -> Vec<u8> {
    let ep = encode_endpoint(addr);
    let mut out = Vec::with_capacity(16usize.saturating_add(ep.len()));
    out.extend_from_slice(node_id);
    out.extend_from_slice(&ep);
    out
}

/// Decodes a packed list of compact IPv4 (22 B) or IPv6 (34 B) nodes.
pub fn decode_compact_nodes(bytes: &[u8], ipv6: bool) -> Result<Vec<([u8; 16], SocketAddr)>, io::Error> {
    let stride = if ipv6 { 34 } else { 22 };
    if bytes.len().checked_rem(stride) != Some(0) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "compact node list length not aligned"));
    }
    let mut out = Vec::with_capacity(bytes.len().checked_div(stride).unwrap_or(0));
    for chunk in bytes.chunks_exact(stride) {
        let id: [u8; 16] = chunk
            .get(..16)
            .and_then(|s| s.try_into().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short node id"))?;
        let ep = chunk
            .get(16..)
            .and_then(decode_endpoint)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad compact endpoint"))?;
        let family_ok = match ep.ip() {
            IpAddr::V4(_) => !ipv6,
            IpAddr::V6(_) => ipv6,
        };
        if !family_ok {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "compact node family mismatch"));
        }
        out.push((id, ep));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Protobuf message definitions matching `proto/ed3k.proto` field numbers
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct Peer {
    #[prost(bytes = "vec", tag = "1")]
    pub id: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub ep4: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub ep6: Vec<u8>,
    #[prost(bytes = "vec", tag = "4")]
    pub relays4: Vec<u8>,
    #[prost(bytes = "vec", tag = "5")]
    pub relays6: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct FileInfo {
    #[prost(bytes = "vec", tag = "1")]
    pub root: Vec<u8>,
    #[prost(uint64, tag = "2")]
    pub size: u64,
    #[prost(string, tag = "3")]
    pub name: String,
    #[prost(bytes = "vec", tag = "4")]
    pub ed2k: Vec<u8>,
    #[prost(uint32, tag = "5")]
    pub sources: u32,
    #[prost(uint32, tag = "6")]
    pub duration: u32,
    #[prost(uint32, tag = "7")]
    pub bitrate: u32,
    #[prost(uint32, tag = "8")]
    pub set_files: u32,
    #[prost(uint64, tag = "9")]
    pub set_size: u64,
    #[prost(uint32, tag = "10")]
    pub partial: u32,
    #[prost(string, tag = "11")]
    pub artist: String,
    #[prost(string, tag = "12")]
    pub album: String,
    #[prost(string, tag = "13")]
    pub title: String,
    #[prost(string, tag = "14")]
    pub codec: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Hello {
    #[prost(uint64, tag = "1")]
    pub caps: u64,
    #[prost(string, tag = "2")]
    pub agent: String,
    #[prost(bytes = "vec", tag = "3")]
    pub observed: Vec<u8>,
    #[prost(bytes = "vec", tag = "4")]
    pub ep4: Vec<u8>,
    #[prost(bytes = "vec", tag = "5")]
    pub ep6: Vec<u8>,
    #[prost(uint32, tag = "6")]
    pub nat: u32,
    #[prost(string, tag = "7")]
    pub nick: String,
    #[prost(bytes = "vec", tag = "9")]
    pub puzzle: Vec<u8>,
    #[prost(uint32, tag = "10")]
    pub dict: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, prost::Enumeration)]
#[repr(i32)]
pub enum ErrorCode {
    Unknown = 0,
    Unsupported = 1,
    Malformed = 2,
    NotFound = 3,
    Busy = 4,
    Denied = 5,
}

#[derive(Clone, PartialEq, Message)]
pub struct Error {
    #[prost(enumeration = "ErrorCode", tag = "1")]
    pub code: i32,
    #[prost(uint32, tag = "2")]
    pub retry_after: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct ReachTest {
    #[prost(bytes = "vec", tag = "1")]
    pub target_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub target_ep: Vec<u8>,
    #[prost(fixed64, tag = "3")]
    pub nonce: u64,
    #[prost(bool, tag = "4")]
    pub ok: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct Relay {
    #[prost(bool, tag = "1")]
    pub reserve: bool,
    #[prost(uint32, tag = "2")]
    pub ttl: u32,
    #[prost(bool, tag = "3")]
    pub hop: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct Punch {
    #[prost(bytes = "vec", tag = "1")]
    pub peer_id: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub ep4: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub ep6: Vec<u8>,
    #[prost(uint32, tag = "4")]
    pub nat: u32,
    #[prost(fixed64, tag = "5")]
    pub nonce: u64,
    #[prost(uint32, tag = "6")]
    pub seen: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, prost::Enumeration)]
#[repr(i32)]
pub enum KadKind {
    None = 0,
    Source = 1,
    Keyword = 2,
    Note = 3,
    Head = 4,
    Member = 5,
    Live = 6,
    Sub = 7,
    Hidden = 8,
    Part = 9,
    Friend = 10,
    Anon = 11,
    Gate = 12,
    Alias = 13,
    Name = 14,
    Claim = 15,
    Mail = 16,
    Proxy = 17,
    Svc = 18,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, prost::Enumeration)]
#[repr(i32)]
pub enum StoreResult {
    Stored = 0,
    Full = 1,
    Busy = 2,
    Rejected = 3,
    Far = 4,
    Older = 5,
    Declined = 6,
}

#[derive(Clone, PartialEq, Message)]
pub struct Query {
    #[prost(string, repeated, tag = "1")]
    pub all: Vec<String>,
    #[prost(string, repeated, tag = "2")]
    pub none: Vec<String>,
    #[prost(uint64, tag = "3")]
    pub min_size: u64,
    #[prost(uint64, tag = "4")]
    pub max_size: u64,
    #[prost(uint32, tag = "5")]
    pub min_sources: u32,
    #[prost(string, tag = "6")]
    pub ext: String,
    #[prost(uint32, tag = "7")]
    pub offset: u32,
    #[prost(string, repeated, tag = "8")]
    pub exts: Vec<String>,
    #[prost(uint32, tag = "9")]
    pub min_duration: u32,
    #[prost(uint32, tag = "10")]
    pub min_bitrate: u32,
    #[prost(string, tag = "11")]
    pub codec: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Note {
    #[prost(uint32, tag = "1")]
    pub rating: u32,
    #[prost(string, tag = "2")]
    pub text: String,
    #[prost(string, tag = "3")]
    pub nick: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct Signature {
    #[prost(uint32, tag = "1")]
    pub alg: u32,
    #[prost(bytes = "vec", tag = "2")]
    pub sig: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Signed {
    #[prost(bytes = "vec", tag = "1")]
    pub body: Vec<u8>,
    #[prost(uint32, tag = "2")]
    pub key: u32,
    #[prost(message, repeated, tag = "3")]
    pub sigs: Vec<Signature>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Record {
    #[prost(uint64, tag = "1")]
    pub expires: u64,
    #[prost(message, optional, tag = "2")]
    pub file: Option<FileInfo>,
    #[prost(message, optional, tag = "3")]
    pub note: Option<Note>,
    #[prost(message, optional, tag = "11")]
    pub alias: Option<Alias>,
}

/// Another name of a file (`extensions/alias.md` §1).
#[derive(Clone, PartialEq, Message)]
pub struct Alias {
    #[prost(string, tag = "1")]
    pub scheme: String,
    #[prost(bytes = "vec", tag = "2")]
    pub id: Vec<u8>,
    #[prost(uint32, tag = "3")]
    pub rel: u32,
    #[prost(bytes = "vec", tag = "4")]
    pub root: Vec<u8>,
    #[prost(uint64, tag = "5")]
    pub size: u64,
    #[prost(string, tag = "6")]
    pub name: String,
    #[prost(uint32, tag = "7")]
    pub set_files: u32,
    #[prost(uint64, tag = "8")]
    pub set_size: u64,
    #[prost(string, tag = "9")]
    pub entry: String,
    #[prost(string, tag = "10")]
    pub password: String,
}

/// A signed list of nodes (`extensions/bootstrap.md` §2).
#[derive(Clone, PartialEq, Message)]
pub struct NodeFile {
    #[prost(bytes = "vec", tag = "1")]
    pub body: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub key: Vec<u8>,
    #[prost(message, repeated, tag = "3")]
    pub sigs: Vec<Signature>,
}

#[derive(Clone, PartialEq, Message)]
pub struct NodeList {
    #[prost(uint64, tag = "1")]
    pub created: u64,
    #[prost(bytes = "vec", tag = "2")]
    pub nodes4: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub nodes6: Vec<u8>,
    #[prost(string, tag = "4")]
    pub comment: String,
    #[prost(bytes = "vec", tag = "5")]
    pub net_tag: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct Store {
    #[prost(message, optional, tag = "1")]
    pub source: Option<Peer>,
    #[prost(message, repeated, tag = "2")]
    pub files: Vec<Signed>,
    #[prost(message, optional, tag = "3")]
    pub note: Option<Signed>,
    #[prost(bytes = "vec", tag = "6")]
    pub signer: Vec<u8>,
    #[prost(bytes = "vec", tag = "8")]
    pub also: Vec<u8>,
    #[prost(message, repeated, tag = "11")]
    pub aliases: Vec<Signed>,
    #[prost(string, repeated, tag = "14")]
    pub file_names: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct KadRequest {
    #[prost(bytes = "vec", tag = "1")]
    pub target: Vec<u8>,
    #[prost(uint32, tag = "2")]
    pub want: u32,
    #[prost(enumeration = "KadKind", tag = "3")]
    pub kind: i32,
    #[prost(message, optional, tag = "4")]
    pub search: Option<Query>,
    #[prost(message, optional, tag = "5")]
    pub store: Option<Store>,
    #[prost(uint32, tag = "6")]
    pub level: u32,
    #[prost(bool, tag = "7")]
    pub hops: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct KadAnswer {
    #[prost(bytes = "vec", tag = "1")]
    pub nodes4: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub nodes6: Vec<u8>,
    #[prost(bool, tag = "3")]
    pub responsible: bool,
    #[prost(uint32, tag = "4")]
    pub load: u32,
    #[prost(message, repeated, tag = "5")]
    pub sources: Vec<Peer>,
    #[prost(message, repeated, tag = "6")]
    pub files: Vec<Signed>,
    #[prost(message, repeated, tag = "7")]
    pub notes: Vec<Signed>,
    #[prost(bool, tag = "8")]
    pub more: bool,
    #[prost(bytes = "vec", repeated, tag = "9")]
    pub keys: Vec<Vec<u8>>,
    #[prost(enumeration = "StoreResult", repeated, tag = "10")]
    pub results: Vec<i32>,
    #[prost(bool, tag = "11")]
    pub spill: bool,
    #[prost(uint32, repeated, tag = "12")]
    pub sites: Vec<u32>,
    #[prost(message, repeated, tag = "18")]
    pub aliases: Vec<Signed>,
    #[prost(string, repeated, tag = "23")]
    pub file_names: Vec<String>,
}

#[derive(Clone, PartialEq, Message)]
pub struct FileRequest {
    #[prost(bytes = "vec", tag = "1")]
    pub root: Vec<u8>,
    #[prost(bytes = "vec", optional, tag = "2")]
    pub have: Option<Vec<u8>>,
    #[prost(uint32, tag = "3")]
    pub want_sources: u32,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub relays4: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "5")]
    pub relays6: Option<Vec<u8>>,
    #[prost(bool, tag = "6")]
    pub brief: bool,
    #[prost(bool, tag = "12")]
    pub done: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct FileStatus {
    #[prost(uint64, tag = "1")]
    pub size: u64,
    #[prost(string, tag = "2")]
    pub name: String,
    #[prost(bytes = "vec", tag = "3")]
    pub ed2k: Vec<u8>,
    #[prost(bytes = "vec", optional, tag = "4")]
    pub have: Option<Vec<u8>>,
    #[prost(uint32, optional, tag = "5")]
    pub rank: Option<u32>,
    #[prost(message, repeated, tag = "6")]
    pub sources: Vec<Peer>,
    #[prost(message, optional, tag = "7")]
    pub note: Option<Note>,
    #[prost(uint32, optional, tag = "8")]
    pub recheck: Option<u32>,
    #[prost(bool, tag = "13")]
    pub ping: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct SlotOffer {
    #[prost(bytes = "vec", tag = "1")]
    pub root: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BlockRequest {
    #[prost(uint64, repeated, tag = "1")]
    pub offset: Vec<u64>,
    #[prost(uint32, repeated, tag = "2")]
    pub length: Vec<u32>,
    #[prost(bool, tag = "3")]
    pub raw: bool,
}

#[derive(Clone, PartialEq, Message)]
pub struct Block {
    #[prost(uint64, tag = "1")]
    pub offset: u64,
    #[prost(uint32, tag = "2")]
    pub size: u32,
    #[prost(uint32, tag = "3")]
    pub plain: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct HashRequest {
    #[prost(uint64, tag = "1")]
    pub first: u64,
    #[prost(uint32, tag = "2")]
    pub count: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct HashAnswer {
    #[prost(bytes = "vec", tag = "1")]
    pub cvs: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub proof: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
pub struct BadBlock {
    #[prost(uint64, tag = "1")]
    pub offset: u64,
}
