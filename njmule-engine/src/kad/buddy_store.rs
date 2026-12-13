// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persists Kad nodes that offered to be our buddy (`kadbuddies.dat`) along with the last session's firewall verdict.
//!
//! Free buddy slots are scarce on the live Kad network. Remembering nodes that recently answered `FINDBUDDY_RES` lets
//! a firewalled node contact up to 5 known-good candidates right on connect (if the previous session ended firewalled)
//! or at the start of every buddy search. Nodes that do not answer within 3 minutes or have not offered in 14 days are
//! pruned automatically.

use std::io;
use std::path::Path;

use crate::kad::uint128::UInt128;
use crate::persist::atomic_files;

pub const FILE_NAME: &str = "kadbuddies.dat";
pub const MAX_ENTRIES: usize = 16;
/// Entries older than 14 days without a new offer are discarded.
pub const EXPIRE_SECS: u64 = 14 * 24 * 3600;
/// Minimum interval before asking the same remembered buddy again during periodic searches.
pub const REASK_SECS: u64 = 30 * 60;
/// An ask without a new offer within 3 minutes counts as a miss and drops the entry.
pub const ANSWER_WINDOW_SECS: u64 = 180;
/// Maximum number of remembered buddies asked per search or on-connect burst.
pub const ASK_PER_SEARCH: usize = 5;

const MAGIC: [u8; 4] = *b"NJKB";
const FILE_VERSION: u8 = 2;
const ENTRY_BYTES: usize = 4 + 2 + 2 + 16 + 16 + 1 + 8 + 8 + 8; // 65 bytes

/// Firewall state a Kad session ended with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionVerdict {
    #[default]
    Unknown = 0,
    Firewalled = 1,
    Open = 2,
}

impl SessionVerdict {
    fn from_u8(byte: u8) -> Self {
        match byte {
            1 => Self::Firewalled,
            2 => Self::Open,
            _ => Self::Unknown,
        }
    }
}

/// One remembered node that answered `FINDBUDDY_RES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuddyEntry {
    /// IPv4 address in host byte order.
    pub ip: u32,
    pub udp_port: u16,
    pub tcp_port: u16,
    pub user_hash: [u8; 16],
    /// Kad ID if known from the routing table, else zero.
    pub kad_id: UInt128,
    pub connect_options: u8,
    pub last_offered: u64,
    pub last_asked: u64,
    pub last_connected: u64,
}

#[derive(Debug, Default)]
pub struct BuddyStore {
    entries: Vec<BuddyEntry>,
    last_session_verdict: SessionVerdict,
}

impl BuddyStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> &[BuddyEntry] {
        &self.entries
    }

    pub fn last_session_verdict(&self) -> SessionVerdict {
        self.last_session_verdict
    }

    pub fn set_last_session_verdict(&mut self, verdict: SessionVerdict) {
        self.last_session_verdict = verdict;
    }

    /// Loads `kadbuddies.dat`; missing or damaged files leave the store empty.
    pub fn load(&mut self, path: &Path, now_secs: u64) {
        self.entries.clear();
        self.last_session_verdict = SessionVerdict::Unknown;
        let Ok(data) = std::fs::read(path) else {
            return;
        };
        if let Some((verdict, entries)) = decode(&data) {
            self.last_session_verdict = verdict;
            self.entries = entries;
            self.prune(now_secs);
            tracing::debug!(
                "Kad: loaded {} remembered buddies, last session {:?}",
                self.entries.len(),
                self.last_session_verdict
            );
        }
    }

    /// Prunes expired/missed entries and writes `kadbuddies.dat` atomically.
    pub fn save(&mut self, path: &Path, now_secs: u64) -> io::Result<()> {
        self.prune(now_secs);
        let data = encode(self.last_session_verdict, &self.entries);
        atomic_files::write(path, &data)
    }

    /// Records a `FINDBUDDY_RES` offer, refreshing an existing `(ip, udp_port)` entry or evicting the oldest offer.
    pub fn note_offer(&mut self, mut offer: BuddyEntry, now_secs: u64) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.ip == offer.ip && e.udp_port == offer.udp_port) {
            let asked = existing.last_asked;
            let connected = existing.last_connected;
            *existing = offer;
            existing.last_asked = asked;
            existing.last_connected = connected;
            existing.last_offered = now_secs;
            return;
        }
        if self.entries.len() >= MAX_ENTRIES
            && let Some((oldest_idx, _)) = self.entries.iter().enumerate().min_by_key(|(_, e)| e.last_offered)
        {
            self.entries.remove(oldest_idx);
        }
        offer.last_offered = now_secs;
        self.entries.push(offer);
    }

    /// Stamps `last_connected` when a TCP buddy link to `(ip, tcp_port)` completes its handshake.
    pub fn note_connected(&mut self, ip: u32, tcp_port: u16, now_secs: u64) {
        for entry in &mut self.entries {
            if entry.ip == ip && entry.tcp_port == tcp_port {
                entry.last_connected = now_secs;
            }
        }
    }

    /// Drops missed and expired nodes, then selects up to [`ASK_PER_SEARCH`] due entries (most recently connected,
    /// then most recently offered), stamps `last_asked = now_secs`, and returns them. Entries for which `skip(ip)`
    /// returns `true` are left untouched.
    pub fn take_due(
        &mut self,
        now_secs: u64,
        ignore_reask: bool,
        mut skip: impl FnMut(u32) -> bool,
    ) -> Vec<BuddyEntry> {
        self.prune(now_secs);
        let mut indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                !skip(entry.ip) && (ignore_reask || now_secs.saturating_sub(entry.last_asked) >= REASK_SECS)
            })
            .map(|(index, _)| index)
            .collect();
        indices.sort_by(|&a, &b| {
            let ea = self.entries.get(a);
            let eb = self.entries.get(b);
            match (ea, eb) {
                (Some(ea), Some(eb)) => {
                    eb.last_connected.cmp(&ea.last_connected).then_with(|| eb.last_offered.cmp(&ea.last_offered))
                }
                _ => std::cmp::Ordering::Equal,
            }
        });
        indices.truncate(ASK_PER_SEARCH);

        let mut picked = Vec::with_capacity(indices.len());
        for idx in indices {
            if let Some(entry) = self.entries.get_mut(idx) {
                entry.last_asked = now_secs;
                picked.push(*entry);
            }
        }
        picked
    }

    /// Removes entries that went unanswered past [`ANSWER_WINDOW_SECS`] or expired past [`EXPIRE_SECS`].
    pub fn prune(&mut self, now_secs: u64) {
        self.entries.retain(|entry| {
            let missed = entry.last_asked > entry.last_offered
                && now_secs.saturating_sub(entry.last_asked) >= ANSWER_WINDOW_SECS;
            let expired = now_secs.saturating_sub(entry.last_offered) >= EXPIRE_SECS;
            !(missed || expired)
        });
    }
}

fn encode(verdict: SessionVerdict, entries: &[BuddyEntry]) -> Vec<u8> {
    let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(10usize.saturating_add(entries.len().saturating_mul(ENTRY_BYTES)));
    out.extend_from_slice(&MAGIC);
    out.push(FILE_VERSION);
    out.push(verdict as u8);
    out.extend_from_slice(&count.to_le_bytes());
    for entry in entries {
        out.extend_from_slice(&entry.ip.to_le_bytes());
        out.extend_from_slice(&entry.udp_port.to_le_bytes());
        out.extend_from_slice(&entry.tcp_port.to_le_bytes());
        out.extend_from_slice(&entry.user_hash);
        out.extend_from_slice(&entry.kad_id.to_big_endian());
        out.push(entry.connect_options);
        out.extend_from_slice(&entry.last_offered.to_le_bytes());
        out.extend_from_slice(&entry.last_asked.to_le_bytes());
        out.extend_from_slice(&entry.last_connected.to_le_bytes());
    }
    out
}

fn decode(data: &[u8]) -> Option<(SessionVerdict, Vec<BuddyEntry>)> {
    if data.get(0..4)? != MAGIC || *data.get(4)? != FILE_VERSION {
        return None;
    }
    let verdict = SessionVerdict::from_u8(*data.get(5)?);
    let count = usize::try_from(read_u32(data, 6)?).ok()?;
    if count > MAX_ENTRIES {
        return None;
    }
    let mut offset = 10_usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let ip = read_u32(data, offset)?;
        let udp_port = read_u16(data, offset.checked_add(4)?)?;
        let tcp_port = read_u16(data, offset.checked_add(6)?)?;
        let hash_start = offset.checked_add(8)?;
        let hash_end = hash_start.checked_add(16)?;
        let user_hash: [u8; 16] = data.get(hash_start..hash_end)?.try_into().ok()?;
        let id_end = hash_end.checked_add(16)?;
        let kad_id_bytes: [u8; 16] = data.get(hash_end..id_end)?.try_into().ok()?;
        let connect_options = *data.get(id_end)?;
        let last_offered = read_u64(data, id_end.checked_add(1)?)?;
        let last_asked = read_u64(data, id_end.checked_add(9)?)?;
        let last_connected = read_u64(data, id_end.checked_add(17)?)?;
        entries.push(BuddyEntry {
            ip,
            udp_port,
            tcp_port,
            user_hash,
            kad_id: UInt128::from_big_endian(kad_id_bytes),
            connect_options,
            last_offered,
            last_asked,
            last_connected,
        });
        offset = offset.checked_add(ENTRY_BYTES)?;
    }
    Some((verdict, entries))
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(at..at.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64(data: &[u8], at: usize) -> Option<u64> {
    let bytes: [u8; 8] = data.get(at..at.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}
