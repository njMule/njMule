// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `quic-obfs` datagram obfuscation, handshake fragmentation, and §14.1 eD2K UDP demultiplexing
//! (`Protocol.md` §4.3, §4.4, §4.5, §14.1).
//!
//! Wire layout: `salt(8) || mask( magic(4) || kp(1) || pad(pad_len) || body )` where `magic = "e3k\x01"`,
//! `kp = (kind << 6) | pad_len`, and `mask` is XOR with BLAKE3 keyed XOF keyed by
//! `BLAKE3::derive_key("ed3k v1 obfs", net_id || obf_id(12) || dir(1) || salt(8))`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use rand::{Rng, RngExt};

/// Wire magic for `quic-obfs` version 1 (`"e3k\x01"`).
pub const MAGIC: [u8; 4] = [0x65, 0x33, 0x6B, 0x01];
/// Length of the cleartext salt prefix.
pub const SALT_LEN: usize = 8;
/// Fixed header overhead (`salt(8) + magic(4) + kp(1)`).
pub const HEADER_OVERHEAD: usize = SALT_LEN + 4 + 1;
/// Maximum random padding length encoded in the low 6 bits of `kp`.
pub const MAX_PAD_LEN: usize = 63;
/// Number of bytes masked past header+padding for `DATA` datagrams (§4.3).
pub const DATA_MASK_BYTES: usize = 64;
/// Maximum reassembled handshake message size (§4.4).
pub const MAX_FRAGMENT_MESSAGE_BYTES: usize = 1_500;
/// Maximum incomplete fragmented messages kept per source socket address (§4.4).
pub const MAX_INCOMPLETE_PER_SOURCE: usize = 4;
/// Maximum total bytes held across all incomplete fragment buffers (§4.4).
pub const MAX_TOTAL_FRAGMENT_BYTES: usize = 4 * 1024 * 1024;
/// Maximum total incomplete fragment messages across all sources (§4.4).
pub const MAX_TOTAL_FRAGMENT_MESSAGES: usize = 65_536;
/// Lifetime of an incomplete fragmented message (§4.4).
pub const FRAGMENT_TIMEOUT: Duration = Duration::from_secs(3);

/// First-byte values reserved for plain eD2K/eMule/Kad UDP headers (§4.3, §14.1): never emitted as `salt[0]`.
pub const EXCLUDED_SALT_FIRST_BYTES: [u8; 7] = [0xE3, 0xE4, 0xE5, 0xC5, 0xD4, 0xA3, 0xB2];

const NET_ID_CONTEXT: &str = "ed3k v1 net";
const OBFS_KEY_CONTEXT: &str = "ed3k v1 obfs";

/// Direction byte entering the obfuscation key derivation (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Direction {
    /// To the node that accepted the connection (and always for `PROBE`).
    ToAcceptor = 0x00,
    /// From the node that accepted the connection back to the dialler.
    FromAcceptor = 0x01,
}

/// Datagram kind encoded in the top 2 bits of `kp` (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ObfsKind {
    Data = 0,
    Handshake = 1,
    Fragment = 2,
    Probe = 3,
}

impl ObfsKind {
    fn from_bits(bits: u8) -> Self {
        match bits & 0x03 {
            0 => Self::Data,
            1 => Self::Handshake,
            2 => Self::Fragment,
            _ => Self::Probe,
        }
    }
}

/// Optional named-network identifier (`None` = public `ed3k` network, `Some(net_id)` = test or closed network).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct NetworkId(pub Option<[u8; 16]>);

impl NetworkId {
    /// The public `ed3k` network (`net_id` empty).
    pub const PUBLIC: Self = Self(None);

    /// Derives `net_id = H("ed3k v1 net", name)[0..16)` for a test or closed network (`name` 1..=32 bytes).
    pub fn from_name(name: &[u8]) -> Option<Self> {
        if name.is_empty() || name.len() > 32 {
            return None;
        }
        let derived = blake3::derive_key(NET_ID_CONTEXT, name);
        let mut id = [0u8; 16];
        id.copy_from_slice(&derived[..16]);
        Some(Self(Some(id)))
    }

    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            Some(bytes) => bytes.as_slice(),
            None => &[],
        }
    }
}

/// Returns true when `datagram` starts with a plaintext eD2K/eMule/Kad UDP protocol byte (§14.1).
pub fn is_plain_ed2k_datagram(datagram: &[u8]) -> bool {
    datagram.first().is_some_and(|b| EXCLUDED_SALT_FIRST_BYTES.contains(b))
}

/// Generates a random 8-byte salt whose first byte avoids [`EXCLUDED_SALT_FIRST_BYTES`].
pub fn random_salt(rng: &mut impl Rng) -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    rng.fill_bytes(&mut salt);
    while EXCLUDED_SALT_FIRST_BYTES.contains(&salt[0]) {
        salt[0] = rng.random();
    }
    salt
}

/// Derives the 32-byte per-datagram obfuscation key `H("ed3k v1 obfs", net_id || obf_id || dir || salt)`.
pub fn derive_obfs_key(net: NetworkId, obf_id: &[u8; 12], dir: Direction, salt: &[u8; SALT_LEN]) -> [u8; 32] {
    let mut input = Vec::with_capacity(16 + 12 + 1 + SALT_LEN);
    input.extend_from_slice(net.as_bytes());
    input.extend_from_slice(obf_id);
    input.push(dir as u8);
    input.extend_from_slice(salt);
    blake3::derive_key(OBFS_KEY_CONTEXT, &input)
}

/// Masks a datagram using an explicit `salt` and `pad` slice (deterministic for test vectors; production callers pass
/// random salt/pad).
pub fn mask_datagram_with(
    net: NetworkId,
    obf_id: &[u8; 12],
    dir: Direction,
    kind: ObfsKind,
    salt: [u8; SALT_LEN],
    pad: &[u8],
    body: &[u8],
) -> Option<Vec<u8>> {
    if pad.len() > MAX_PAD_LEN {
        return None;
    }
    if kind == ObfsKind::Probe && body.len() != 8 {
        return None;
    }
    if kind == ObfsKind::Fragment && body.len() < 2 {
        return None;
    }
    let kp = ((kind as u8) << 6) | (u8::try_from(pad.len()).ok()? & 0x3F);
    let plain_len = 5usize.checked_add(pad.len())?.checked_add(body.len())?;
    let mut out = Vec::with_capacity(SALT_LEN.checked_add(plain_len)?);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&MAGIC);
    out.push(kp);
    out.extend_from_slice(pad);
    out.extend_from_slice(body);

    let key = derive_obfs_key(net, obf_id, dir, &salt);
    let mask_count = match kind {
        ObfsKind::Data => 5usize.saturating_add(pad.len()).saturating_add(body.len().min(DATA_MASK_BYTES)),
        ObfsKind::Handshake | ObfsKind::Fragment | ObfsKind::Probe => plain_len,
    };
    let mut keystream = vec![0u8; mask_count];
    blake3::Hasher::new_keyed(&key).finalize_xof().fill(&mut keystream);
    if let Some(masked_part) = out.get_mut(SALT_LEN..SALT_LEN.saturating_add(mask_count)) {
        for (byte, ks) in masked_part.iter_mut().zip(keystream.iter()) {
            *byte ^= *ks;
        }
    }
    Some(out)
}

/// Decoded obfuscated datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmaskedDatagram {
    pub kind: ObfsKind,
    pub salt: [u8; SALT_LEN],
    pub body: Vec<u8>,
}

/// Attempts to unmask `datagram` under `(net, obf_id, dir)`. Only the first 5 header bytes are unmasked first to check
/// [`MAGIC`]; non-matching or malformed datagrams return `None`.
pub fn unmask_datagram(net: NetworkId, obf_id: &[u8; 12], dir: Direction, datagram: &[u8]) -> Option<UnmaskedDatagram> {
    if datagram.len() < HEADER_OVERHEAD {
        return None;
    }
    let salt: [u8; SALT_LEN] = datagram.get(..SALT_LEN)?.try_into().ok()?;
    let key = derive_obfs_key(net, obf_id, dir, &salt);
    let mut xof = blake3::Hasher::new_keyed(&key).finalize_xof();
    let mut header_ks = [0u8; 5];
    xof.fill(&mut header_ks);

    let enc_header = datagram.get(SALT_LEN..HEADER_OVERHEAD)?;
    let mut header = [0u8; 5];
    for ((dst, &enc), &ks) in header.iter_mut().zip(enc_header.iter()).zip(header_ks.iter()) {
        *dst = enc ^ ks;
    }
    if header[0..4] != MAGIC {
        return None;
    }
    let kp = header[4];
    let kind = ObfsKind::from_bits(kp >> 6);
    let pad_len = usize::from(kp & 0x3F);
    let body_start = HEADER_OVERHEAD.checked_add(pad_len)?;
    if datagram.len() < body_start {
        return None;
    }
    let enc_body = datagram.get(body_start..)?;
    match kind {
        ObfsKind::Probe if enc_body.len() != 8 => return None,
        ObfsKind::Fragment if enc_body.len() < 2 => return None,
        _ => {}
    }

    // Skip the padding keystream bytes, then unmask the required body prefix (or whole body).
    if pad_len > 0 {
        let mut skip = vec![0u8; pad_len];
        xof.fill(&mut skip);
    }
    let unmask_len = match kind {
        ObfsKind::Data => enc_body.len().min(DATA_MASK_BYTES),
        ObfsKind::Handshake | ObfsKind::Fragment | ObfsKind::Probe => enc_body.len(),
    };
    let mut body = enc_body.to_vec();
    if unmask_len > 0 {
        let mut body_ks = vec![0u8; unmask_len];
        xof.fill(&mut body_ks);
        if let Some(target) = body.get_mut(..unmask_len) {
            for (byte, ks) in target.iter_mut().zip(body_ks.iter()) {
                *byte ^= *ks;
            }
        }
    }

    // Validate QUIC long/short header bit (§4.3).
    match kind {
        ObfsKind::Data if body.first().is_none_or(|b| b & 0x80 != 0) => return None,
        ObfsKind::Handshake if body.first().is_none_or(|b| b & 0x80 == 0) => return None,
        _ => {}
    }

    Some(UnmaskedDatagram { kind, salt, body })
}

/// Splits a QUIC handshake datagram into `pieces` (`2..=4`) fragment payloads (`msg_id || frag || slice`) of random
/// sizes, which blur the fixed size of QUIC's first packets (§4.4).
pub fn split_handshake_fragments(body: &[u8], msg_id: u8, pieces: u8, rng: &mut impl Rng) -> Option<Vec<Vec<u8>>> {
    if !(2..=4).contains(&pieces) || body.len() < usize::from(pieces) {
        return None;
    }
    let mut cuts = vec![0, body.len()];
    while cuts.len() <= usize::from(pieces) {
        let cut = rng.random_range(1..body.len());
        if !cuts.contains(&cut) {
            cuts.push(cut);
        }
    }
    cuts.sort_unstable();
    let mut out = Vec::with_capacity(usize::from(pieces));
    for (idx, piece) in (0..pieces).zip(cuts.windows(2)) {
        let [from, to] = piece else {
            return None;
        };
        let slice = body.get(*from..*to)?;
        let mut payload = Vec::with_capacity(2usize.saturating_add(slice.len()));
        payload.push(msg_id);
        payload.push((idx << 4) | pieces);
        payload.extend_from_slice(slice);
        out.push(payload);
    }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FragmentKey {
    source: SocketAddr,
    obf_id: [u8; 12],
    dir: Direction,
    msg_id: u8,
}

struct FragmentBuffer {
    total: u8,
    received: Vec<Option<Vec<u8>>>,
    received_count: u8,
    total_bytes: usize,
    created_at: Instant,
}

/// Bounded reassembler for `FRAGMENT` handshake datagrams (`Protocol.md` §4.4).
#[derive(Default)]
pub struct FragmentAssembler {
    buffers: HashMap<FragmentKey, FragmentBuffer>,
    total_bytes: usize,
}

impl FragmentAssembler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one unmasked `FRAGMENT` body (`msg_id || frag || piece`), returning the reassembled QUIC handshake
    /// datagram once all pieces have arrived.
    pub fn push(
        &mut self,
        source: SocketAddr,
        obf_id: [u8; 12],
        dir: Direction,
        payload: &[u8],
        now: Instant,
    ) -> Option<Vec<u8>> {
        self.prune_expired(now);
        let &msg_id = payload.first()?;
        let &frag = payload.get(1)?;
        let idx = frag >> 4;
        let total = frag & 0x0F;
        if total < 2 || idx >= total {
            return None;
        }
        let piece = payload.get(2..)?;
        if piece.len() > MAX_FRAGMENT_MESSAGE_BYTES {
            return None;
        }
        let key = FragmentKey { source, obf_id, dir, msg_id };

        if !self.buffers.contains_key(&key) {
            self.enforce_per_source_limit(source);
            self.enforce_global_limits(piece.len());
            self.buffers.insert(
                key,
                FragmentBuffer {
                    total,
                    received: vec![None; usize::from(total)],
                    received_count: 0,
                    total_bytes: 0,
                    created_at: now,
                },
            );
        }

        let buf = self.buffers.get_mut(&key)?;
        if buf.total != total {
            return None;
        }
        let slot = buf.received.get_mut(usize::from(idx))?;
        if slot.is_some() {
            // First piece for a given index wins (§4.4).
            return None;
        }
        let next_msg_bytes = buf.total_bytes.saturating_add(piece.len());
        if next_msg_bytes > MAX_FRAGMENT_MESSAGE_BYTES {
            let removed = self.buffers.remove(&key);
            if let Some(old) = removed {
                self.total_bytes = self.total_bytes.saturating_sub(old.total_bytes);
            }
            return None;
        }
        *slot = Some(piece.to_vec());
        buf.received_count = buf.received_count.saturating_add(1);
        buf.total_bytes = next_msg_bytes;
        self.total_bytes = self.total_bytes.saturating_add(piece.len());

        if buf.received_count == buf.total {
            let finished = self.buffers.remove(&key)?;
            self.total_bytes = self.total_bytes.saturating_sub(finished.total_bytes);
            let mut joined = Vec::with_capacity(finished.total_bytes);
            for part in finished.received.into_iter().flatten() {
                joined.extend_from_slice(&part);
            }
            return Some(joined);
        }
        None
    }

    pub fn pending_count(&self) -> usize {
        self.buffers.len()
    }

    pub fn prune_expired(&mut self, now: Instant) {
        let mut removed_bytes = 0usize;
        self.buffers.retain(|_, buf| {
            let keep = now.saturating_duration_since(buf.created_at) < FRAGMENT_TIMEOUT;
            if !keep {
                removed_bytes = removed_bytes.saturating_add(buf.total_bytes);
            }
            keep
        });
        self.total_bytes = self.total_bytes.saturating_sub(removed_bytes);
    }

    fn enforce_per_source_limit(&mut self, source: SocketAddr) {
        while self.buffers.keys().filter(|k| k.source == source).count() >= MAX_INCOMPLETE_PER_SOURCE {
            if let Some(oldest) = self
                .buffers
                .iter()
                .filter(|(k, _)| k.source == source)
                .min_by_key(|(_, buf)| buf.created_at)
                .map(|(&k, _)| k)
            {
                if let Some(old) = self.buffers.remove(&oldest) {
                    self.total_bytes = self.total_bytes.saturating_sub(old.total_bytes);
                }
            } else {
                break;
            }
        }
    }

    fn enforce_global_limits(&mut self, incoming_len: usize) {
        while self.buffers.len() >= MAX_TOTAL_FRAGMENT_MESSAGES
            || self.total_bytes.saturating_add(incoming_len) > MAX_TOTAL_FRAGMENT_BYTES
        {
            if let Some(oldest) = self.buffers.iter().min_by_key(|(_, buf)| buf.created_at).map(|(&k, _)| k) {
                if let Some(old) = self.buffers.remove(&oldest) {
                    self.total_bytes = self.total_bytes.saturating_sub(old.total_bytes);
                }
            } else {
                break;
            }
        }
    }
}
