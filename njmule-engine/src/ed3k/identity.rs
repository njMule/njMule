// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ed25519 node identity (`Protocol.md` §6.1, §6.3, §10.7, §14.2):
//! - Long-lived 32-byte Ed25519 seed persisted in `Config/ed3k/node.key` (owner-only permissions, never logged).
//! - 128-bit `NodeId = BLAKE3::derive_key("ed3k v1 node id", public_key)[0..16)`.
//! - 96-bit `obf_id = NodeId[0..12)` used to key obfuscated datagrams and derived eD2K user-hash hints.
//! - IP-bound, key-bound `RoutingId` combining the top 21 bits of CRC32C over the masked IPv4/IPv6 prefix with the
//!   low 107 bits of `NodeId`.
//! - §14.2 derived eD2K user hash embedding `NodeId[0..12)`, eMule markers (14 / 111), and 2 BLAKE3 check bytes.

use std::fmt;
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

use data_encoding::HEXLOWER;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use rand::Rng;
use zeroize::Zeroizing;

const NODE_ID_CONTEXT: &str = "ed3k v1 node id";
const DERIVED_ED2K_CONTEXT: &str = "ed3k v1 ed2k user hash";
const RECORD_SIGN_PREFIX: &[u8] = b"ed3k v1 record";

/// Standard eMule marker at byte 5 of an eD2K user hash.
const EMULE_MARKER_5: u8 = 14;
/// Standard eMule marker at byte 14 of an eD2K user hash.
const EMULE_MARKER_14: u8 = 111;

// PKCS#8 of an Ed25519 key up to its 32-byte seed (RFC 8410 §7).
const PKCS8_PREFIX: [u8; 16] =
    [0x30, 0x2E, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2B, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20];

/// Default filename for the persistent 32-byte Ed25519 node seed inside `Config/ed3k/`.
pub const NODE_KEY_FILE: &str = "node.key";

/// 128-bit `ed3k` node identifier derived from an Ed25519 public key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct NodeId(pub [u8; 16]);

impl NodeId {
    /// Computes `NodeId = H("ed3k v1 node id", public_key)[0..16)`.
    pub fn from_public_key(public_key: &[u8; 32]) -> Self {
        let derived = blake3::derive_key(NODE_ID_CONTEXT, public_key);
        let mut id = [0u8; 16];
        id.copy_from_slice(&derived[..16]);
        Self(id)
    }

    /// First 12 bytes (`obf_id`), used to key `quic-obfs` datagrams (§4.3) and §14.2 eD2K hints.
    pub fn obf_id(&self) -> [u8; 12] {
        let mut out = [0u8; 12];
        out.copy_from_slice(&self.0[..12]);
        out
    }

    /// Parses 32 hexadecimal characters (case-insensitive) into a [`NodeId`].
    pub fn parse_hex(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if trimmed.len() != 32 {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        let bytes = HEXLOWER.decode(lower.as_bytes()).ok()?;
        let arr: [u8; 16] = bytes.try_into().ok()?;
        Some(Self(arr))
    }

    /// Lower-case 32-character hexadecimal representation (§6.1).
    pub fn to_hex(&self) -> String {
        HEXLOWER.encode(&self.0)
    }

    /// Computes the IP-bound, key-bound [`RoutingId`] for `address` (§6.3).
    ///
    /// When `named_network_private` is true and `address` is a non-global/private address in a named network, the
    /// routing ID equals the node ID itself (§6.3).
    pub fn routing_id(&self, address: IpAddr, named_network_private: bool) -> RoutingId {
        if named_network_private && is_private_or_local(address) {
            return RoutingId(self.0);
        }
        let r = self.0[15] & 0x07;
        let crc = match address {
            IpAddr::V4(ip4) => crc32c_masked_v4(ip4, r),
            IpAddr::V6(ip6) => crc32c_masked_v6(ip6, r),
        };
        let mut out = self.0;
        let crc_bytes = crc.to_be_bytes();
        out[0] = crc_bytes[0];
        out[1] = crc_bytes[1];
        // Top 5 bits from crc_bytes[2], low 3 bits from NodeId[2].
        out[2] = (crc_bytes[2] & 0xF8) | (self.0[2] & 0x07);
        RoutingId(out)
    }

    /// Derives the §14.2 eD2K user hash carrying `obf_id` and two BLAKE3 check bytes.
    pub fn derived_ed2k_user_hash(&self) -> [u8; 16] {
        let obf = self.obf_id();
        let check = blake3::derive_key(DERIVED_ED2K_CONTEXT, &obf);
        let mut hash = [0u8; 16];
        hash[0..5].copy_from_slice(&obf[0..5]);
        hash[5] = EMULE_MARKER_5;
        hash[6..13].copy_from_slice(&obf[5..12]);
        hash[13] = check[0];
        hash[14] = EMULE_MARKER_14;
        hash[15] = check[1];
        hash
    }
}

impl fmt::Debug for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NodeId({})", self.to_hex())
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// 128-bit Kad routing ID (`Protocol.md` §6.3): top 21 bits bound to IP prefix via CRC32C, low 107 bits from `NodeId`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct RoutingId(pub [u8; 16]);

impl RoutingId {
    /// XOR distance between two 128-bit routing IDs or targets.
    pub fn xor_distance(&self, other: &[u8; 16]) -> [u8; 16] {
        let mut out = [0u8; 16];
        for (dst, (a, b)) in out.iter_mut().zip(self.0.iter().zip(other.iter())) {
            *dst = a ^ b;
        }
        out
    }

    /// Bucket index `0..128` = count of leading identical bits between `self` and `other` (`None` when identical).
    pub fn bucket_index(&self, other: &[u8; 16]) -> Option<usize> {
        let dist = self.xor_distance(other);
        let mut leading = 0usize;
        for byte in dist {
            if byte == 0 {
                leading = leading.saturating_add(8);
            } else {
                leading = leading.saturating_add(usize::try_from(byte.leading_zeros()).unwrap_or(0));
                return Some(leading);
            }
        }
        None
    }

    pub fn to_hex(&self) -> String {
        HEXLOWER.encode(&self.0)
    }
}

impl fmt::Debug for RoutingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RoutingId({})", self.to_hex())
    }
}

/// Recognises a §14.2 derived eD2K user hash, returning its 12-byte `obf_id` prefix when markers and check bytes match.
pub fn parse_ed2k_user_hash_hint(user_hash: &[u8; 16]) -> Option<[u8; 12]> {
    if user_hash[5] != EMULE_MARKER_5 || user_hash[14] != EMULE_MARKER_14 {
        return None;
    }
    let mut obf = [0u8; 12];
    obf[0..5].copy_from_slice(&user_hash[0..5]);
    obf[5..12].copy_from_slice(&user_hash[6..13]);
    let check = blake3::derive_key(DERIVED_ED2K_CONTEXT, &obf);
    if user_hash[13] == check[0] && user_hash[15] == check[1] { Some(obf) } else { None }
}

/// Returns true when `user_hash` carries a valid §14.2 derived-hash structure that no longer matches `node_id`.
pub fn is_stale_derived_hash(user_hash: &[u8; 16], node_id: &NodeId) -> bool {
    parse_ed2k_user_hash_hint(user_hash).is_some_and(|obf| obf != node_id.obf_id())
}

/// Long-lived Ed25519 node signing key; its secret material is zeroized on drop and never printed by `Debug`.
pub struct NodeKey {
    signing: SigningKey,
}

impl fmt::Debug for NodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NodeKey(id={})", self.node_id())
    }
}

impl NodeKey {
    /// Generates a fresh Ed25519 node key using the OS cryptographic RNG.
    pub fn generate() -> Self {
        let mut seed = [0u8; 32];
        rand::rng().fill_bytes(&mut seed);
        Self { signing: SigningKey::from_bytes(&seed) }
    }

    /// Constructs a node key from a 32-byte Ed25519 seed.
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        Self { signing: SigningKey::from_bytes(seed) }
    }

    /// Loads `path` if present (must be exactly 32 bytes), otherwise generates a new key and writes it atomically with
    /// owner-only permissions.
    pub fn load_or_create(path: &Path) -> io::Result<Self> {
        if path.exists() {
            let bytes = fs::read(path)?;
            let seed: [u8; 32] = bytes.try_into().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "ed3k node.key must contain exactly 32 bytes")
            })?;
            return Ok(Self::from_seed(&seed));
        }
        let key = Self::generate();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("key.tmp");
        write_owner_only(&tmp, key.signing.as_bytes())?;
        fs::rename(&tmp, path)?;
        Ok(key)
    }

    /// Raw 32-byte Ed25519 public key.
    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    /// Derived 128-bit [`NodeId`] (§6.1).
    pub fn node_id(&self) -> NodeId {
        NodeId::from_public_key(&self.public_key_bytes())
    }

    /// The key as PKCS#8, for the TLS library.
    pub(crate) fn pkcs8(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(48));
        out.extend_from_slice(&PKCS8_PREFIX);
        out.extend_from_slice(self.signing.as_bytes());
        out
    }

    /// Signs arbitrary bytes deterministically with Ed25519.
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signing.sign(message).to_bytes()
    }

    /// Signs a Kad record under §10.7: `"ed3k v1 record" || kind || target(16) || body`.
    pub fn sign_record(&self, kind: u8, target: &[u8; 16], body: &[u8]) -> [u8; 64] {
        let mut preimage = Vec::with_capacity(RECORD_SIGN_PREFIX.len().saturating_add(17).saturating_add(body.len()));
        preimage.extend_from_slice(RECORD_SIGN_PREFIX);
        preimage.push(kind);
        preimage.extend_from_slice(target);
        preimage.extend_from_slice(body);
        self.sign(&preimage)
    }
}

/// Validates a 32-byte Ed25519 public key under §10.7 strict rules (canonical encoding, on-curve, not of small order).
pub fn validate_public_key_strict(public_key: &[u8; 32]) -> Result<VerifyingKey, &'static str> {
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| "invalid Ed25519 public key encoding")?;
    if key.is_weak() {
        return Err("Ed25519 public key has small order");
    }
    // Decompression takes a `y` above the field's prime too.
    if key.to_edwards().compress().as_bytes() != public_key {
        return Err("Ed25519 public key is not canonical");
    }
    Ok(key)
}

/// Strictly verifies an Ed25519 signature over `message` (`Protocol.md` §10.7): rejects non-canonical `R` or `A`,
/// small-order `R` or `A`, and `S >= L`.
pub fn verify_strict(public_key: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let Ok(key) = validate_public_key_strict(public_key) else {
        return false;
    };
    let sig = Signature::from_bytes(signature);
    key.verify_strict(message, &sig).is_ok()
}

/// Strictly verifies a §10.7 Kad record signature over `"ed3k v1 record" || kind || target(16) || body`.
pub fn verify_record_strict(
    public_key: &[u8; 32],
    kind: u8,
    target: &[u8; 16],
    body: &[u8],
    signature: &[u8; 64],
) -> bool {
    let mut preimage = Vec::with_capacity(RECORD_SIGN_PREFIX.len().saturating_add(17).saturating_add(body.len()));
    preimage.extend_from_slice(RECORD_SIGN_PREFIX);
    preimage.push(kind);
    preimage.extend_from_slice(target);
    preimage.extend_from_slice(body);
    verify_strict(public_key, &preimage, signature)
}

/// Computes the CRC32C (Castagnoli) of an IPv4 address masked per `Protocol.md` §6.3 (`03 0F 3F FF`, `m[0] |= r << 5`).
pub fn crc32c_masked_v4(ip: Ipv4Addr, r: u8) -> u32 {
    let raw = ip.octets();
    let mut masked = [raw[0] & 0x03, raw[1] & 0x0F, raw[2] & 0x3F, raw[3]];
    masked[0] |= (r & 0x07) << 5;
    crc32c(&masked)
}

/// Computes the CRC32C (Castagnoli) of an IPv6 address masked per `Protocol.md` §6.3
/// (`01 03 07 0F 1F 3F 00 00`, `m[0] |= r << 5`).
pub fn crc32c_masked_v6(ip: Ipv6Addr, r: u8) -> u32 {
    let raw = ip.octets();
    let mut masked = [raw[0] & 0x01, raw[1] & 0x03, raw[2] & 0x07, raw[3] & 0x0F, raw[4] & 0x1F, raw[5] & 0x3F, 0, 0];
    masked[0] |= (r & 0x07) << 5;
    crc32c(&masked)
}

/// Pure-Rust bitwise Castagnoli CRC32C (`0x82F6_3B78` reflected polynomial) used on 4- or 8-byte masked prefixes.
pub fn crc32c(data: &[u8]) -> u32 {
    const POLY: u32 = 0x82F6_3B78;
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (POLY & mask);
        }
    }
    !crc
}

fn is_private_or_local(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local() || v4.is_unspecified(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

fn write_owner_only(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes)
    }
}
