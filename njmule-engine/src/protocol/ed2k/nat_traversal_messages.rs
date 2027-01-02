// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Traversal of the routers of two firewalled clients, as newer clients do it. The requester asks the target's Kad
//! buddy for a rendezvous (a re-ask through the buddy whose file hash is zero, carrying OP_RENDEZVOUS); the buddy
//! passes it on over TCP with the requester's address as it sees it; both sides send hole punches to each other's
//! address, and a uTP or QUIC connection opens through the holes, inside frames of the reserved UDP protocol 0xB2 on
//! the client UDP port.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::protocol::io::{DecodeError, PacketReader, PacketWriter};
use crate::protocol::packet::opcodes::client_udp;
use crate::protocol::packet::{Packet, protocol};
use crate::util::ipv4;

// The frame types of protocol 0xB2.
pub const FRAME_UTP: u8 = 0x00;
pub const FRAME_QUIC: u8 = 0x01;
pub const FRAME_CAPS: u8 = 0x02;
pub const FRAME_CAPS_ACK: u8 = 0x03;
/// Failure frame (`<id 16><reason 1>`): stops a requester waiting instead of hitting the 45 s timeout.
pub const FRAME_FAILED: u8 = 0x04;
/// Peer handoff frame (`<ver 1><flags 1><client_id 4><hash 16><opts 1><tcp_port 2>[<ipv6 16>]`).
pub const FRAME_HANDOFF: u8 = 0x11;
pub const FRAME_KEY: u8 = 0xFF;

/// Failure frame reason: no shared NAT-T transport (neither QUIC nor IPv6).
pub const FAIL_NO_SHARED_TRANSPORT: u8 = 1;
/// Failure frame reason: temporarily refused due to rate limit or budget.
pub const FAIL_RATE_LIMITED: u8 = 2;
/// Failure frame reason: buddy serves no connected client with that buddy ID.
pub const FAIL_NO_SUCH_BUDDY: u8 = 3;

/// Handoff flag: a 16-byte global IPv6 address follows the TCP port.
pub const HANDOFF_FLAG_IPV6: u8 = 0x01;
/// Handoff flag: this is an answer (receiver must not reply again).
pub const HANDOFF_FLAG_ANSWER: u8 = 0x02;
/// Handoff flag: `connect_options` carries NAT-T transport bits (`0x40` = QUIC).
pub const HANDOFF_FLAG_CAPS: u8 = 0x04;

// TLV extension type in a Kad buddy rendezvous payload: requester's IPv6 UDP endpoint (`<ipv6 16><port u16 LE>`).
const TLV_IPV6_ENDPOINT: u8 = 0x01;
const TLV_IPV6_MIN_LEN: usize = 18;
const HANDOFF_VERSION: u8 = 1;

/// Connect options: the firewalled client takes a direct UDP callback on its Kad port.
pub const OPTION_DIRECT_CALLBACK: u8 = 0x08;
/// Connect options: the client reaches others through their routers over uTP.
pub const OPTION_UTP: u8 = 0x80;
/// Connect options: the client reaches others through their routers over QUIC.
pub const OPTION_QUIC: u8 = 0x40;
/// Connect options of a rendezvous request: the buddy may tell the requester the target's address.
pub const OPTION_HINT_WANTED: u8 = 0x20;

// The transport a rendezvous asks for.
pub const TRANSPORT_UTP: u8 = 1;
pub const TRANSPORT_QUIC: u8 = 2;

const CAPS_MAGIC: u32 = 0x4351_4145;
const CAPS_VERSION: u8 = 1;
const CAPS_LENGTH: usize = 54;
// An IPv6 address follows in a buddy's forward.
const IPV6_MARK: u32 = u32::MAX;
const HASH_LENGTH: usize = 16;
const ZERO_HASH: [u8; 16] = [0; 16];

/// The empty datagram that opens a hole in the sender's router towards the receiver.
pub fn hole_punch() -> Packet {
    Packet::empty(protocol::EMULE, client_udp::HOLEPUNCH)
}

/// A uTP packet in its frame.
pub fn utp_frame(utp: &[u8]) -> Packet {
    Packet::of(protocol::UDP_RESERVED_2, FRAME_UTP, utp)
}

/// A QUIC datagram in its frame.
pub fn quic_frame(quic: &[u8]) -> Packet {
    Packet::of(protocol::UDP_RESERVED_2, FRAME_QUIC, quic)
}

/// What each side of a QUIC connection writes first on its stream: "EAQN1", its user hash and the hash it expects the
/// other side to have (zero when unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuicProof {
    pub sender: [u8; 16],
    pub receiver: [u8; 16],
}

impl QuicProof {
    pub const LENGTH: usize = 37;
    const MAGIC: &[u8] = b"EAQN1";

    pub fn encode(&self) -> Vec<u8> {
        let mut out = PacketWriter::new();
        out.bytes(Self::MAGIC).hash16(&self.sender).hash16(&self.receiver);
        out.into_byte_array()
    }

    pub fn decode(proof: &[u8]) -> Result<Self, DecodeError> {
        let mut input = PacketReader::of(proof);
        if proof.len() != Self::LENGTH || input.bytes(Self::MAGIC.len())? != Self::MAGIC {
            return Err(DecodeError::new("not a QUIC proof"));
        }
        Ok(Self { sender: input.hash16()?, receiver: input.hash16()? })
    }
}

/// OP_RENDEZVOUS: who asks, its connect options, the file it wants (zero for none), and its public IPv4 address and
/// UDP port when it knows them (0 otherwise).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rendezvous {
    pub requester: [u8; 16],
    pub options: u8,
    pub file: [u8; 16],
    pub requester_ip: u32,
    pub requester_port: u16,
    pub transport: u8,
}

impl Rendezvous {
    /// The most bytes of a request through a buddy.
    pub const THROUGH_BUDDY_SIZE: u32 = 16 + 16 + 1 + 16 + 1 + 16 + 4 + 2 + 1;

    /// The request to the target's buddy `buddy_id`, as a re-ask through it with a zero file hash.
    pub fn encode_through_buddy(&self, buddy_id: &[u8; 16]) -> Packet {
        let mut out = PacketWriter::new();
        out.hash16(buddy_id)
            .hash16(&ZERO_HASH)
            .u8(client_udp::RENDEZVOUS)
            .hash16(&self.requester)
            .u8(self.options)
            .hash16(&self.file);
        if self.requester_ip != 0 && self.requester_port != 0 {
            out.u32(ipv4::to_ed2k(self.requester_ip)).u16(self.requester_port).u8(self.transport);
        }
        Packet::written(protocol::EMULE, client_udp::REASKCALLBACKUDP, out)
    }

    /// Reads the payload after OP_RENDEZVOUS; the fields after the options may be missing.
    pub fn decode(payload: &[u8]) -> Result<Self, DecodeError> {
        let mut input = PacketReader::of(payload);
        let requester = input.hash16()?;
        let options = input.u8()?;
        let file = if input.remaining() >= HASH_LENGTH { input.hash16()? } else { ZERO_HASH };
        let (requester_ip, requester_port) =
            if input.remaining() >= 6 { (ipv4::from_ed2k(input.u32()?), input.u16()?) } else { (0, 0) };
        let transport = if input.has_remaining() { input.u8()? } else { 0 };
        Ok(Self { requester, options, file, requester_ip, requester_port, transport })
    }
}

/// What a buddy passes on over TCP that is not a re-ask: the requester's address as the buddy saw it, and the packet
/// it carries, by its opcode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forward {
    pub requester: SocketAddr,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

impl Forward {
    /// Reads an OP_REASKCALLBACKTCP, `<IPv4 | 0xFFFFFFFF IPv6><port u16><zero hash><opcode><payload>`; none for a
    /// re-ask, whose file hash is not zero.
    pub fn decode(packet: &Packet) -> Result<Option<Self>, DecodeError> {
        let mut input = packet.reader();
        let first = input.u32()?;
        // An IPv4-mapped IPv6 address is the IPv4 address it maps.
        let address = if first == IPV6_MARK {
            IpAddr::V6(Ipv6Addr::from(input.hash16()?)).to_canonical()
        } else {
            IpAddr::V4(Ipv4Addr::from(ipv4::from_ed2k(first)))
        };
        let port = input.u16()?;
        if input.remaining() <= HASH_LENGTH || input.hash16()? != ZERO_HASH {
            return Ok(None);
        }
        let opcode = input.u8()?;
        Ok(Some(Self { requester: SocketAddr::new(address, port), opcode, payload: input.rest().to_vec() }))
    }
}

/// The capabilities a client tells another before choosing a transport, or its answer: its connect options, its user
/// hash, the hash it expects the receiver to have (zero when unknown) and the file between them (zero for none).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub answer: bool,
    pub options: u8,
    pub sender: [u8; 16],
    pub expected: [u8; 16],
    pub file: [u8; 16],
}

impl Caps {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u32(CAPS_MAGIC)
            .u8(CAPS_VERSION)
            .u8(self.options)
            .hash16(&self.sender)
            .hash16(&self.expected)
            .hash16(&self.file);
        Packet::written(protocol::UDP_RESERVED_2, if self.answer { FRAME_CAPS_ACK } else { FRAME_CAPS }, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        if input.remaining() < CAPS_LENGTH || input.u32()? != CAPS_MAGIC || input.u8()? != CAPS_VERSION {
            return Err(DecodeError::new("not a capability frame of version 1"));
        }
        let options = input.u8()?;
        Ok(Self {
            answer: packet.opcode() == FRAME_CAPS_ACK,
            options,
            sender: input.hash16()?,
            expected: input.hash16()?,
            file: input.hash16()?,
        })
    }
}

/// Protocol `0xB2` failure frame (`0x04`): `<id 16><reason 1>`. Trailing bytes are ignored; a zero `id` is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailureFrame {
    pub id: [u8; 16],
    pub reason: u8,
}

impl FailureFrame {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.hash16(&self.id).u8(self.reason);
        Packet::written(protocol::UDP_RESERVED_2, FRAME_FAILED, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        if packet.protocol() != protocol::UDP_RESERVED_2 || packet.opcode() != FRAME_FAILED {
            return Err(DecodeError::new("not a NAT-T failure frame"));
        }
        let mut input = packet.reader();
        let id = input.hash16()?;
        let reason = input.u8()?;
        if id == ZERO_HASH {
            return Err(DecodeError::new("NAT-T failure frame with zero id"));
        }
        Ok(Self { id, reason })
    }
}

/// Protocol `0xB2` handoff frame (`0x11`): exchanges client identity, connect options, TCP port and optional global IPv6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handoff {
    pub flags: u8,
    pub client_id: u32,
    pub user_hash: [u8; 16],
    pub connect_options: u8,
    pub tcp_port: u16,
    pub ipv6: Option<Ipv6Addr>,
}

impl Handoff {
    pub fn is_answer(&self) -> bool {
        self.flags & HANDOFF_FLAG_ANSWER != 0
    }

    pub fn has_caps(&self) -> bool {
        self.flags & HANDOFF_FLAG_CAPS != 0
    }

    pub fn supports_quic(&self) -> bool {
        self.has_caps() && self.connect_options & OPTION_QUIC != 0
    }

    pub fn encode(&self) -> Packet {
        let flags = if self.ipv6.is_some() { self.flags | HANDOFF_FLAG_IPV6 } else { self.flags & !HANDOFF_FLAG_IPV6 };
        let mut out = PacketWriter::new();
        out.u8(HANDOFF_VERSION)
            .u8(flags)
            .u32(self.client_id)
            .hash16(&self.user_hash)
            .u8(self.connect_options)
            .u16(self.tcp_port);
        if let Some(ip6) = self.ipv6 {
            out.hash16(&ip6.octets());
        }
        Packet::written(protocol::UDP_RESERVED_2, FRAME_HANDOFF, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        if packet.protocol() != protocol::UDP_RESERVED_2 || packet.opcode() != FRAME_HANDOFF {
            return Err(DecodeError::new("not a NAT-T handoff frame"));
        }
        let mut input = packet.reader();
        if input.u8()? != HANDOFF_VERSION {
            return Err(DecodeError::new("unsupported NAT-T handoff version"));
        }
        let flags = input.u8()?;
        let client_id = input.u32()?;
        let user_hash = input.hash16()?;
        let connect_options = input.u8()?;
        let tcp_port = input.u16()?;
        let ipv6 = if flags & HANDOFF_FLAG_IPV6 != 0 { Some(Ipv6Addr::from(input.hash16()?)) } else { None };
        Ok(Self { flags, client_id, user_hash, connect_options, tcp_port, ipv6 })
    }
}

/// Client UDP `NATT_ADDR_ECHO` (`0xC5 0xAB`): `<ip 4><port 2>` echoed back when a peer receives an undecodable datagram
/// during a punch window (split TCP/UDP NAT detection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddrEcho {
    /// Observed sender IPv4 (host order).
    pub ip: u32,
    pub port: u16,
}

impl AddrEcho {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u32(ipv4::to_ed2k(self.ip)).u16(self.port);
        Packet::written(protocol::EMULE, client_udp::NATT_ADDR_ECHO, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        if packet.protocol() != protocol::EMULE || packet.opcode() != client_udp::NATT_ADDR_ECHO {
            return Err(DecodeError::new("not a NAT-T address echo packet"));
        }
        let mut input = packet.reader();
        Ok(Self { ip: ipv4::from_ed2k(input.u32()?), port: input.u16()? })
    }
}

/// Encodes the optional TLV extension block appended after a buddy rendezvous tail (currently type `0x01` for an IPv6
/// UDP endpoint).
pub fn encode_rendezvous_ipv6_tlv(address: Ipv6Addr, udp_port: u16) -> Vec<u8> {
    let mut out = PacketWriter::new();
    out.u8(TLV_IPV6_ENDPOINT).u8(18).hash16(&address.octets()).u16(udp_port);
    out.into_byte_array()
}

/// Parses a trailing TLV extension block (`<type 1><len 1><value len>` repeated), returning the first valid global
/// IPv6 UDP endpoint (`0x01`) if present. A truncated element or lone trailing byte voids the whole block.
pub fn decode_rendezvous_ipv6_tlv(block: &[u8]) -> Option<(Ipv6Addr, u16)> {
    let mut input = PacketReader::of(block);
    let mut found = None;
    while input.has_remaining() {
        if input.remaining() < 2 {
            return None;
        }
        let kind = input.u8().ok()?;
        let len = usize::from(input.u8().ok()?);
        if input.remaining() < len {
            return None;
        }
        let value = input.bytes(len).ok()?;
        if kind == TLV_IPV6_ENDPOINT && found.is_none() && value.len() >= TLV_IPV6_MIN_LEN {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(value.get(..16)?);
            let port_bytes: [u8; 2] = value.get(16..18)?.try_into().ok()?;
            let port = u16::from_le_bytes(port_bytes);
            if port != 0
                && let Some(ip6) = crate::util::ipv6::public_of(&octets)
            {
                found = Some((ip6, port));
            }
        }
    }
    found
}
