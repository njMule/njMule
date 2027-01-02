// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Kad records (`Protocol.md` §10.3, §10.7, §10.8, `extensions/alias.md`): signing and checking them, and the store of
//! a node that is responsible for targets.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;

use prost::Message;

use crate::ed3k::identity::{NodeId, NodeKey, verify_record_strict};
use crate::ed3k::kad::{TokenisedName, alias_target, keyword_target, tokenise_name};
use crate::ed3k::punch::Whereabouts;
use crate::ed3k::transport::{HostGroup, SiteGroup};
use crate::ed3k::wire::{
    Alias, FileInfo, KadKind, Peer, Query, Record, Signature, Signed, StoreResult, decode_compact_nodes,
    decode_endpoint, encode_endpoint,
};

const HOUR: u64 = 60 * 60;
pub const SOURCE_LIFETIME: u64 = 5 * HOUR;
/// Lifetime of keyword, note and alias records.
pub const SIGNED_LIFETIME: u64 = 7 * 24 * HOUR;
const CLOCK_TOLERANCE: u64 = HOUR;
const MAX_SIGNED: usize = 1024;
const MAX_NAME: usize = 255;
const ED25519: u32 = 1;
/// The scheme of an eD2K hash and size as the name of a file.
pub const ED2K_SCHEME: &str = "ed2k";
/// Relation of an alias whose name is that of the very file.
pub const SAME: u32 = 0;

const MAX_ANSWERED: usize = 100;
const MAX_ALIASES_ANSWERED: usize = 16;
const MAX_SOURCES: usize = 10_000;
const SOURCES_PER_HOST: usize = 8;
const SOURCES_PER_SITE: usize = 32;
const MAX_NOTES: usize = 64;
const NOTES_PER_HOST: usize = 4;
const NOTES_PER_SITE: usize = 8;
const MAX_FILES: usize = 100_000;
const FILES_PER_KEY: usize = 1_000;
const FILES_PER_SITE: usize = 2_000;
const MAX_CLAIMS: usize = 64;
const CLAIMS_PER_KEY: usize = 2;
const CLAIMS_PER_SITE: usize = 8;
const KEPT_PER_ENTRY: usize = 3;
// What one node holds in all; beyond it, it is busy.
const MAX_HELD: usize = 500_000;
pub const MAX_RELAYS: usize = 2;

/// Signs a record of `kind` under `target`.
pub fn sign(key: &NodeKey, kind: KadKind, target: &[u8; 16], record: &Record) -> Signed {
    let body = record.encode_to_vec();
    let sig = key.sign_record(kind_byte(kind), target, &body).to_vec();
    Signed { body, key: 0, sigs: vec![Signature { alg: ED25519, sig }] }
}

fn kind_byte(kind: KadKind) -> u8 {
    u8::try_from(kind as i32).unwrap_or(0)
}

/// Who checks a record: the clock tolerates more on a searcher's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checking {
    Storing,
    Searching,
}

/// A record that passed every check of §10.7 for `target`, signed by `key`.
pub fn checked(
    signed: &Signed,
    key: &[u8; 32],
    kind: KadKind,
    target: &[u8; 16],
    now: u64,
    checking: Checking,
) -> Option<Record> {
    let size = Signed { key: 0, ..signed.clone() }.encoded_len();
    if size > MAX_SIGNED || !is_signed(signed, key, kind, target) {
        return None;
    }
    let record = Record::decode(signed.body.as_slice()).ok()?;
    let in_time = match checking {
        Checking::Storing => {
            let most = now.saturating_add(SIGNED_LIFETIME).saturating_add(CLOCK_TOLERANCE);
            record.expires > now && record.expires <= most
        }
        Checking::Searching => record.expires > now.saturating_sub(CLOCK_TOLERANCE),
    };
    let well_formed = match (kind, &record.file, &record.note, &record.alias) {
        (KadKind::Keyword, Some(file), None, _) => is_file(file) && is_found_under(&file.name, target),
        (KadKind::Note, None, Some(note), _) => note.rating <= 5 && note.text.len() <= 512 && note.nick.len() <= 64,
        (KadKind::Alias, None, None, Some(alias)) => {
            is_alias(alias) && alias_target(&alias.scheme, &alias.id).as_ref() == Some(target)
        }
        _ => false,
    };
    (in_time && well_formed).then_some(record)
}

// Every signature of an algorithm we know verifies, and Ed25519's is there.
fn is_signed(signed: &Signed, key: &[u8; 32], kind: KadKind, target: &[u8; 16]) -> bool {
    let mut algorithms = HashSet::new();
    if !signed.sigs.iter().all(|sig| sig.alg != 0 && algorithms.insert(sig.alg)) {
        return false;
    }
    let ours = signed.sigs.iter().find(|sig| sig.alg == ED25519);
    ours.and_then(|sig| <[u8; 64]>::try_from(sig.sig.as_slice()).ok())
        .is_some_and(|sig| verify_record_strict(key, kind_byte(kind), target, &signed.body, &sig))
}

fn is_file(file: &FileInfo) -> bool {
    file.root.len() == 32
        && (1..=MAX_NAME).contains(&file.name.len())
        && matches!(file.ed2k.len(), 0 | 16)
        && [&file.artist, &file.album, &file.title].iter().all(|tag| tag.len() <= 128)
        && file.codec.len() <= 32
}

fn is_found_under(name: &str, target: &[u8; 16]) -> bool {
    tokenise_name(name).keywords.iter().any(|word| keyword_target(0, word) == *target)
}

fn is_alias(alias: &Alias) -> bool {
    alias.root.len() == 32
        && (1..=64).contains(&alias.id.len())
        && (1..=16).contains(&alias.scheme.len())
        && alias.scheme.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && alias.name.len() <= MAX_NAME
        && alias.entry.len() <= MAX_NAME
        && alias.password.len() <= 128
}

/// The name of an eD2K file in the `ed2k` scheme: its hash, then its size.
pub fn ed2k_id(hash: &[u8; 16], size: u64) -> Vec<u8> {
    let mut id = hash.to_vec();
    id.extend_from_slice(&size.to_be_bytes());
    id
}

/// A source as a searcher reads it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Source {
    pub id: NodeId,
    pub at: Whereabouts,
}

/// The source a `Peer` names, if its form is right and its addresses pass `acceptable` (§10.3).
pub fn source(peer: &Peer, acceptable: &dyn Fn(SocketAddr) -> bool) -> Option<Source> {
    let id = NodeId(peer.id.as_slice().try_into().ok()?);
    let mut endpoints = Vec::new();
    for (bytes, length) in [(&peer.ep6, 18), (&peer.ep4, 6)] {
        if !bytes.is_empty() {
            let endpoint = decode_endpoint(bytes).filter(|at| bytes.len() == length && acceptable(*at))?;
            endpoints.push(endpoint);
        }
    }
    let mut relays = Vec::new();
    for (bytes, ipv6) in [(&peer.relays6, true), (&peer.relays4, false)] {
        let listed = decode_compact_nodes(bytes, ipv6).ok()?;
        if listed.len() > MAX_RELAYS || !listed.iter().all(|(_, at)| acceptable(*at)) {
            return None;
        }
        relays.extend(listed.into_iter().map(|(id, at)| (NodeId(id), at)));
    }
    (!endpoints.is_empty() || !relays.is_empty()).then_some(Source { id, at: Whereabouts { endpoints, relays } })
}

// A signed record as it is kept, with where its last store came from.
struct Kept {
    key: [u8; 32],
    signed: Signed,
    expires: u64,
    host: HostGroup,
    site: SiteGroup,
}

struct HeldSource {
    peer: Peer,
    name: String,
    expires: u64,
    host: HostGroup,
    site: SiteGroup,
}

struct HeldFile {
    info: FileInfo,
    words: TokenisedName,
    kept: Vec<Kept>,
}

// What an alias claims: two records of the same claim back each other.
type Claim = (Vec<u8>, u32, String, String);

#[derive(Default)]
struct HeldClaim {
    kept: Vec<Kept>,
    sites: HashMap<SiteGroup, u64>,
}

/// Where a `Store` came from.
#[derive(Debug, Clone, Copy)]
pub struct From {
    pub id: NodeId,
    pub key: [u8; 32],
    pub address: SocketAddr,
}

/// The records of the targets a node is responsible for.
pub struct RecordStore {
    // Orders pages and keeps places in a way no publisher can foresee.
    secret: [u8; 32],
    sources: HashMap<[u8; 16], HashMap<NodeId, HeldSource>>,
    notes: HashMap<[u8; 16], Vec<Kept>>,
    files: HashMap<[u8; 16], HashMap<Vec<u8>, HeldFile>>,
    aliases: HashMap<[u8; 16], HashMap<Claim, HeldClaim>>,
    full: HashMap<([u8; 16], i32), u64>,
}

/// One page of what a search found.
#[derive(Default)]
pub struct Page {
    pub sources: Vec<(Peer, String)>,
    pub signed: Vec<(Signed, [u8; 32])>,
    pub sites: Vec<u32>,
    pub more: bool,
}

impl RecordStore {
    pub fn new(secret: [u8; 32]) -> Self {
        Self {
            secret,
            sources: HashMap::new(),
            notes: HashMap::new(),
            files: HashMap::new(),
            aliases: HashMap::new(),
            full: HashMap::new(),
        }
    }

    /// The kinds whose records are held here.
    pub fn holds(kind: KadKind) -> bool {
        matches!(kind, KadKind::Source | KadKind::Keyword | KadKind::Note | KadKind::Alias)
    }

    /// How full a keyword's target is, in percent, and whether it was full within a lifetime.
    pub fn load(&self, kind: KadKind, target: &[u8; 16], now: u64) -> (u32, bool) {
        let files = self.files.get(target).map_or(0, HashMap::len);
        let percent = files.saturating_mul(100).checked_div(MAX_FILES).unwrap_or(0);
        let lifetime = if kind == KadKind::Source { SOURCE_LIFETIME } else { SIGNED_LIFETIME };
        let spill = self.full.get(&(*target, kind as i32)).is_some_and(|at| now.saturating_sub(*at) < lifetime);
        (if kind == KadKind::Keyword { u32::try_from(percent).unwrap_or(100) } else { 0 }, spill)
    }

    fn is_busy(&self) -> bool {
        let signed = self.files.values().map(HashMap::len).fold(0usize, usize::saturating_add);
        let sources = self.sources.values().map(HashMap::len).fold(0usize, usize::saturating_add);
        signed.saturating_add(sources) >= MAX_HELD
    }

    fn told(&mut self, result: StoreResult, kind: KadKind, target: &[u8; 16], now: u64) -> StoreResult {
        if result == StoreResult::Full {
            self.full.insert((*target, kind as i32), now);
        }
        result
    }

    /// Takes a source record: its node and the endpoint of this family are those of the connection.
    pub fn store_source(
        &mut self,
        target: &[u8; 16],
        peer: &Peer,
        name: Option<&str>,
        from: &From,
        acceptable: &dyn Fn(SocketAddr) -> bool,
        now: u64,
    ) -> StoreResult {
        let mut peer = peer.clone();
        let observed = encode_endpoint(from.address);
        if !peer.id.is_empty() || !acceptable(from.address) {
            return StoreResult::Rejected;
        }
        if from.address.is_ipv6() {
            peer.ep6 = observed
        } else {
            peer.ep4 = observed
        }
        peer.id = from.id.0.to_vec();
        if source(&peer, acceptable).is_none() {
            return StoreResult::Rejected;
        }
        let (host, site) = (HostGroup::of(from.address.ip()), SiteGroup::of(from.address.ip()));
        let busy = self.is_busy();
        let held = self.sources.entry(*target).or_default();
        held.retain(|_, source| source.expires > now);
        let known = held.get(&from.id).map(|source| (source.host, source.name.clone()));
        if known.as_ref().is_none_or(|(known, _)| *known != host) {
            let same = |near: &dyn Fn(&HeldSource) -> bool| held.values().filter(|source| near(source)).count();
            if same(&|source| source.host == host) >= SOURCES_PER_HOST
                || same(&|source| source.site == site) >= SOURCES_PER_SITE
            {
                return StoreResult::Rejected;
            }
        }
        if known.is_none() && (held.len() >= MAX_SOURCES || busy) {
            let result = if busy { StoreResult::Busy } else { StoreResult::Full };
            return self.told(result, KadKind::Source, target, now);
        }
        let name = name.map(str::to_owned).unwrap_or_else(|| known.map(|(_, name)| name).unwrap_or_default());
        let expires = now.saturating_add(SOURCE_LIFETIME);
        held.insert(from.id, HeldSource { peer, name, expires, host, site });
        StoreResult::Stored
    }

    /// Takes a signed record; `signer` is the key of the records when it is not the connection's.
    pub fn store_signed(
        &mut self,
        kind: KadKind,
        target: &[u8; 16],
        signed: &Signed,
        signer: Option<[u8; 32]>,
        from: &From,
        now: u64,
    ) -> StoreResult {
        let key = signer.unwrap_or(from.key);
        let Some(record) = checked(signed, &key, kind, target, now, Checking::Storing) else {
            return StoreResult::Rejected;
        };
        if self.is_busy() {
            return StoreResult::Busy;
        }
        let ip = from.address.ip();
        let new = Kept {
            key,
            signed: Signed { key: 0, ..signed.clone() },
            expires: record.expires,
            host: HostGroup::of(ip),
            site: SiteGroup::of(ip),
        };
        let result = match (record.file, record.alias) {
            (Some(file), _) if kind == KadKind::Keyword => self.store_file(target, file, new, now),
            (_, Some(alias)) if kind == KadKind::Alias => self.store_alias(target, alias, new, now),
            _ => self.store_note(target, new, now),
        };
        self.told(result, kind, target, now)
    }

    fn store_note(&mut self, target: &[u8; 16], new: Kept, now: u64) -> StoreResult {
        let notes = self.notes.entry(*target).or_default();
        notes.retain(|note| note.expires > now);
        if let Some(known) = notes.iter_mut().find(|note| note.key == new.key) {
            if known.expires >= new.expires {
                return StoreResult::Older;
            }
            *known = new;
            return StoreResult::Stored;
        }
        if notes.iter().filter(|note| note.host == new.host).count() >= NOTES_PER_HOST
            || notes.iter().filter(|note| note.site == new.site).count() >= NOTES_PER_SITE
        {
            return StoreResult::Rejected;
        }
        if notes.len() >= MAX_NOTES {
            return StoreResult::Full;
        }
        notes.push(new);
        StoreResult::Stored
    }

    fn store_file(&mut self, target: &[u8; 16], info: FileInfo, new: Kept, now: u64) -> StoreResult {
        let secret = self.secret;
        let files = self.files.entry(*target).or_default();
        files.retain(|_, file| {
            file.kept.retain(|record| record.expires > now);
            !file.kept.is_empty()
        });
        let root = info.root.clone();
        let of_key = files.values().filter(|file| file.kept.iter().any(|record| record.key == new.key)).count();
        let of_site = files.values().filter(|file| file.kept.iter().any(|record| record.site == new.site)).count();
        let held = files.len();
        match files.get_mut(&root) {
            Some(file) => {
                if is_older(&file.kept, &new) {
                    return StoreResult::Older;
                }
                let known_key = file.kept.iter().any(|record| record.key == new.key);
                let known_site = file.kept.iter().any(|record| record.site == new.site);
                if (!known_key && of_key >= FILES_PER_KEY) || (!known_site && of_site >= FILES_PER_SITE) {
                    return StoreResult::Rejected;
                }
                place(&mut file.kept, new, &secret, target, &root, now);
                StoreResult::Stored
            }
            None if of_key >= FILES_PER_KEY || of_site >= FILES_PER_SITE => StoreResult::Rejected,
            None if held >= MAX_FILES => StoreResult::Full,
            None => {
                let words = tokenise_name(&info.name);
                files.insert(root, HeldFile { info, words, kept: vec![new] });
                StoreResult::Stored
            }
        }
    }

    fn store_alias(&mut self, target: &[u8; 16], alias: Alias, new: Kept, now: u64) -> StoreResult {
        let secret = self.secret;
        let claims = self.aliases.entry(*target).or_default();
        claims.retain(|_, claim| {
            claim.kept.retain(|record| record.expires > now);
            claim.sites.retain(|_, until| *until > now);
            !claim.kept.is_empty()
        });
        let claim: Claim = (alias.root, alias.rel, alias.entry, alias.password);
        if claims.get(&claim).is_some_and(|held| is_older(&held.kept, &new)) {
            return StoreResult::Older;
        }
        let others = |same: &dyn Fn(&Kept) -> bool| {
            claims.iter().filter(|(other, held)| **other != claim && held.kept.iter().any(same)).count()
        };
        if others(&|record| record.key == new.key) >= CLAIMS_PER_KEY
            || others(&|record| record.site == new.site) >= CLAIMS_PER_SITE
        {
            return StoreResult::Rejected;
        }
        if !claims.contains_key(&claim) && claims.len() >= MAX_CLAIMS {
            return StoreResult::Full;
        }
        let entry = blake3::hash(&claim.0).as_bytes().to_vec();
        let held = claims.entry(claim).or_default();
        held.sites.insert(new.site, new.expires);
        place(&mut held.kept, new, &secret, target, &entry, now);
        StoreResult::Stored
    }

    /// One page of the records of `kind` under `target` that match `query`.
    pub fn search(&self, kind: KadKind, target: &[u8; 16], query: &Query, now: u64) -> Page {
        let skip = usize::try_from(query.offset).unwrap_or(usize::MAX);
        let mut page = Page::default();
        match kind {
            KadKind::Source => {
                let mut found: Vec<&HeldSource> = self
                    .sources
                    .get(target)
                    .into_iter()
                    .flat_map(HashMap::values)
                    .filter(|s| s.expires > now)
                    .collect();
                found.sort_by_key(|source| self.rank("ed3k v1 page", &[&source.peer.id]));
                page.more = found.len() > skip.saturating_add(MAX_ANSWERED);
                let shown = found.into_iter().skip(skip).take(MAX_ANSWERED);
                page.sources = shown.map(|source| (source.peer.clone(), source.name.clone())).collect();
            }
            KadKind::Keyword => {
                let files = self.files.get(target).into_iter().flat_map(HashMap::values);
                let mut found: Vec<&Kept> = files
                    .filter(|file| matches(query, &file.info, &file.words))
                    .flat_map(|file| &file.kept)
                    .filter(|record| record.expires > now)
                    .collect();
                found.sort_by_key(|record| self.rank("ed3k v1 page", &[&record.signed.body, &record.key]));
                page.more = found.len() > skip.saturating_add(MAX_ANSWERED);
                let shown = found.into_iter().skip(skip).take(MAX_ANSWERED);
                page.signed = shown.map(|record| (record.signed.clone(), record.key)).collect();
            }
            KadKind::Alias => {
                let mut found: Vec<&HeldClaim> =
                    self.aliases.get(target).into_iter().flat_map(HashMap::values).collect();
                found.sort_by_key(|claim| std::cmp::Reverse(claim.sites.len()));
                page.more = found.len() > skip.saturating_add(MAX_ALIASES_ANSWERED);
                for claim in found.into_iter().skip(skip).take(MAX_ALIASES_ANSWERED) {
                    let shown = claim.kept.iter().filter(|record| record.expires > now);
                    if let Some(record) = shown.min_by_key(|record| self.rank("ed3k v1 page", &[&record.key])) {
                        page.signed.push((record.signed.clone(), record.key));
                        page.sites.push(u32::try_from(claim.sites.len().min(255)).unwrap_or(255));
                    }
                }
            }
            _ => {
                let mut found: Vec<&Kept> =
                    self.notes.get(target).into_iter().flatten().filter(|note| note.expires > now).collect();
                found.sort_by_key(|note| self.rank("ed3k v1 page", &[&note.key]));
                page.more = found.len() > skip.saturating_add(MAX_ANSWERED);
                let shown = found.into_iter().skip(skip).take(MAX_ANSWERED);
                page.signed = shown.map(|note| (note.signed.clone(), note.key)).collect();
            }
        }
        page
    }

    fn rank(&self, context: &str, of: &[&[u8]]) -> [u8; 32] {
        rank(context, &self.secret, of)
    }
}

fn rank(context: &str, secret: &[u8; 32], of: &[&[u8]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(context);
    hasher.update(secret);
    for part in of {
        hasher.update(part);
    }
    *hasher.finalize().as_bytes()
}

fn is_older(kept: &[Kept], new: &Kept) -> bool {
    kept.iter().any(|record| record.key == new.key && record.expires >= new.expires)
}

// The few places of an entry go to different publishers and sites, chosen by a rank of the site nobody can foresee:
// storing often, or with a short life, wins no place (§10.8).
fn place(kept: &mut Vec<Kept>, new: Kept, secret: &[u8; 32], target: &[u8; 16], entry: &[u8], now: u64) {
    let left = |expires: u64| expires.saturating_sub(now);
    let lives_long_enough = |victim: &Kept| left(new.expires) >= left(victim.expires).min(SIGNED_LIFETIME / 2);
    if let Some(mine) = kept.iter_mut().find(|record| record.key == new.key) {
        *mine = new;
        return;
    }
    if let Some(near) = kept.iter_mut().find(|record| record.site == new.site) {
        if lives_long_enough(near) {
            *near = new;
        }
        return;
    }
    if kept.len() < KEPT_PER_ENTRY {
        kept.push(new);
        return;
    }
    let rank_of = |site: &SiteGroup| {
        let site: &[u8] = match site {
            SiteGroup::V4(site) => site,
            SiteGroup::V6Prefix48(site) => site,
        };
        rank("ed3k v1 keep", secret, &[target, entry, site])
    };
    if let Some(worst) = kept.iter_mut().max_by_key(|record| rank_of(&record.site))
        && rank_of(&new.site) < rank_of(&worst.site)
        && lives_long_enough(worst)
    {
        *worst = new;
    }
}

/// Whether a file answers a keyword search (§10.3); `words` are those of its name.
pub fn matches(query: &Query, file: &FileInfo, words: &TokenisedName) -> bool {
    let has = |word: &String| words.words.contains(word);
    let extension = words.extension.as_deref().unwrap_or_default();
    let any_extension = query.ext.is_empty() && query.exts.is_empty();
    let codec = tokenised(&file.codec);
    query.all.iter().all(has)
        && !query.none.iter().any(has)
        && file.size >= query.min_size
        && (query.max_size == 0 || file.size <= query.max_size)
        && file.sources >= query.min_sources
        && file.duration >= query.min_duration
        && file.bitrate >= query.min_bitrate
        && (query.codec.is_empty() || codec == query.codec)
        && (any_extension
            || (!extension.is_empty() && (extension == query.ext || query.exts.iter().any(|ext| ext == extension))))
}

fn tokenised(text: &str) -> String {
    tokenise_name(text).words.concat()
}
