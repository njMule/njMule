// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Wire codecs for server-assisted NAT traversal protocols and TCP buddy claiming:
//! - Same-server LowID hole punching (`0x60`, `0x61`, `0x62`) and authenticated UDP keepalives (`0x9F`, plain,
//!   token-based, or HMAC-SHA256 proof with a monotonic counter).
//! - Classic UDP/TCP NAT callbacks (`0xA6`, `0xA7`, `0x37`), including foreign-server callbacks (`our_id == 0`).
//! - `PR_NAT` (`0xF1`) big-endian UDP rendezvous framing (`REGISTER`, `KEEPALIVE`, `PING`, `SYNC`, `SYNC_EX`,
//!   `SYNC_IPV6`, `SYNC2`, `FAILED`) and TCP wake-up (`0x46`).
//! - Over-TCP Kad buddy claim (`OP_BUDDYCLAIM`, `0xBD`).

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

use pbkdf2::hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::protocol::ed2k::file_entry;
use crate::protocol::io::{DecodeError, PacketReader, PacketWriter};
use crate::protocol::packet::opcodes::{extended, nat, server, server_udp};
use crate::protocol::packet::{Packet, protocol};
use crate::protocol::tag::tag_codec::read_ed2k_list;
use crate::protocol::tag::{server_tag, tags};
use crate::util::ipv4;

type HmacSha256 = Hmac<Sha256>;

const HASH_LEN: usize = 16;
const MAC_PREFIX_LEN: usize = 16;
const NAT_CALLBACK_FLAG_HASH: u8 = 0x80;

/// Role assigned by the server in `LOWID_HOLEPUNCH_INFO` (`0x61`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolePunchRole {
    /// Initiator (requester) side.
    Initiator,
    /// Responder (target) side.
    Responder,
}

impl HolePunchRole {
    const fn to_wire(self) -> u8 {
        match self {
            Self::Initiator => 0,
            Self::Responder => 1,
        }
    }

    fn from_wire(byte: u8) -> Result<Self, DecodeError> {
        match byte {
            0 => Ok(Self::Initiator),
            1 => Ok(Self::Responder),
            other => Err(DecodeError::new(format!("unknown hole-punch role {other}"))),
        }
    }
}

/// TCP `LOWID_HOLEPUNCH_REQUEST` (`0x60`): `<target_id u32><udp_port u16>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolePunchRequest {
    pub target_id: u32,
    pub udp_port: u16,
}

impl HolePunchRequest {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u32(self.target_id).u16(self.udp_port);
        Packet::written(protocol::EDONKEY, server::LOWID_HOLEPUNCH_REQUEST, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        Ok(Self { target_id: input.u32()?, udp_port: input.u16()? })
    }
}

/// TCP `LOWID_HOLEPUNCH_INFO` (`0x61`):
/// `<ip 4><tcp 2><udp 2><hash 16><role 1>[<peer_id 4>][<peer_crypt 1>][<own_ip 4><own_udp_port 2>]`
/// (25, 29, 30, or 36 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolePunchInfo {
    /// Observed peer IPv4 address (host order).
    pub peer_ip: u32,
    pub peer_tcp_port: u16,
    pub peer_udp_port: u16,
    pub peer_hash: [u8; 16],
    pub role: HolePunchRole,
    pub peer_id: Option<u32>,
    pub peer_crypt: Option<u8>,
    /// Our own observed UDP endpoint from the server's view (split TCP/UDP NAT detection), host-order IPv4 + port.
    pub own_endpoint: Option<(u32, u16)>,
}

impl HolePunchInfo {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u32(ipv4::to_ed2k(self.peer_ip))
            .u16(self.peer_tcp_port)
            .u16(self.peer_udp_port)
            .hash16(&self.peer_hash)
            .u8(self.role.to_wire());
        if let Some(peer_id) = self.peer_id {
            out.u32(peer_id);
            if let Some(crypt) = self.peer_crypt {
                out.u8(crypt);
                if let Some((own_ip, own_port)) = self.own_endpoint {
                    out.u32(ipv4::to_ed2k(own_ip)).u16(own_port);
                }
            }
        }
        Packet::written(protocol::EDONKEY, server::LOWID_HOLEPUNCH_INFO, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let peer_ip = ipv4::from_ed2k(input.u32()?);
        let peer_tcp_port = input.u16()?;
        let peer_udp_port = input.u16()?;
        let peer_hash = input.hash16()?;
        let role = HolePunchRole::from_wire(input.u8()?)?;
        let peer_id = if input.remaining() >= 4 { Some(input.u32()?) } else { None };
        let peer_crypt = if peer_id.is_some() && input.remaining() >= 1 { Some(input.u8()?) } else { None };
        let own_endpoint = if peer_crypt.is_some() && input.remaining() >= 6 {
            Some((ipv4::from_ed2k(input.u32()?), input.u16()?))
        } else {
            None
        };
        Ok(Self { peer_ip, peer_tcp_port, peer_udp_port, peer_hash, role, peer_id, peer_crypt, own_endpoint })
    }
}

/// TCP `LOWID_HOLEPUNCH_FAIL` (`0x62`): `<target_id u32><reason u8>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HolePunchFail {
    pub target_id: u32,
    pub reason: u8,
}

impl HolePunchFail {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u32(self.target_id).u8(self.reason);
        Packet::written(protocol::EDONKEY, server::LOWID_HOLEPUNCH_FAIL, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        Ok(Self { target_id: input.u32()?, reason: input.u8()? })
    }
}

/// UDP `SERVER_NATT_KEEPALIVE` (`0x9F`) authentication mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerNattKeepAlive {
    /// `<user_hash 16>` (16 bytes).
    Plain([u8; 16]),
    /// `<user_hash 16><token 16>` (32 bytes, when `ST_NATT_TOKEN` was issued without proof).
    Token { user_hash: [u8; 16], token: [u8; 16] },
    /// `<user_hash 16><counter u32 LE><hmac_sha256_prefix 16>` (36 bytes, when `ST_NATT_PROOF == 1`).
    Proof { user_hash: [u8; 16], counter: u32, mac: [u8; 16] },
}

impl ServerNattKeepAlive {
    /// Builds a proof-authenticated keepalive using HMAC-SHA256(key = `token`, msg = `user_hash || counter_le`)[..16].
    pub fn proof(user_hash: [u8; 16], token: &[u8; 16], counter: u32) -> Self {
        let mac = compute_natt_proof(&user_hash, token, counter);
        Self::Proof { user_hash, counter, mac }
    }

    /// Verifies the proof MAC against `token` when this keepalive is [`Self::Proof`].
    pub fn verify_proof(&self, token: &[u8; 16]) -> bool {
        match self {
            Self::Proof { user_hash, counter, mac } => {
                let expected = compute_natt_proof(user_hash, token, *counter);
                bool::from(mac.ct_eq(&expected))
            }
            Self::Plain(_) | Self::Token { .. } => false,
        }
    }

    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        match self {
            Self::Plain(user_hash) => {
                out.hash16(user_hash);
            }
            Self::Token { user_hash, token } => {
                out.hash16(user_hash).hash16(token);
            }
            Self::Proof { user_hash, counter, mac } => {
                out.hash16(user_hash).u32(*counter).hash16(mac);
            }
        }
        Packet::written(protocol::EDONKEY, server_udp::SERVER_NATT_KEEPALIVE, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let user_hash = input.hash16()?;
        match input.remaining() {
            0 => Ok(Self::Plain(user_hash)),
            HASH_LEN => Ok(Self::Token { user_hash, token: input.hash16()? }),
            20 => Ok(Self::Proof { user_hash, counter: input.u32()?, mac: input.hash16()? }),
            other => Err(DecodeError::new(format!("unexpected SERVER_NATT_KEEPALIVE tail of {other} bytes"))),
        }
    }
}

/// Computes the 16-byte truncated HMAC-SHA256 proof for `SERVER_NATT_KEEPALIVE`.
pub fn compute_natt_proof(user_hash: &[u8; 16], token: &[u8; 16], counter: u32) -> [u8; 16] {
    let mut truncated = [0u8; MAC_PREFIX_LEN];
    if let Ok(mut mac) = HmacSha256::new_from_slice(token) {
        mac.update(user_hash);
        mac.update(&counter.to_le_bytes());
        let full = mac.finalize().into_bytes();
        if let Some(prefix) = full.get(..MAC_PREFIX_LEN) {
            truncated.copy_from_slice(prefix);
        }
    }
    truncated
}

/// UDP `NAT_CALLBACKREQUEST` (`0xA6`): same-server callback or foreign-server callback (`our_id == 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatCallbackRequest {
    /// Same-server Lugdunum callback: `<target_id 4><our_id 4>`.
    SameServer { target_id: u32, our_id: u32 },
    /// Foreign-server callback (`0x100000`): `<target_id 4><0u32><crypt 1><our_hash 16>`.
    Foreign { target_id: u32, crypt_options: u8, our_hash: [u8; 16] },
}

impl NatCallbackRequest {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        match self {
            Self::SameServer { target_id, our_id } => {
                out.u32(*target_id).u32(*our_id);
            }
            Self::Foreign { target_id, crypt_options, our_hash } => {
                out.u32(*target_id).u32(0).u8(*crypt_options).hash16(our_hash);
            }
        }
        Packet::written(protocol::EDONKEY, server_udp::NAT_CALLBACKREQUEST, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let target_id = input.u32()?;
        let our_id = input.u32()?;
        if our_id == 0 && input.remaining() > HASH_LEN {
            let crypt_options = input.u8()?;
            let our_hash = input.hash16()?;
            Ok(Self::Foreign { target_id, crypt_options, our_hash })
        } else if our_id != 0 {
            Ok(Self::SameServer { target_id, our_id })
        } else {
            Err(DecodeError::new("foreign NAT callback request missing crypt and hash"))
        }
    }
}

/// `NAT_CALLBACKREQUESTED` over TCP (`0x37`) or UDP (`0xA7`):
/// `<ip 4><udp_port 2><requester_id 4><flags 1>[<hash 16>]` (`hash` present when `flags & 0x80 != 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NatCallbackRequested {
    /// Peer IPv4 address (host order).
    pub ip: u32,
    pub udp_port: u16,
    /// Requester LowID, or `0` for a foreign-server wake-up notice.
    pub requester_id: u32,
    pub flags: u8,
    pub user_hash: Option<[u8; 16]>,
}

impl NatCallbackRequested {
    pub fn is_foreign_wake(&self) -> bool {
        self.requester_id == 0
    }

    pub fn encode_tcp(&self) -> Packet {
        self.encode_with_opcode(server::NAT_CALLBACKREQUESTED)
    }

    pub fn encode_udp(&self) -> Packet {
        self.encode_with_opcode(server_udp::NAT_CALLBACKREQUESTED_UDP)
    }

    fn encode_with_opcode(&self, opcode: u8) -> Packet {
        let flags = if self.user_hash.is_some() {
            self.flags | NAT_CALLBACK_FLAG_HASH
        } else {
            self.flags & !NAT_CALLBACK_FLAG_HASH
        };
        let mut out = PacketWriter::new();
        out.u32(ipv4::to_ed2k(self.ip)).u16(self.udp_port).u32(self.requester_id).u8(flags);
        if let Some(hash) = &self.user_hash {
            out.hash16(hash);
        }
        Packet::written(protocol::EDONKEY, opcode, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let ip = ipv4::from_ed2k(input.u32()?);
        let udp_port = input.u16()?;
        let requester_id = input.u32()?;
        let flags = input.u8()?;
        let user_hash = if flags & NAT_CALLBACK_FLAG_HASH != 0 { Some(input.hash16()?) } else { None };
        Ok(Self { ip, udp_port, requester_id, flags, user_hash })
    }
}

/// TCP `NAT_WAKE` (`0x46`): `<families u8>` (bit 0 = IPv4, bit 1 = IPv6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NatWake {
    pub families: u8,
}

impl NatWake {
    pub const FAMILY_IPV4: u8 = 0x01;
    pub const FAMILY_IPV6: u8 = 0x02;

    pub fn wants_ipv4(self) -> bool {
        self.families & Self::FAMILY_IPV4 != 0
    }

    pub fn wants_ipv6(self) -> bool {
        self.families & Self::FAMILY_IPV6 != 0
    }

    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        out.u8(self.families);
        Packet::written(protocol::EDONKEY, server::NAT_WAKE, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        Ok(Self { families: input.u8()? })
    }
}

/// `PR_NAT` (`0xF1`) UDP rendezvous messages with wire framing `<0xF1><size u32 LE = payload+1><opcode u8><payload>`
/// and big-endian port/IP endpoint encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrNatMessage {
    /// Client registration: `REGISTER (0xE4) <user_hash 16>`.
    Register([u8; 16]),
    /// Server IPv4 registration acknowledgement: `REGISTER (0xE4) <port BE 2><ip4 4>`.
    RegisterAckV4(SocketAddrV4),
    /// Server IPv6 registration acknowledgement: `REGISTER_ACK_V6 (0xEC) <port BE 2><ip6 16>`.
    RegisterAckV6(SocketAddrV6),
    /// Empty keepalive (`0xE6`).
    KeepAlive,
    /// Empty ping (`0xE8`).
    Ping,
    /// Legacy IPv4 sync (`0xE1`): `<ip4 4><port BE 2><conn_ack 4>[<peer_hash 16>]`.
    Sync { ip: Ipv4Addr, udp_port: u16, conn_ack: u32, peer_hash: Option<[u8; 16]> },
    /// Extended IPv4 sync (`0xE7`): `<ip4 4><port BE 2><conn_ack 4><peer_hash 16>`.
    SyncEx { ip: Ipv4Addr, udp_port: u16, conn_ack: u32, peer_hash: [u8; 16] },
    /// IPv6 sync (`0xED`): `<ip6 16><port BE 2><conn_ack 4><peer_hash 16>`.
    SyncIpv6 { ip: Ipv6Addr, udp_port: u16, conn_ack: u32, peer_hash: [u8; 16] },
    /// Client rendezvous request (`0xE9`): `<our_hash 16><conn_ack 4><peer_hash 16>`.
    Sync2 { our_hash: [u8; 16], conn_ack: u32, peer_hash: [u8; 16] },
    /// Server failure notice (`0xE5`): `<reason 1><peer_hash 16>`.
    Failed { reason: u8, peer_hash: [u8; 16] },
}

impl PrNatMessage {
    /// Encodes this message into a framed `PR_NAT` datagram `<0xF1><size u32 LE><opcode u8><payload>`.
    pub fn encode_datagram(&self) -> Vec<u8> {
        let packet = self.to_packet();
        let size = u32::try_from(packet.payload().len().saturating_add(1)).unwrap_or(u32::MAX);
        let mut out = PacketWriter::new();
        out.u8(protocol::NAT).u32(size).u8(packet.opcode()).bytes(packet.payload());
        out.into_byte_array()
    }

    /// Converts this message into an internal [`Packet`] with protocol [`protocol::NAT`].
    pub fn to_packet(&self) -> Packet {
        let mut out = PacketWriter::new();
        let opcode = match self {
            Self::Register(hash) => {
                out.hash16(hash);
                nat::REGISTER
            }
            Self::RegisterAckV4(addr) => {
                out.bytes(&addr.port().to_be_bytes()).bytes(&addr.ip().octets());
                nat::REGISTER
            }
            Self::RegisterAckV6(addr) => {
                out.bytes(&addr.port().to_be_bytes()).bytes(&addr.ip().octets());
                nat::REGISTER_ACK_V6
            }
            Self::KeepAlive => nat::KEEPALIVE,
            Self::Ping => nat::PING,
            Self::Sync { ip, udp_port, conn_ack, peer_hash } => {
                out.bytes(&ip.octets()).bytes(&udp_port.to_be_bytes()).u32(*conn_ack);
                if let Some(hash) = peer_hash {
                    out.hash16(hash);
                }
                nat::SYNC
            }
            Self::SyncEx { ip, udp_port, conn_ack, peer_hash } => {
                out.bytes(&ip.octets()).bytes(&udp_port.to_be_bytes()).u32(*conn_ack).hash16(peer_hash);
                nat::SYNC_EX
            }
            Self::SyncIpv6 { ip, udp_port, conn_ack, peer_hash } => {
                out.bytes(&ip.octets()).bytes(&udp_port.to_be_bytes()).u32(*conn_ack).hash16(peer_hash);
                nat::SYNC_IPV6
            }
            Self::Sync2 { our_hash, conn_ack, peer_hash } => {
                out.hash16(our_hash).u32(*conn_ack).hash16(peer_hash);
                nat::SYNC2
            }
            Self::Failed { reason, peer_hash } => {
                out.u8(*reason).hash16(peer_hash);
                nat::FAILED
            }
        };
        Packet::written(protocol::NAT, opcode, out)
    }

    /// Decodes a framed `PR_NAT` UDP datagram `<0xF1><size u32 LE><opcode u8><payload>`.
    pub fn decode_datagram(datagram: &[u8]) -> Result<Self, DecodeError> {
        let mut input = PacketReader::of(datagram);
        let proto = input.u8()?;
        if proto != protocol::NAT {
            return Err(DecodeError::new(format!("expected PR_NAT 0xF1, got 0x{proto:02X}")));
        }
        let size = usize::try_from(input.u32()?).map_err(|_| DecodeError::new("PR_NAT size overflow"))?;
        if size == 0 || input.remaining() < size {
            return Err(DecodeError::new("truncated PR_NAT datagram"));
        }
        let opcode = input.u8()?;
        let payload = input.bytes(size.saturating_sub(1))?;
        Self::from_packet(&Packet::of(protocol::NAT, opcode, payload))
    }

    /// Decodes from a [`Packet`] whose protocol is [`protocol::NAT`].
    pub fn from_packet(packet: &Packet) -> Result<Self, DecodeError> {
        if packet.protocol() != protocol::NAT {
            return Err(DecodeError::new(format!("unexpected protocol 0x{:02X} for PR_NAT", packet.protocol())));
        }
        let mut input = packet.reader();
        match packet.opcode() {
            nat::REGISTER => match input.remaining() {
                HASH_LEN => Ok(Self::Register(input.hash16()?)),
                6 => {
                    let port = read_u16_be(&mut input)?;
                    let ip = read_ipv4(&mut input)?;
                    Ok(Self::RegisterAckV4(SocketAddrV4::new(ip, port)))
                }
                other => Err(DecodeError::new(format!("unexpected PR_NAT REGISTER length {other}"))),
            },
            nat::REGISTER_ACK_V6 => {
                let port = read_u16_be(&mut input)?;
                let ip = Ipv6Addr::from(input.hash16()?);
                Ok(Self::RegisterAckV6(SocketAddrV6::new(ip, port, 0, 0)))
            }
            nat::KEEPALIVE => Ok(Self::KeepAlive),
            nat::PING => Ok(Self::Ping),
            nat::SYNC => {
                let ip = read_ipv4(&mut input)?;
                let udp_port = read_u16_be(&mut input)?;
                let conn_ack = input.u32()?;
                let peer_hash = if input.remaining() >= HASH_LEN { Some(input.hash16()?) } else { None };
                Ok(Self::Sync { ip, udp_port, conn_ack, peer_hash })
            }
            nat::SYNC_EX => {
                let ip = read_ipv4(&mut input)?;
                let udp_port = read_u16_be(&mut input)?;
                let conn_ack = input.u32()?;
                let peer_hash = input.hash16()?;
                Ok(Self::SyncEx { ip, udp_port, conn_ack, peer_hash })
            }
            nat::SYNC_IPV6 => {
                let ip = Ipv6Addr::from(input.hash16()?);
                let udp_port = read_u16_be(&mut input)?;
                let conn_ack = input.u32()?;
                let peer_hash = input.hash16()?;
                Ok(Self::SyncIpv6 { ip, udp_port, conn_ack, peer_hash })
            }
            nat::SYNC2 => {
                let our_hash = input.hash16()?;
                let conn_ack = input.u32()?;
                let peer_hash = input.hash16()?;
                Ok(Self::Sync2 { our_hash, conn_ack, peer_hash })
            }
            nat::FAILED => Ok(Self::Failed { reason: input.u8()?, peer_hash: input.hash16()? }),
            other => Err(DecodeError::new(format!("unknown PR_NAT opcode 0x{other:02X}"))),
        }
    }
}

fn read_u16_be(input: &mut PacketReader<'_>) -> Result<u16, DecodeError> {
    let bytes = input.bytes(2)?;
    let arr: [u8; 2] = bytes.try_into().map_err(|_| DecodeError::new("short big-endian u16"))?;
    Ok(u16::from_be_bytes(arr))
}

fn read_ipv4(input: &mut PacketReader<'_>) -> Result<Ipv4Addr, DecodeError> {
    let bytes = input.bytes(4)?;
    let arr: [u8; 4] = bytes.try_into().map_err(|_| DecodeError::new("short IPv4 address"))?;
    Ok(Ipv4Addr::from(arr))
}

/// Refusal reason in `OP_BUDDYCLAIM` (`0xBD`) sub-opcode 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuddyRefuseReason {
    /// All served-buddy slots are occupied or in cool-off.
    Busy = 1,
    /// Offering node is itself firewalled or cannot act as a buddy.
    NotEligible = 2,
    /// Requester is already being served (or same IP already holds a slot).
    AlreadyServed = 3,
}

impl BuddyRefuseReason {
    fn from_wire(code: u8) -> Result<Self, DecodeError> {
        match code {
            1 => Ok(Self::Busy),
            2 => Ok(Self::NotEligible),
            3 => Ok(Self::AlreadyServed),
            other => Err(DecodeError::new(format!("unknown buddy claim refusal reason {other}"))),
        }
    }
}

/// Extended TCP `OP_BUDDYCLAIM` (`0xBD`): claim, accept, or refuse a Kad buddy slot over an open TCP connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuddyClaim {
    /// Sub-opcode `0`: LowID client claims the slot using its 16-byte buddy ID.
    Claim([u8; 16]),
    /// Sub-opcode `1`: Open node accepts the claim.
    Accept,
    /// Sub-opcode `2`: Open node refuses the claim with a reason code.
    Refuse(BuddyRefuseReason),
}

impl BuddyClaim {
    pub fn encode(&self) -> Packet {
        let mut out = PacketWriter::new();
        match self {
            Self::Claim(buddy_id) => {
                out.u8(0).hash16(buddy_id);
            }
            Self::Accept => {
                out.u8(1);
            }
            Self::Refuse(reason) => {
                out.u8(2).u8(*reason as u8);
            }
        }
        Packet::written(protocol::EMULE, extended::BUDDYCLAIM, out)
    }

    pub fn decode(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        match input.u8()? {
            0 => Ok(Self::Claim(input.hash16()?)),
            1 => Ok(Self::Accept),
            2 => Ok(Self::Refuse(BuddyRefuseReason::from_wire(input.u8()?)?)),
            other => Err(DecodeError::new(format!("unknown OP_BUDDYCLAIM sub-opcode {other}"))),
        }
    }
}

/// Optional NAT-T tags carried inside `SERVERIDENT` (`0x41`): `ST_NATT_TOKEN` (`0xAC`, 16-byte token), `ST_NATT_PROOF`
/// (`0xA9`, u32 == 1 when HMAC-SHA256 proof is required) and `ST_NAT_PORT` (`0x9D`, the port of the registry).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerNatTags {
    pub token: Option<[u8; 16]>,
    pub proof_required: bool,
    pub registry_port: Option<u16>,
}

impl ServerNatTags {
    /// Extracts `ST_NATT_TOKEN` and `ST_NATT_PROOF` from a `SERVERIDENT` (`0x41`) packet.
    pub fn decode_from_server_ident(packet: &Packet) -> Result<Self, DecodeError> {
        let mut input = packet.reader();
        let _hash = input.hash16()?;
        let _ip = input.u32()?;
        let _port = input.u16()?;
        let count = input.u32()?;
        let list = read_ed2k_list(&mut input, u64::from(count), file_entry::MAX_TAGS)?;
        let token = tags::hash_value(&list, server_tag::NATT_TOKEN);
        let proof_required = tags::int_value(&list, server_tag::NATT_PROOF) == Some(1);
        let registry_port = tags::int_value(&list, server_tag::NAT_PORT).and_then(|port| u16::try_from(port).ok());
        Ok(Self { token, proof_required, registry_port: registry_port.filter(|port| *port != 0) })
    }

    /// Builds the appropriate `SERVER_NATT_KEEPALIVE` (`0x9F`) packet for `user_hash` and monotonic `counter`.
    pub fn build_keepalive(&self, user_hash: [u8; 16], counter: u32) -> ServerNattKeepAlive {
        match (self.token, self.proof_required) {
            (Some(token), true) => ServerNattKeepAlive::proof(user_hash, &token, counter),
            (Some(token), false) => ServerNattKeepAlive::Token { user_hash, token },
            (None, _) => ServerNattKeepAlive::Plain(user_hash),
        }
    }
}
