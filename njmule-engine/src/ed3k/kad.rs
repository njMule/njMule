// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `ed3k` Kad DHT (`Protocol.md` §10):
//! - Record target derivation (`SOURCE`/`NOTE`/`MEMBER`, `KEYWORD`, `ALIAS`, `HEAD`, `LIVE`, `GATE`, `SUB`, etc.)
//!   and normative Unicode tokenisation (§10.1: NFKC -> case fold -> NFKC -> strip Cf -> L/M/N runs -> unspaced script
//!   overlapping pairs -> extension exclusion).
//! - Dual-stack `Ed3kRoutingTable` (128 buckets × K=10 verified contacts per IPv4/IPv6 family, dialled-in cap 5/10,
//!   IP diversity bounds, 2-strike removal with 5 min spacing, per-family offline detection).
//! - Atomic `Config/ed3k/kad.dat` persistence of verified contacts.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::time::{Duration, Instant};

use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

use crate::ed3k::identity::{NodeId, RoutingId};
use crate::ed3k::transport::{BlockGroup, HostGroup, SiteGroup};
use crate::ed3k::wire::{decode_compact_nodes, encode_compact_node};

/// Bucket capacity K (`Protocol.md` §10.2).
pub const BUCKET_K: usize = 10;
/// Maximum dialled-in contacts per bucket (§10.2: half of K).
pub const MAX_DIALLED_IN_PER_BUCKET: usize = 5;
/// Minimum spacing between two consecutive failed contact attempts before eviction (§10.2).
pub const RETRY_FAILURE_GAP: Duration = Duration::from_secs(5 * 60);
/// Silence duration + failed distinct sites needed to classify a family as offline (§10.2).
pub const OFFLINE_SILENCE: Duration = Duration::from_secs(2 * 60);
pub const OFFLINE_MIN_FAILED_SITES: usize = 4;
/// Maximum keywords published per file (§10.1).
pub const MAX_PUBLISH_KEYWORDS: usize = 40;
/// Default persistence filename inside `Config/ed3k/`.
pub const KAD_DAT_FILE: &str = "kad.dat";
const KAD_DAT_MAGIC: &[u8; 8] = b"ED3KKAD1";

// IP diversity limits of a bucket and of the whole table (`extensions/ip-diversity.md` §2.1).
const MAX_PER_BUCKET_SITE: usize = 2;
const MAX_PER_BUCKET_BLOCK: usize = 4;
const MAX_PER_TABLE_HOST: usize = 1;
const MAX_PER_TABLE_SITE: usize = 10;
const MAX_PER_TABLE_BLOCK: usize = 20;
// A host whose contact was removed is not taken under another node ID for this long.
const CHURN_MEMORY: Duration = Duration::from_secs(60 * 60);

/// Derives the 128-bit target for `SOURCE`, `NOTE`, `MEMBER`, or `ANON` records (`root[0..16)`).
pub fn file_target(root: &[u8; 32]) -> [u8; 16] {
    let mut out = [0u8; 16];
    out.copy_from_slice(&root[..16]);
    out
}

/// Derives the 128-bit `KEYWORD` target: `H("ed3k v1 keyword", level(1) || word)[0..16)` (§10.1).
pub fn keyword_target(level: u8, word: &str) -> [u8; 16] {
    let mut input = Vec::with_capacity(1usize.saturating_add(word.len()));
    input.push(level);
    input.extend_from_slice(word.as_bytes());
    derived_target("ed3k v1 keyword", &input)
}

/// Derives the 128-bit `ALIAS` target: `H("ed3k v1 alias", len(scheme) || scheme || id)[0..16)` (§10.1).
pub fn alias_target(scheme: &str, id: &[u8]) -> Option<[u8; 16]> {
    let scheme_len = u8::try_from(scheme.len()).ok()?;
    let mut input = Vec::with_capacity(1usize.saturating_add(scheme.len()).saturating_add(id.len()));
    input.push(scheme_len);
    input.extend_from_slice(scheme.as_bytes());
    input.extend_from_slice(id);
    Some(derived_target("ed3k v1 alias", &input))
}

/// Derives the `ed2k` scheme `ALIAS` target (`md4(16) || size_be(8)`) for §7.4 / §14.4 resolution.
pub fn ed2k_alias_target(ed2k_hash: &[u8; 16], size: u64) -> [u8; 16] {
    let mut id = [0u8; 24];
    id[..16].copy_from_slice(ed2k_hash);
    id[16..24].copy_from_slice(&size.to_be_bytes());
    alias_target("ed2k", &id).unwrap_or([0u8; 16])
}

/// Derives the 128-bit `HEAD` target: `H("ed3k v1 set head", key || id)[0..16)`.
pub fn set_head_target(key: &[u8; 32], id: &[u8]) -> [u8; 16] {
    let mut input = Vec::with_capacity(32usize.saturating_add(id.len()));
    input.extend_from_slice(key);
    input.extend_from_slice(id);
    derived_target("ed3k v1 set head", &input)
}

/// Derives the 128-bit `GATE` target: `H("ed3k v1 gate", node_id)[0..16)`.
pub fn gate_target(node_id: &NodeId) -> [u8; 16] {
    derived_target("ed3k v1 gate", &node_id.0)
}

fn derived_target(context: &str, input: &[u8]) -> [u8; 16] {
    let hash = blake3::derive_key(context, input);
    let mut out = [0u8; 16];
    out.copy_from_slice(&hash[..16]);
    out
}

/// Result of §10.1 name tokenisation: distinct words (used for `Query` matching) and keywords (used to derive
/// `KEYWORD` targets), plus the detected extension if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenisedName {
    pub words: Vec<String>,
    pub keywords: Vec<String>,
    pub extension: Option<String>,
}

/// Implements `Protocol.md` §10.1 steps 1–4 (NFKC -> full case folding -> NFKC -> strip Cf -> L/M/N runs ->
/// overlapping pairs for unspaced scripts -> extension exclusion).
pub fn tokenise_name(raw: &str) -> TokenisedName {
    // Step 1: NFKC -> full case fold -> NFKC -> strip General Category Cf.
    let norm1: String = raw.nfkc().collect();
    let folded = full_case_fold(&norm1);
    let normalised: String = folded.nfkc().filter(|&ch| get_general_category(ch) != GeneralCategory::Format).collect();

    // Step 4 (computed from post-step-1 normalised string): extension = 1..=8 L/N code points after last '.'.
    let extension = normalised.rsplit_once('.').and_then(|(_, tail)| {
        let count = tail.chars().count();
        if (1..=8).contains(&count) && tail.chars().all(is_letter_or_number) { Some(tail.to_owned()) } else { None }
    });

    let words = extract_distinct_words(&normalised);
    let ext_words: HashSet<String> =
        extension.as_deref().map_or_else(HashSet::new, |ext| extract_distinct_words(ext).into_iter().collect());

    let keywords: Vec<String> =
        words.iter().filter(|w| w.len() >= 2 && !ext_words.contains(w.as_str())).cloned().collect();

    TokenisedName { words, keywords, extension }
}

/// Selects the keywords to publish for `name` per §10.1: prefers ≥ 3-byte keywords when available, falling back to
/// 2-byte ones otherwise, capped at [`MAX_PUBLISH_KEYWORDS`].
pub fn publish_keywords(name: &str) -> Vec<String> {
    let tok = tokenise_name(name);
    let long: Vec<String> = tok.keywords.iter().filter(|w| w.len() >= 3).cloned().collect();
    let mut chosen = if long.is_empty() { tok.keywords } else { long };
    chosen.truncate(MAX_PUBLISH_KEYWORDS);
    chosen
}

fn full_case_fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        // Handle special Unicode full case folding cases where Rust's `to_lowercase` differs from Unicode CaseFolding.txt.
        match ch {
            'ß' | 'ẞ' => out.push_str("ss"),
            'İ' => out.push_str("i\u{0307}"),
            'ς' => out.push('σ'),
            other => {
                for lower in other.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    out
}

fn extract_distinct_words(normalised: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    let mut push_unique = |w: String| {
        if !w.is_empty() && seen.insert(w.clone()) {
            words.push(w);
        }
    };

    // Step 2: maximal runs of L, M, N.
    let mut run: Vec<char> = Vec::new();
    let flush_run = |run: &mut Vec<char>, push: &mut dyn FnMut(String)| {
        if run.is_empty() {
            return;
        }
        // Step 3: split out unspaced-script sub-runs into overlapping pairs.
        let mut idx = 0usize;
        while idx < run.len() {
            let unspaced = run.get(idx).copied().is_some_and(is_unspaced_script);
            let start = idx;
            while idx < run.len() && run.get(idx).copied().is_some_and(is_unspaced_script) == unspaced {
                idx = idx.saturating_add(1);
            }
            let Some(sub) = run.get(start..idx) else {
                continue;
            };
            if unspaced {
                if sub.len() == 1 {
                    let s: String = sub.iter().collect();
                    push(s);
                } else {
                    for pair in sub.windows(2) {
                        let s: String = pair.iter().collect();
                        push(s);
                    }
                }
            } else {
                let s: String = sub.iter().collect();
                push(s);
            }
        }
        run.clear();
    };

    for ch in normalised.chars() {
        if is_word_char(ch) {
            run.push(ch);
        } else {
            flush_run(&mut run, &mut push_unique);
        }
    }
    flush_run(&mut run, &mut push_unique);
    words
}

fn is_word_char(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
            | GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

fn is_letter_or_number(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
            | GeneralCategory::LetterNumber
            | GeneralCategory::OtherNumber
    )
}

fn is_unspaced_script(ch: char) -> bool {
    let cp = u32::from(ch);
    matches!(
        cp,
        0x3005..=0x3007
            | 0x3040..=0x30FF
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0x20000..=0x323AF
            | 0x0E00..=0x0E7F
            | 0x0E80..=0x0EFF
            | 0x1780..=0x17FF
            | 0x1000..=0x109F
            | 0xA9E0..=0xA9FF
            | 0xAA60..=0xAA7F
    )
}

/// Verified contact stored in one family's routing table (§10.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub node_id: NodeId,
    pub routing_id: RoutingId,
    pub endpoint: SocketAddr,
    pub dialled_in: bool,
    pub inserted_at: Instant,
    pub last_verified: Instant,
    pub first_failure_at: Option<Instant>,
}

/// One address-family routing table (`IPv4` or `IPv6`) implementing `Protocol.md` §10.2.
pub struct FamilyRoutingTable {
    own_routing_id: RoutingId,
    named_network_private: bool,
    buckets: Vec<Vec<Contact>>,
    last_activity: Instant,
    failed_sites_since_activity: HashSet<SiteGroup>,
    offline: bool,
    // Hosts whose contact was removed, with its node ID and when.
    removed: HashMap<HostGroup, (NodeId, Instant)>,
}

impl FamilyRoutingTable {
    pub fn new(own_routing_id: RoutingId, named_network_private: bool, now: Instant) -> Self {
        Self {
            own_routing_id,
            named_network_private,
            buckets: (0..128).map(|_| Vec::new()).collect(),
            last_activity: now,
            failed_sites_since_activity: HashSet::new(),
            offline: false,
            removed: HashMap::new(),
        }
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub fn len(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Notes incoming valid network activity in this family, ending offline mode if active (§10.2).
    pub fn note_activity(&mut self, now: Instant) {
        self.last_activity = now;
        self.failed_sites_since_activity.clear();
        self.offline = false;
    }

    /// Inserts or refreshes a verified router contact (`ROUTER` + `nat == 1` verified outbound).
    pub fn insert_verified(&mut self, node_id: NodeId, endpoint: SocketAddr, dialled_in: bool, now: Instant) -> bool {
        self.note_activity(now);
        let routing_id = node_id.routing_id(endpoint.ip(), self.named_network_private);
        let Some(bucket_idx) = self.own_routing_id.bucket_index(&routing_id.0) else {
            return false;
        };

        // Already present? Refresh timestamp and clear failures.
        if let Some(bucket) = self.buckets.get_mut(bucket_idx)
            && let Some(existing) = bucket.iter_mut().find(|c| c.node_id == node_id)
        {
            existing.endpoint = endpoint;
            existing.routing_id = routing_id;
            existing.last_verified = now;
            existing.first_failure_at = None;
            return true;
        }

        let ip = endpoint.ip();
        let counted = !(self.named_network_private && is_private_ip(ip));
        if counted {
            let (host, site, block) = (HostGroup::of(ip), SiteGroup::of(ip), BlockGroup::of(ip));
            self.removed.retain(|_, (_, at)| now.saturating_duration_since(*at) < CHURN_MEMORY);
            if self.removed.get(&host).is_some_and(|(id, _)| *id != node_id) {
                return false;
            }
            let over = |contacts: &mut dyn Iterator<Item = IpAddr>, hosts: usize, sites: usize, blocks: usize| {
                let (mut same_host, mut same_site, mut same_block) = (0usize, 0usize, 0usize);
                for other in contacts {
                    same_host = same_host.saturating_add(usize::from(HostGroup::of(other) == host));
                    same_site = same_site.saturating_add(usize::from(SiteGroup::of(other) == site));
                    same_block = same_block.saturating_add(usize::from(BlockGroup::of(other) == block));
                }
                same_host >= hosts || same_site >= sites || same_block >= blocks
            };
            let mut table = self.buckets.iter().flatten().map(|contact| contact.endpoint.ip());
            if over(&mut table, MAX_PER_TABLE_HOST, MAX_PER_TABLE_SITE, MAX_PER_TABLE_BLOCK) {
                return false;
            }
            let mut here = self.buckets.get(bucket_idx).into_iter().flatten().map(|contact| contact.endpoint.ip());
            if over(&mut here, MAX_PER_TABLE_HOST, MAX_PER_BUCKET_SITE, MAX_PER_BUCKET_BLOCK) {
                return false;
            }
        }
        let Some(bucket) = self.buckets.get_mut(bucket_idx) else {
            return false;
        };
        if bucket.len() >= BUCKET_K
            || (dialled_in && bucket.iter().filter(|c| c.dialled_in).count() >= MAX_DIALLED_IN_PER_BUCKET)
        {
            return false;
        }

        bucket.push(Contact {
            node_id,
            routing_id,
            endpoint,
            dialled_in,
            inserted_at: now,
            last_verified: now,
            first_failure_at: None,
        });
        true
    }

    /// Records a failed attempt against `node_id` at `endpoint`. Drops after a second failure ≥ 5 min after the first,
    /// unless this family has entered offline mode (§10.2).
    pub fn record_failure(&mut self, node_id: &NodeId, endpoint: SocketAddr, now: Instant) -> bool {
        self.failed_sites_since_activity.insert(SiteGroup::of(endpoint.ip()));
        if now.saturating_duration_since(self.last_activity) >= OFFLINE_SILENCE
            && self.failed_sites_since_activity.len() >= OFFLINE_MIN_FAILED_SITES
        {
            self.offline = true;
            for bucket in &mut self.buckets {
                for c in bucket.iter_mut() {
                    c.first_failure_at = None;
                }
            }
            return false;
        }
        if self.offline {
            return false;
        }
        for bucket in &mut self.buckets {
            if let Some(pos) = bucket.iter().position(|c| c.node_id == *node_id)
                && let Some(contact) = bucket.get_mut(pos)
            {
                match contact.first_failure_at {
                    None => {
                        contact.first_failure_at = Some(now);
                        return false;
                    }
                    Some(first) if now.saturating_duration_since(first) >= RETRY_FAILURE_GAP => {
                        let gone = bucket.remove(pos);
                        self.removed.insert(HostGroup::of(gone.endpoint.ip()), (gone.node_id, now));
                        return true;
                    }
                    Some(_) => return false,
                }
            }
        }
        false
    }

    /// Removes a contact (e.g. when its `Hello` no longer announces `ROUTER` + `nat == 1`).
    pub fn remove(&mut self, node_id: &NodeId, now: Instant) -> bool {
        for bucket in &mut self.buckets {
            if let Some(pos) = bucket.iter().position(|c| c.node_id == *node_id) {
                let gone = bucket.remove(pos);
                self.removed.insert(HostGroup::of(gone.endpoint.ip()), (gone.node_id, now));
                return true;
            }
        }
        false
    }

    /// Returns up to `limit` verified contacts closest by XOR distance to `target`.
    pub fn closest(&self, target: &[u8; 16], limit: usize) -> Vec<Contact> {
        let mut all: Vec<Contact> = self.buckets.iter().flat_map(|b| b.iter().cloned()).collect();
        all.sort_by_key(|c| c.routing_id.xor_distance(target));
        all.truncate(limit);
        all
    }

    pub fn own_routing_id(&self) -> RoutingId {
        self.own_routing_id
    }

    /// The buckets up to the last one that holds a contact.
    pub fn buckets_in_use(&self) -> usize {
        self.buckets.iter().rposition(|bucket| !bucket.is_empty()).map_or(0, |last| last.saturating_add(1))
    }

    /// Contacts a dial has not proven for `age`.
    pub fn unverified_for(&self, age: Duration, now: Instant) -> Vec<Contact> {
        let stale = |contact: &&Contact| now.saturating_duration_since(contact.last_verified) >= age;
        self.buckets.iter().flatten().filter(stale).cloned().collect()
    }

    /// Re-buckets all entries under a new own `RoutingId` (oldest first), dropping any that no longer fit (§10.2).
    pub fn rebucket(&mut self, new_own_routing_id: RoutingId, now: Instant) {
        let mut old: Vec<Contact> = self.buckets.iter_mut().flat_map(|b| b.drain(..)).collect();
        old.sort_by_key(|c| c.inserted_at);
        self.own_routing_id = new_own_routing_id;
        for c in old {
            let _ = self.insert_verified(c.node_id, c.endpoint, c.dialled_in, now);
        }
    }

    pub fn all_contacts(&self) -> Vec<Contact> {
        self.buckets.iter().flat_map(|b| b.iter().cloned()).collect()
    }
}

/// Dual-stack `ed3k` Kad routing table (separate IPv4 and IPv6 families) + `kad.dat` persistence.
pub struct Ed3kRoutingTable {
    pub v4: FamilyRoutingTable,
    pub v6: FamilyRoutingTable,
}

impl Ed3kRoutingTable {
    pub fn new(own_id: NodeId, named_network_private: bool, now: Instant) -> Self {
        Self {
            v4: FamilyRoutingTable::new(RoutingId(own_id.0), named_network_private, now),
            v6: FamilyRoutingTable::new(RoutingId(own_id.0), named_network_private, now),
        }
    }

    pub fn total_contacts(&self) -> usize {
        self.v4.len().saturating_add(self.v6.len())
    }

    /// Saves verified IPv4 and IPv6 contacts atomically to `path` (`Config/ed3k/kad.dat`).
    pub fn save_kad_dat(&self, path: &Path) -> io::Result<()> {
        let mut v4_bytes = Vec::new();
        for c in self.v4.all_contacts() {
            v4_bytes.extend_from_slice(&encode_compact_node(&c.node_id.0, c.endpoint));
        }
        let mut v6_bytes = Vec::new();
        for c in self.v6.all_contacts() {
            v6_bytes.extend_from_slice(&encode_compact_node(&c.node_id.0, c.endpoint));
        }
        let mut out = Vec::with_capacity(16usize.saturating_add(v4_bytes.len()).saturating_add(v6_bytes.len()));
        out.extend_from_slice(KAD_DAT_MAGIC);
        out.extend_from_slice(&u32::try_from(v4_bytes.len()).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(&v4_bytes);
        out.extend_from_slice(&u32::try_from(v6_bytes.len()).unwrap_or(0).to_be_bytes());
        out.extend_from_slice(&v6_bytes);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("dat.tmp");
        fs::write(&tmp, &out)?;
        fs::rename(&tmp, path)
    }

    /// Loads saved IPv4/IPv6 contact pairs from `kad.dat`.
    pub fn load_kad_dat(path: &Path) -> io::Result<Vec<(NodeId, SocketAddr)>> {
        let raw = fs::read(path)?;
        if raw.get(..8) != Some(KAD_DAT_MAGIC.as_slice()) || raw.len() < 16 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid kad.dat header"));
        }
        let v4_len = usize::try_from(u32::from_be_bytes(
            raw.get(8..12)
                .and_then(|s| s.try_into().ok())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short v4 length"))?,
        ))
        .unwrap_or(0);
        let v4_end =
            12usize.checked_add(v4_len).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "overflow"))?;
        let v4_slice =
            raw.get(12..v4_end).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short v4 data"))?;
        let v6_len_end = v4_end.checked_add(4).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "overflow"))?;
        let v6_len = usize::try_from(u32::from_be_bytes(
            raw.get(v4_end..v6_len_end)
                .and_then(|s| s.try_into().ok())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short v6 length"))?,
        ))
        .unwrap_or(0);
        let v6_end =
            v6_len_end.checked_add(v6_len).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "overflow"))?;
        let v6_slice =
            raw.get(v6_len_end..v6_end).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "short v6 data"))?;

        let mut contacts = Vec::new();
        for (id, ep) in decode_compact_nodes(v4_slice, false)? {
            contacts.push((NodeId(id), ep));
        }
        for (id, ep) in decode_compact_nodes(v6_slice, true)? {
            contacts.push((NodeId(id), ep));
        }
        Ok(contacts)
    }
}

/// Whether an address is global unicast and none of those set apart for other use (§8.2 (7)).
pub fn is_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => is_global_v6(v6),
    }
}

/// Whether an address is private, loopback, link-local or unique-local (§8.2 (8)).
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unicast_link_local() || v6.is_unique_local(),
    }
}

fn is_global_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    !(is_private_ip(IpAddr::V4(v4))
        || v4.is_documentation()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 224)
}

fn is_global_v6(v6: Ipv6Addr) -> bool {
    let [a, b, ..] = v6.segments();
    // 2000::/3, without Teredo, benchmarking, ORCHID, DRIP, 6to4 and documentation.
    a & 0xE000 == 0x2000
        && !(a == 0x2001 && (b == 0 || b == 2 || (0x10..=0x3F).contains(&b) || b == 0x0DB8))
        && a != 0x2002
        && !(a == 0x3FFF && b < 0x1000)
}
