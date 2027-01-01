// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Optional behavioural peer scoring (`ClientAnalyzer`), persisted atomically in
//! `clientanalyzer.met` alongside `clients.met`.
//!
//! Off by default (`upload.clientAnalyzer`). When disabled, queue scoring always returns `1.0`
//! and connected-only slot restrictions never apply. Permanent records are updated only for peers
//! whose identity is trusted (passed secure identification or does not support it); untrusted
//! peers accumulate events in a per-session temporary record that is merged upon verification or
//! discarded when the connection closes.

use std::collections::HashMap;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use crate::files::hash::ed2k;
use crate::persist::atomic_files;

/// Persisted behavioural database file name in the configuration folder.
pub const FILE_NAME: &str = "clientanalyzer.met";
/// Lower bound of the behavioural queue multiplier.
pub const SCORE_MIN: f64 = 0.01;
/// Upper bound of the behavioural queue multiplier.
pub const SCORE_MAX: f64 = 10.0;
/// Neutral behavioural multiplier.
pub const SCORE_NEUTRAL: f64 = 1.0;
/// Unseen records expire after 150 days.
pub const RETENTION_SECS: u64 = 150 * 24 * 3600;
/// Proven corrupt-data senders remain remembered for 60 days.
pub const CORRUPT_SENDER_TTL_SECS: u64 = 60 * 24 * 3600;
/// Minimum hold time before a behavioural flag can be cleared (2 hours).
pub const FLAG_HOLD_SECS: u64 = 2 * 3600;
/// Expected re-ask interval for well-behaved clients (29 minutes).
pub const EXPECTED_REASK_SECS: u64 = 29 * 60;
/// Tolerance margin below [`EXPECTED_REASK_SECS`] before fast-reask penalties apply (5 minutes).
pub const REASK_MARGIN_SECS: u64 = 5 * 60;
/// Consecutive empty/failed upload sessions above which a peer gets slots only while connected.
pub const FAILED_UPLOAD_CONNECTED_ONLY: u32 = 3;
/// Chunk unit (80% of an eD2K part) for transfer-balance scoring and record retention.
pub const CHUNK_UNIT: u64 = (ed2k::PARTSIZE * 4) / 5;

const MAGIC: &[u8; 4] = b"NJCA";
const VERSION: u8 = 1;
const MAX_RECORDS: usize = 200_000;
const MAX_CORRUPT_SENDERS: usize = 50_000;

/// Bitflag: complete source requesting the same file or claiming all parts on an upload request.
pub const FLAG_FILE_FAKER: u8 = 0x01;
/// Bitflag: answered UDP file-not-found for a file it requests from us after reporting parts.
pub const FLAG_UDP_FNF_FAKER: u8 = 0x02;

/// Machine-readable behavioural reasons contributing to a peer's score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnalyzerReason {
    FastReask,
    XsSpam,
    XsExploit,
    FileFaker,
    UdpFnfFaker,
    FailedDownloads,
    FailedUploads,
    ChatSpam,
    CorruptSender,
    PositiveRatio,
}

impl AnalyzerReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::FastReask => "fast_reask",
            Self::XsSpam => "xs_spam",
            Self::XsExploit => "xs_exploit",
            Self::FileFaker => "file_faker",
            Self::UdpFnfFaker => "udp_fnf_faker",
            Self::FailedDownloads => "failed_downloads",
            Self::FailedUploads => "failed_uploads",
            Self::ChatSpam => "chat_spam",
            Self::CorruptSender => "corrupt_sender",
            Self::PositiveRatio => "positive_ratio",
        }
    }
}

/// Snapshot of a peer's behavioural score for API and UI display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzerSummary {
    /// Score multiplied by 1000 (for example `1000` = `1.00`, `450` = `0.45`).
    pub score_milli: u32,
    pub reasons: Vec<AnalyzerReason>,
}

/// Accumulated behavioural counters for a single peer user hash.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnalyzerRecord {
    pub first_seen: u64,
    pub last_seen: u64,
    pub uploaded_weighted: u64,
    pub downloaded_weighted: u64,
    pub reask_count: u32,
    pub reask_interval_sum_secs: u64,
    pub fast_xs_requests: u32,
    pub xs_requests_sent: u32,
    pub xs_answers_received: u32,
    pub failed_download_sessions: u32,
    pub failed_upload_sessions: u32,
    pub chat_spam_count: u32,
    pub flags: u8,
    pub flag_set_at: u64,
}

impl AnalyzerRecord {
    pub fn new(now_unix: u64) -> Self {
        Self { first_seen: now_unix, last_seen: now_unix, ..Self::default() }
    }

    /// Computes the behavioural queue multiplier clamped to `[SCORE_MIN, SCORE_MAX]`.
    pub fn score(&self, has_needed_parts: bool) -> f64 {
        let mut factor = SCORE_NEUTRAL;

        if self.chat_spam_count > 0 {
            factor -= 0.025 * f64::from(self.chat_spam_count);
        }
        if self.fast_xs_requests > 3 {
            factor -= 0.025 * f64::from(self.fast_xs_requests);
        }
        if self.is_xs_exploiter() {
            factor -= 0.5;
        }
        if self.is_fast_reasker() {
            factor -= 0.025 * f64::from(self.reask_count);
        }
        if self.has_flag(FLAG_FILE_FAKER) {
            factor -= 0.5;
        }
        if self.has_flag(FLAG_UDP_FNF_FAKER) {
            factor -= 0.5;
        }
        if self.failed_download_sessions > 2 {
            factor -= 0.1 * f64::from(self.failed_download_sessions);
        }

        if has_needed_parts && (self.downloaded_weighted > 0 || self.uploaded_weighted > 0) {
            let chunks_got = self.downloaded_weighted.checked_div(CHUNK_UNIT).unwrap_or(0);
            let chunks_sent = self.uploaded_weighted.checked_div(CHUNK_UNIT).unwrap_or(0);
            let balance = if chunks_got >= chunks_sent {
                (chunks_got.saturating_sub(chunks_sent) as f64) * 0.1
            } else {
                let raw_deficit = -((chunks_sent.saturating_sub(chunks_got) as f64) * 0.1);
                // Cap net deficit penalty at -(1 - got/sent) using weighted bytes.
                let ratio = if self.uploaded_weighted > 0 {
                    (self.downloaded_weighted as f64 / self.uploaded_weighted as f64).min(1.0)
                } else {
                    1.0
                };
                let max_penalty = -(1.0 - ratio);
                raw_deficit.max(max_penalty)
            };
            factor += balance;
        }

        factor.clamp(SCORE_MIN, SCORE_MAX)
    }

    pub fn has_flag(&self, flag: u8) -> bool {
        (self.flags & flag) != 0
    }

    pub fn set_flag(&mut self, flag: u8, now_unix: u64) {
        self.flags |= flag;
        self.flag_set_at = now_unix.max(self.flag_set_at);
        self.last_seen = now_unix.max(self.last_seen);
    }

    /// Clears `flag` only if at least [`FLAG_HOLD_SECS`] elapsed since the last flag hit.
    pub fn clear_flag(&mut self, flag: u8, now_unix: u64) -> bool {
        if !self.has_flag(flag) || now_unix.saturating_sub(self.flag_set_at) < FLAG_HOLD_SECS {
            return false;
        }
        self.flags &= !flag;
        true
    }

    pub fn is_fast_reasker(&self) -> bool {
        if self.reask_count <= 2 {
            return false;
        }
        let avg = self.reask_interval_sum_secs.checked_div(u64::from(self.reask_count)).unwrap_or(EXPECTED_REASK_SECS);
        avg.saturating_add(REASK_MARGIN_SECS) < EXPECTED_REASK_SECS
    }

    pub fn is_xs_exploiter(&self) -> bool {
        self.xs_requests_sent > 10 && self.xs_requests_sent > self.xs_answers_received.saturating_mul(3)
    }

    pub fn requires_connected_slot(&self) -> bool {
        self.failed_upload_sessions > FAILED_UPLOAD_CONNECTED_ONLY
    }

    /// Whether the record carries any non-neutral signal worth keeping on disk.
    pub fn is_worth_keeping(&self) -> bool {
        self.flags != 0
            || self.chat_spam_count > 0
            || self.fast_xs_requests > 0
            || self.xs_requests_sent > 0
            || self.reask_count > 0
            || self.failed_download_sessions > 0
            || self.failed_upload_sessions > 0
            || self.uploaded_weighted >= CHUNK_UNIT
            || self.downloaded_weighted >= CHUNK_UNIT
    }

    /// Human-explainable reasons active on this record.
    pub fn reasons(&self, is_corrupt: bool) -> Vec<AnalyzerReason> {
        let mut out = Vec::new();
        if is_corrupt {
            out.push(AnalyzerReason::CorruptSender);
        }
        if self.is_fast_reasker() {
            out.push(AnalyzerReason::FastReask);
        }
        if self.fast_xs_requests > 3 {
            out.push(AnalyzerReason::XsSpam);
        }
        if self.is_xs_exploiter() {
            out.push(AnalyzerReason::XsExploit);
        }
        if self.has_flag(FLAG_FILE_FAKER) {
            out.push(AnalyzerReason::FileFaker);
        }
        if self.has_flag(FLAG_UDP_FNF_FAKER) {
            out.push(AnalyzerReason::UdpFnfFaker);
        }
        if self.failed_download_sessions > 2 {
            out.push(AnalyzerReason::FailedDownloads);
        }
        if self.requires_connected_slot() {
            out.push(AnalyzerReason::FailedUploads);
        }
        if self.chat_spam_count > 0 {
            out.push(AnalyzerReason::ChatSpam);
        }
        if self.downloaded_weighted >= CHUNK_UNIT && self.downloaded_weighted > self.uploaded_weighted {
            out.push(AnalyzerReason::PositiveRatio);
        }
        out
    }

    /// Merges a temporary session record into this persistent record after SUI verification.
    pub fn merge_from(&mut self, other: &Self, now_unix: u64) {
        if self.first_seen == 0 {
            self.first_seen = other.first_seen;
        } else if other.first_seen > 0 {
            self.first_seen = self.first_seen.min(other.first_seen);
        }
        self.last_seen = self.last_seen.max(other.last_seen).max(now_unix);
        self.uploaded_weighted = self.uploaded_weighted.saturating_add(other.uploaded_weighted);
        self.downloaded_weighted = self.downloaded_weighted.saturating_add(other.downloaded_weighted);
        self.reask_count = self.reask_count.saturating_add(other.reask_count);
        self.reask_interval_sum_secs = self.reask_interval_sum_secs.saturating_add(other.reask_interval_sum_secs);
        self.fast_xs_requests = self.fast_xs_requests.saturating_add(other.fast_xs_requests);
        self.xs_requests_sent = self.xs_requests_sent.saturating_add(other.xs_requests_sent);
        self.xs_answers_received = self.xs_answers_received.saturating_add(other.xs_answers_received);
        self.failed_download_sessions = self.failed_download_sessions.saturating_add(other.failed_download_sessions);
        self.failed_upload_sessions = self.failed_upload_sessions.saturating_add(other.failed_upload_sessions);
        self.chat_spam_count = self.chat_spam_count.saturating_add(other.chat_spam_count);
        if other.flags != 0 {
            self.flags |= other.flags;
            self.flag_set_at = self.flag_set_at.max(other.flag_set_at);
        }
    }
}

/// What a client we download from has for us.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceStanding {
    /// Whether it has a part that a running download needs.
    pub needed: bool,
    /// The downloads it told it has whole.
    pub complete: Vec<[u8; 16]>,
}

/// The clients we download from, by their user hash.
pub type SourceStandings = HashMap<[u8; 16], SourceStanding>;

/// Behavioural client analyzer with SUI-gated persistent storage and atomic persistence.
pub struct ClientAnalyzer {
    file: Option<PathBuf>,
    enabled: bool,
    records: HashMap<[u8; 16], AnalyzerRecord>,
    temp_sessions: HashMap<[u8; 16], AnalyzerRecord>,
    corrupt_senders: HashMap<[u8; 16], u64>,
    dirty: bool,
}

impl Default for ClientAnalyzer {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl ClientAnalyzer {
    /// Creates an in-memory analyzer disabled by default (used in unit tests and defaults).
    pub fn in_memory() -> Self {
        Self {
            file: None,
            enabled: false,
            records: HashMap::new(),
            temp_sessions: HashMap::new(),
            corrupt_senders: HashMap::new(),
            dirty: false,
        }
    }

    /// Loads `clientanalyzer.met` from `config_dir`, pruning expired records and corrupt-sender bans.
    pub fn load(config_dir: &Path, enabled: bool, now_unix: u64) -> Self {
        let file = config_dir.join(FILE_NAME);
        let mut analyzer = atomic_files::read(&file, |bytes| {
            Self::decode(bytes, now_unix)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid clientanalyzer.met"))
        })
        .unwrap_or_else(|_| Self::in_memory());
        analyzer.file = Some(file);
        analyzer.enabled = enabled;
        analyzer.dirty = false;
        analyzer
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    pub fn corrupt_sender_count(&self) -> usize {
        self.corrupt_senders.len()
    }

    pub fn get(&self, user_hash: &[u8; 16]) -> Option<&AnalyzerRecord> {
        self.records.get(user_hash)
    }

    /// Seeds a fresh permanent record from existing credits totals when no record exists yet.
    pub fn seed_from_credits(&mut self, user_hash: [u8; 16], uploaded: u64, downloaded: u64, now_unix: u64) {
        if self.records.contains_key(&user_hash) || (uploaded < CHUNK_UNIT && downloaded < CHUNK_UNIT) {
            return;
        }
        let mut rec = AnalyzerRecord::new(now_unix);
        rec.uploaded_weighted = uploaded;
        rec.downloaded_weighted = downloaded;
        self.records.insert(user_hash, rec);
        self.dirty = true;
    }

    /// Queue score multiplier applied alongside the credit ratio; always `1.0` when disabled or untrusted.
    pub fn score_factor(&self, user_hash: &[u8; 16], trusted: bool, has_needed_parts: bool) -> f64 {
        if !self.enabled || !trusted {
            return SCORE_NEUTRAL;
        }
        self.records.get(user_hash).map_or(SCORE_NEUTRAL, |rec| rec.score(has_needed_parts))
    }

    /// Whether a peer's consecutive failed upload sessions restrict it to connected-only slots.
    pub fn requires_connected_slot(&self, user_hash: &[u8; 16], trusted: bool) -> bool {
        self.enabled && trusted && self.records.get(user_hash).is_some_and(AnalyzerRecord::requires_connected_slot)
    }

    /// Returns true if `user_hash` is remembered as a proven corrupt-data sender within the 60-day TTL.
    pub fn is_corrupt_sender(&self, user_hash: &[u8; 16], now_unix: u64) -> bool {
        self.corrupt_senders.get(user_hash).is_some_and(|&at| now_unix.saturating_sub(at) < CORRUPT_SENDER_TTL_SECS)
    }

    /// Summary for API/UI display when enabled and a record or corrupt-sender mark exists.
    pub fn summary(&self, user_hash: &[u8; 16], has_needed_parts: bool, now_unix: u64) -> Option<AnalyzerSummary> {
        if !self.enabled {
            return None;
        }
        let corrupt = self.is_corrupt_sender(user_hash, now_unix);
        let rec = self.records.get(user_hash);
        if rec.is_none() && !corrupt {
            return None;
        }
        let score = if corrupt { SCORE_MIN } else { rec.map_or(SCORE_NEUTRAL, |r| r.score(has_needed_parts)) };
        let reasons = match rec {
            Some(r) => r.reasons(corrupt),
            None => vec![AnalyzerReason::CorruptSender],
        };
        let score_milli = to_milli(score);
        if score_milli == 1000 && reasons.is_empty() {
            return None;
        }
        Some(AnalyzerSummary { score_milli, reasons })
    }

    /// Merges any temporary unverified session events into the persistent record once SUI succeeds.
    pub fn merge_verified(&mut self, user_hash: [u8; 16], now_unix: u64) {
        if let Some(temp) = self.temp_sessions.remove(&user_hash) {
            let entry = self.records.entry(user_hash).or_insert_with(|| AnalyzerRecord::new(now_unix));
            entry.merge_from(&temp, now_unix);
            self.dirty = true;
        }
    }

    /// Drops an unverified temporary session record on disconnect.
    pub fn discard_session(&mut self, user_hash: &[u8; 16]) {
        self.temp_sessions.remove(user_hash);
    }

    fn record_mut(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) -> &mut AnalyzerRecord {
        if trusted {
            self.dirty = true;
            let entry = self.records.entry(user_hash).or_insert_with(|| AnalyzerRecord::new(now_unix));
            entry.last_seen = now_unix.max(entry.last_seen);
            entry
        } else {
            let entry = self.temp_sessions.entry(user_hash).or_insert_with(|| AnalyzerRecord::new(now_unix));
            entry.last_seen = now_unix.max(entry.last_seen);
            entry
        }
    }

    pub fn record_reask(&mut self, user_hash: [u8; 16], trusted: bool, interval_secs: u64, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.reask_count = rec.reask_count.saturating_add(1);
        rec.reask_interval_sum_secs = rec.reask_interval_sum_secs.saturating_add(interval_secs);
    }

    pub fn record_fast_xs(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.fast_xs_requests = rec.fast_xs_requests.saturating_add(1);
    }

    pub fn record_xs_request_sent(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.xs_requests_sent = rec.xs_requests_sent.saturating_add(1);
    }

    pub fn record_xs_answer_received(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.xs_answers_received = rec.xs_answers_received.saturating_add(1);
    }

    pub fn record_file_faker(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.set_flag(FLAG_FILE_FAKER, now_unix);
    }

    /// The client asked for a file it does not pretend to have: an old claim of its is forgiven after a while.
    pub fn record_honest_request(&mut self, user_hash: &[u8; 16], now_unix: u64) {
        if let Some(rec) = self.records.get_mut(user_hash) {
            self.dirty |= rec.clear_flag(FLAG_FILE_FAKER, now_unix);
        }
    }

    pub fn record_udp_fnf_faker(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.set_flag(FLAG_UDP_FNF_FAKER, now_unix);
    }

    pub fn record_failed_download(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.failed_download_sessions = rec.failed_download_sessions.saturating_add(1);
    }

    /// Records downloaded bytes with optional full-file (1.5x) and rare-file (+1.0x) weights,
    /// resetting consecutive failed download sessions.
    pub fn record_download_bytes(
        &mut self,
        user_hash: [u8; 16],
        trusted: bool,
        bytes: u64,
        full_file: bool,
        rare_file: bool,
        now_unix: u64,
    ) {
        if bytes == 0 {
            return;
        }
        let weighted = weight_download(bytes, full_file, rare_file);
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.downloaded_weighted = rec.downloaded_weighted.saturating_add(weighted);
        rec.failed_download_sessions = 0;
    }

    pub fn record_failed_upload(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.failed_upload_sessions = rec.failed_upload_sessions.saturating_add(1);
    }

    /// Records uploaded bytes (1.5x weight for partial-file uploads) and clears consecutive failed uploads.
    pub fn record_upload_bytes(
        &mut self,
        user_hash: [u8; 16],
        trusted: bool,
        bytes: u64,
        part_file: bool,
        now_unix: u64,
    ) {
        if bytes == 0 {
            return;
        }
        let weighted = if part_file { bytes.saturating_add(bytes / 2) } else { bytes };
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.uploaded_weighted = rec.uploaded_weighted.saturating_add(weighted);
        rec.failed_upload_sessions = 0;
    }

    pub fn record_chat_spam(&mut self, user_hash: [u8; 16], trusted: bool, now_unix: u64) {
        let rec = self.record_mut(user_hash, trusted, now_unix);
        rec.chat_spam_count = rec.chat_spam_count.saturating_add(1);
    }

    /// Records a peer with proven identity that sent AICH-verified corrupt data (kept 60 days).
    pub fn record_corrupt_sender(&mut self, user_hash: [u8; 16], now_unix: u64) {
        self.corrupt_senders.insert(user_hash, now_unix);
        self.dirty = true;
    }

    /// Drops records unseen for 150 days, neutral records with nothing worth keeping, and expired corrupt senders.
    pub fn prune(&mut self, now_unix: u64) -> usize {
        let before = self.records.len().saturating_add(self.corrupt_senders.len());
        self.records
            .retain(|_, rec| now_unix.saturating_sub(rec.last_seen) < RETENTION_SECS && rec.is_worth_keeping());
        self.corrupt_senders.retain(|_, &mut at| now_unix.saturating_sub(at) < CORRUPT_SENDER_TTL_SECS);
        let removed = before.saturating_sub(self.records.len().saturating_add(self.corrupt_senders.len()));
        if removed > 0 {
            self.dirty = true;
        }
        removed
    }

    /// Atomically persists the database to disk if dirty and backed by a file path.
    pub fn save(&mut self, now_unix: u64) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let Some(path) = self.file.clone() else {
            return Ok(());
        };
        self.prune(now_unix);
        let encoded = self.encode();
        atomic_files::write(&path, &encoded)?;
        self.dirty = false;
        Ok(())
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(13usize.saturating_add(self.records.len().saturating_mul(96)));
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        let rec_count = u32::try_from(self.records.len().min(MAX_RECORDS)).unwrap_or(u32::MAX);
        out.extend_from_slice(&rec_count.to_le_bytes());
        for (hash, rec) in self.records.iter().take(MAX_RECORDS) {
            out.extend_from_slice(hash);
            out.extend_from_slice(&rec.first_seen.to_le_bytes());
            out.extend_from_slice(&rec.last_seen.to_le_bytes());
            out.extend_from_slice(&rec.uploaded_weighted.to_le_bytes());
            out.extend_from_slice(&rec.downloaded_weighted.to_le_bytes());
            out.extend_from_slice(&rec.reask_count.to_le_bytes());
            out.extend_from_slice(&rec.reask_interval_sum_secs.to_le_bytes());
            out.extend_from_slice(&rec.fast_xs_requests.to_le_bytes());
            out.extend_from_slice(&rec.xs_requests_sent.to_le_bytes());
            out.extend_from_slice(&rec.xs_answers_received.to_le_bytes());
            out.extend_from_slice(&rec.failed_download_sessions.to_le_bytes());
            out.extend_from_slice(&rec.failed_upload_sessions.to_le_bytes());
            out.extend_from_slice(&rec.chat_spam_count.to_le_bytes());
            out.push(rec.flags);
            out.extend_from_slice(&rec.flag_set_at.to_le_bytes());
        }
        let corrupt_count = u32::try_from(self.corrupt_senders.len().min(MAX_CORRUPT_SENDERS)).unwrap_or(u32::MAX);
        out.extend_from_slice(&corrupt_count.to_le_bytes());
        for (hash, &at) in self.corrupt_senders.iter().take(MAX_CORRUPT_SENDERS) {
            out.extend_from_slice(hash);
            out.extend_from_slice(&at.to_le_bytes());
        }
        out
    }

    pub fn decode(bytes: &[u8], now_unix: u64) -> Option<Self> {
        let mut cursor = Cursor::new(bytes);
        let mut magic = [0u8; 4];
        cursor.read_exact(&mut magic).ok()?;
        if &magic != MAGIC {
            return None;
        }
        if read_u8(&mut cursor)? != VERSION {
            return None;
        }
        let rec_count = usize::try_from(read_u32(&mut cursor)?).ok()?;
        let mut analyzer = Self::in_memory();
        for _ in 0..rec_count.min(MAX_RECORDS) {
            let mut hash = [0u8; 16];
            cursor.read_exact(&mut hash).ok()?;
            let rec = AnalyzerRecord {
                first_seen: read_u64(&mut cursor)?,
                last_seen: read_u64(&mut cursor)?,
                uploaded_weighted: read_u64(&mut cursor)?,
                downloaded_weighted: read_u64(&mut cursor)?,
                reask_count: read_u32(&mut cursor)?,
                reask_interval_sum_secs: read_u64(&mut cursor)?,
                fast_xs_requests: read_u32(&mut cursor)?,
                xs_requests_sent: read_u32(&mut cursor)?,
                xs_answers_received: read_u32(&mut cursor)?,
                failed_download_sessions: read_u32(&mut cursor)?,
                failed_upload_sessions: read_u32(&mut cursor)?,
                chat_spam_count: read_u32(&mut cursor)?,
                flags: read_u8(&mut cursor)?,
                flag_set_at: read_u64(&mut cursor)?,
            };
            if now_unix.saturating_sub(rec.last_seen) < RETENTION_SECS && rec.is_worth_keeping() {
                analyzer.records.insert(hash, rec);
            }
        }
        let corrupt_count = usize::try_from(read_u32(&mut cursor)?).ok()?;
        for _ in 0..corrupt_count.min(MAX_CORRUPT_SENDERS) {
            let mut hash = [0u8; 16];
            cursor.read_exact(&mut hash).ok()?;
            let at = read_u64(&mut cursor)?;
            if now_unix.saturating_sub(at) < CORRUPT_SENDER_TTL_SECS {
                analyzer.corrupt_senders.insert(hash, at);
            }
        }
        Some(analyzer)
    }
}

fn weight_download(bytes: u64, full_file: bool, rare_file: bool) -> u64 {
    let base = if full_file { bytes.saturating_add(bytes / 2) } else { bytes };
    if rare_file { base.saturating_add(bytes) } else { base }
}

fn to_milli(score: f64) -> u32 {
    let scaled = (score.clamp(SCORE_MIN, SCORE_MAX) * 1000.0).round();
    // SAFETY/bounds: scaled is in [10.0, 10000.0], well inside u32 range.
    if scaled.is_finite() && scaled >= 0.0 { scaled as u32 } else { 1000 }
}

fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    let mut b = [0u8; 1];
    cursor.read_exact(&mut b).ok()?;
    Some(b[0])
}

fn read_u32(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    let mut b = [0u8; 4];
    cursor.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

fn read_u64(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    let mut b = [0u8; 8];
    cursor.read_exact(&mut b).ok()?;
    Some(u64::from_le_bytes(b))
}
