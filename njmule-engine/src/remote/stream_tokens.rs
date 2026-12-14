// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Scoped, rotating opaque tokens and HTTP byte-range helpers for media preview streaming.
//!
//! External media players (VLC, mpv, browser `<video>`) generally cannot attach session cookies or
//! custom authorization headers. Short-lived tokens bound to an admin session or local scope grant
//! read-only access to the `/preview` streaming routes only, verified in constant time.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rand::Rng;
use subtle::ConstantTimeEq;

/// Default idle lifetime of a minted stream token (6 hours).
pub const DEFAULT_TTL: Duration = Duration::from_secs(6 * 3600);
/// Maximum live tokens retained per scope before evicting the oldest.
pub const MAX_PER_SCOPE: usize = 16;
/// Maximum time a seek-boosted HTTP Range request waits for missing bytes to download.
pub const SEEK_WAIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Clock callback for deterministic tests.
pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

#[derive(Clone)]
struct Entry {
    token: String,
    last_used: Instant,
    ttl: Duration,
}

/// Thread-safe store of opaque stream tokens grouped by owning scope.
#[derive(Clone)]
pub struct StreamTokenStore {
    clock: Clock,
    by_scope: Arc<Mutex<HashMap<String, Vec<Entry>>>>,
}

impl Default for StreamTokenStore {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamTokenStore {
    /// Creates a store backed by [`Instant::now`].
    pub fn new() -> Self {
        Self::with_clock(Arc::new(Instant::now))
    }

    /// Creates a store backed by `clock` (for deterministic tests).
    pub fn with_clock(clock: Clock) -> Self {
        Self { clock, by_scope: Arc::new(Mutex::new(HashMap::new())) }
    }

    /// Mints a new random 128-bit hex token for `scope` with idle lifetime `ttl` (`Duration::ZERO` = no idle expiry).
    pub fn mint(&self, scope: &str, ttl: Duration) -> String {
        let mut raw = [0u8; 16];
        rand::rng().fill_bytes(&mut raw);
        let token = data_encoding::HEXLOWER.encode(&raw);
        let now = (self.clock)();
        let mut map = self.by_scope.lock().unwrap_or_else(PoisonError::into_inner);
        drop_expired(&mut map, now);
        let list = map.entry(scope.to_owned()).or_default();
        while list.len() >= MAX_PER_SCOPE {
            list.remove(0);
        }
        list.push(Entry { token: token.clone(), last_used: now, ttl });
        token
    }

    /// Validates `token` in constant time across all live entries, refreshing its last-use timestamp on match.
    pub fn check(&self, token: &str) -> Option<String> {
        if token.is_empty() {
            return None;
        }
        let wanted = token.as_bytes();
        let now = (self.clock)();
        let mut map = self.by_scope.lock().unwrap_or_else(PoisonError::into_inner);
        drop_expired(&mut map, now);

        let mut matched: Option<(String, usize)> = None;
        for (scope, list) in map.iter() {
            for (idx, entry) in list.iter().enumerate() {
                let is_eq = entry.token.len() == wanted.len() && bool::from(entry.token.as_bytes().ct_eq(wanted));
                if is_eq && matched.is_none() {
                    matched = Some((scope.clone(), idx));
                }
            }
        }
        if let Some((scope, idx)) = matched {
            if let Some(entry) = map.get_mut(&scope).and_then(|list| list.get_mut(idx)) {
                entry.last_used = now;
            }
            Some(scope)
        } else {
            None
        }
    }

    /// Refreshes all live tokens belonging to `scope`.
    pub fn touch_scope(&self, scope: &str) {
        let now = (self.clock)();
        let mut map = self.by_scope.lock().unwrap_or_else(PoisonError::into_inner);
        drop_expired(&mut map, now);
        if let Some(list) = map.get_mut(scope) {
            for entry in list {
                entry.last_used = now;
            }
        }
    }

    /// Revokes every token minted under `scope` (for example on web logout).
    pub fn revoke_scope(&self, scope: &str) {
        self.by_scope.lock().unwrap_or_else(PoisonError::into_inner).remove(scope);
    }

    /// Clears all tokens across all scopes.
    pub fn clear(&self) {
        self.by_scope.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Number of currently live tokens for `scope`.
    pub fn count(&self, scope: &str) -> usize {
        let now = (self.clock)();
        let mut map = self.by_scope.lock().unwrap_or_else(PoisonError::into_inner);
        drop_expired(&mut map, now);
        map.get(scope).map_or(0, Vec::len)
    }
}

fn drop_expired(map: &mut HashMap<String, Vec<Entry>>, now: Instant) {
    map.retain(|_, list| {
        list.retain(|entry| entry.ttl.is_zero() || now.saturating_duration_since(entry.last_used) <= entry.ttl);
        !list.is_empty()
    });
}

/// Parsed single HTTP byte range (inclusive `[start, end]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    /// Length of the inclusive range in bytes.
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    /// Always false for a valid inclusive byte range.
    pub fn is_empty(&self) -> bool {
        self.end < self.start
    }
}

/// Outcome of parsing an HTTP `Range` header against a file of `total_size` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParsedRange {
    /// No applicable single byte range (serve the full file with `200 OK`).
    Full,
    /// Valid single inclusive byte range (serve with `206 Partial Content`).
    Partial(ByteRange),
    /// Byte range cannot be satisfied for `total_size` (serve `416 Range Not Satisfiable`).
    Unsatisfiable,
}

/// Parses an RFC 9110 `Range: bytes=...` header value against `total_size`.
pub fn parse_byte_range(header: &str, total_size: u64) -> ParsedRange {
    let trimmed = header.trim();
    let Some(spec) = trimmed
        .strip_prefix("bytes=")
        .or_else(|| trimmed.get(..6).filter(|p| p.eq_ignore_ascii_case("bytes=")).and_then(|_| trimmed.get(6..)))
    else {
        return ParsedRange::Full;
    };
    let spec = spec.trim();
    // Multi-range requests are served as full representation per RFC 9110 section 14.1.2.
    if spec.is_empty() || spec.contains(',') {
        return ParsedRange::Full;
    }
    let Some((raw_start, raw_end)) = spec.split_once('-') else {
        return ParsedRange::Full;
    };
    let raw_start = raw_start.trim();
    let raw_end = raw_end.trim();
    if raw_start.is_empty() && raw_end.is_empty() {
        return ParsedRange::Full;
    }
    if total_size == 0 {
        return ParsedRange::Unsatisfiable;
    }
    let last_byte = total_size.saturating_sub(1);
    if raw_start.is_empty() {
        let Ok(suffix) = raw_end.parse::<u64>() else {
            return ParsedRange::Full;
        };
        if suffix == 0 {
            return ParsedRange::Unsatisfiable;
        }
        let start = total_size.saturating_sub(suffix);
        return ParsedRange::Partial(ByteRange { start, end: last_byte });
    }
    let Ok(start) = raw_start.parse::<u64>() else {
        return ParsedRange::Full;
    };
    if start >= total_size {
        return ParsedRange::Unsatisfiable;
    }
    let end = if raw_end.is_empty() {
        last_byte
    } else {
        let Ok(parsed_end) = raw_end.parse::<u64>() else {
            return ParsedRange::Full;
        };
        if parsed_end < start {
            return ParsedRange::Unsatisfiable;
        }
        parsed_end.min(last_byte)
    };
    ParsedRange::Partial(ByteRange { start, end })
}

/// Whether a decoded request path and query string target a token-authenticated preview stream endpoint.
pub fn is_preview_stream_request(path: &str, query: Option<&str>) -> bool {
    let has_token =
        query.is_some_and(|q| form_urlencoded::parse(q.as_bytes()).any(|(k, v)| k == "token" && !v.is_empty()));
    if !has_token {
        return false;
    }
    let trimmed = path.strip_prefix("/api/v1").unwrap_or(path);
    let mut parts = trimmed.split('/').filter(|segment| !segment.is_empty());
    let Some(kind) = parts.next() else {
        return false;
    };
    let Some(hash) = parts.next() else {
        return false;
    };
    let Some(action) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    matches!(kind, "downloads" | "shared")
        && action == "preview"
        && hash.len() == 32
        && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Detects the MIME type of a media file from container header magic bytes when readable, falling back to extension.
pub fn detect_mime(path: &Path, file_name: &str) -> &'static str {
    if let Ok(mut file) = std::fs::File::open(path) {
        let mut buf = [0u8; 64];
        if let Ok(read) = file.read(&mut buf)
            && let Some(mime) = sniff_magic(buf.get(..read).unwrap_or_default())
        {
            return mime;
        }
    }
    mime_from_extension(file_name)
}

/// Identifies common audio/video container magic bytes from the start of a file.
pub fn sniff_magic(header: &[u8]) -> Option<&'static str> {
    if header.len() >= 12 && header.get(4..8) == Some(b"ftyp") {
        let brand = header.get(8..12).unwrap_or_default();
        if brand == b"qt  " {
            return Some("video/quicktime");
        }
        if brand == b"M4A " {
            return Some("audio/mp4");
        }
        return Some("video/mp4");
    }
    if header.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        if header.windows(4).any(|w| w == b"webm") {
            return Some("video/webm");
        }
        return Some("video/x-matroska");
    }
    if header.len() >= 12 && header.starts_with(b"RIFF") {
        if header.get(8..12) == Some(b"AVI ") {
            return Some("video/x-msvideo");
        }
        if header.get(8..12) == Some(b"WAVE") {
            return Some("audio/wav");
        }
    }
    if header.starts_with(b"fLaC") {
        return Some("audio/flac");
    }
    if header.starts_with(b"OggS") {
        return Some("application/ogg");
    }
    if header.starts_with(b"ID3")
        || (header.len() >= 2 && header.first() == Some(&0xFF) && header.get(1).is_some_and(|b| (b & 0xE0) == 0xE0))
    {
        return Some("audio/mpeg");
    }
    if header.starts_with(b"FLV\x01") {
        return Some("video/x-flv");
    }
    None
}

/// Infers a media MIME type from the file name extension.
pub fn mime_from_extension(file_name: &str) -> &'static str {
    let ext = file_name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "wmv" => "video/x-ms-wmv",
        "mpg" | "mpeg" => "video/mpeg",
        "ts" | "m2ts" => "video/mp2t",
        "flv" => "video/x-flv",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "wma" => "audio/x-ms-wma",
        _ => "application/octet-stream",
    }
}
