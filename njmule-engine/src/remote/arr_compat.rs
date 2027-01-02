// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure helpers of the Sonarr/Radarr bridge: eD2K <-> qBittorrent/Torznab translation, Torznab XML
//! formatting, category mapping and Arr wanted-list parsing.
//!
//! Sonarr and Radarr only speak to torrent/Usenet download clients and Torznab/Newznab indexers.
//! Here each eD2K file is represented as a synthetic torrent whose 40-hex info hash is the 32-hex
//! MD4 padded with eight trailing zeros (`00000000`), and whose magnet URI carries `dn` (file name)
//! and `xl` (exact size in bytes) so `/api/v2/torrents/add` can reconstruct the exact `ed2k://`
//! file link without any BitTorrent stack.

use std::fmt::Write as _;

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::Value;

use crate::api::download_info::{DownloadInfo, DownloadStatus};
use crate::api::ed2k_link::{Ed2kLink, FileLink};
use crate::api::ed2k_link_codec;

/// Minimum seconds Torznab waits for eD2K/Kad search results.
pub const MIN_SEARCH_WAIT_SECONDS: u32 = 3;
/// Default seconds Torznab waits for eD2K/Kad search results.
pub const DEFAULT_SEARCH_WAIT_SECONDS: u32 = 15;
/// Maximum seconds Torznab waits for eD2K/Kad search results.
pub const MAX_SEARCH_WAIT_SECONDS: u32 = 60;

const CAT_MOVIES: u32 = 2000;
const CAT_AUDIO: u32 = 3000;
const CAT_PC: u32 = 4000;
const CAT_TV: u32 = 5000;
const CAT_BOOKS: u32 = 7000;
const CAT_OTHER: u32 = 8000;

/// An eD2K file identified by a link received from Sonarr/Radarr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ed2kRef {
    pub hash: [u8; 16],
    pub hash_hex: String,
    pub name: String,
    pub size: u64,
}

impl Ed2kRef {
    /// Converts this reference into an engine [`FileLink`].
    pub fn to_file_link(&self) -> FileLink {
        FileLink {
            name: self.name.clone(),
            size: self.size,
            hash: self.hash,
            aich_hash: None,
            part_hashes: Vec::new(),
            sources: Vec::new(),
            http_sources: Vec::new(),
        }
    }
}

/// 40-hex qBittorrent info hash for a 32-hex MD4 hash: lowercase MD4 plus eight trailing zeros.
pub fn btih_for_md4(md4_hex: &str) -> String {
    format!("{}00000000", md4_hex.to_ascii_lowercase())
}

/// Extracts the 32-hex lowercase MD4 inside a zero-padded 40-hex info hash, if valid.
pub fn md4_from_btih(btih: &str) -> Option<String> {
    let trimmed = btih.trim();
    if trimmed.len() != 40 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.strip_suffix("00000000").map(str::to_owned)
}

/// Decodes a 40-hex padded BTIH or a 32-hex MD4 into raw 16 bytes.
pub fn hash_from_arr(token: &str) -> Option<[u8; 16]> {
    let trimmed = token.trim();
    let hex_str = if trimmed.len() == 40 {
        md4_from_btih(trimmed)?
    } else if trimmed.len() == 32 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        trimmed.to_ascii_lowercase()
    } else {
        return None;
    };
    let bytes = data_encoding::HEXLOWER_PERMISSIVE.decode(hex_str.as_bytes()).ok()?;
    <[u8; 16]>::try_from(bytes).ok()
}

/// Synthetic magnet URI encoding an eD2K file for Torznab and qBittorrent clients.
pub fn magnet_for(md4_hex: &str, name: &str, size: u64) -> String {
    let btih = btih_for_md4(md4_hex);
    let encoded_name = utf8_percent_encode(name, NON_ALPHANUMERIC);
    format!("magnet:?xt=urn:btih:{btih}&dn={encoded_name}&xl={size}")
}

/// Canonical `ed2k://|file|name|size|HASH|/` link for `file`.
pub fn ed2k_link_for(file: &Ed2kRef) -> String {
    let safe_name = file.name.replace('|', "_");
    format!("ed2k://|file|{safe_name}|{}|{}|/", file.size, file.hash_hex.to_ascii_uppercase())
}

/// Parses either a direct `ed2k://|file|...` link or a synthetic Arr `magnet:?xt=urn:btih:...` / `xt=urn:ed2k:...`.
pub fn parse_arr_link(link: &str) -> Option<Ed2kRef> {
    let text = link.trim();
    if text.len() >= 7 && text.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")) {
        let query = text.split_once('?')?.1;
        let mut hash: Option<[u8; 16]> = None;
        let mut name = String::new();
        let mut size: u64 = 0;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let Some((raw_k, raw_v)) = pair.split_once('=') else {
                continue;
            };
            let key = raw_k.to_ascii_lowercase();
            let plus_as_space = raw_v.replace('+', " ");
            let value = percent_decode_str(&plus_as_space).decode_utf8_lossy().trim().to_owned();
            match key.as_str() {
                "xt" => {
                    if let Some(rest) = strip_prefix_ignore_ascii_case(&value, "urn:btih:") {
                        if let Some(md4) = md4_from_btih(rest)
                            && let Some(parsed) = hash_from_arr(&md4)
                        {
                            hash = Some(parsed);
                        }
                    } else if let Some(rest) = strip_prefix_ignore_ascii_case(&value, "urn:ed2k:")
                        && rest.len() == 32
                        && let Some(parsed) = hash_from_arr(rest)
                    {
                        hash = Some(parsed);
                    }
                }
                "dn" => name = value,
                "xl" => {
                    if let Ok(parsed) = value.parse::<u64>() {
                        size = parsed;
                    }
                }
                _ => {}
            }
        }
        let hash = hash?;
        if size == 0 {
            return None;
        }
        let hash_hex = data_encoding::HEXLOWER.encode(&hash);
        if name.is_empty() {
            name.clone_from(&hash_hex);
        }
        return Some(Ed2kRef { hash, hash_hex, name, size });
    }

    match ed2k_link_codec::parse(text).ok()? {
        Ed2kLink::File(file) if file.size > 0 => {
            let hash_hex = data_encoding::HEXLOWER.encode(&file.hash);
            Some(Ed2kRef { hash: file.hash, hash_hex, name: file.name, size: file.size })
        }
        _ => None,
    }
}

fn strip_prefix_ignore_ascii_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| text.get(prefix.len()..).unwrap_or_default())
}

/// Maps an njMule [`DownloadInfo`] to the qBittorrent Web API v2 state string expected by Sonarr/Radarr.
pub fn qbit_state(download: &DownloadInfo) -> &'static str {
    match download.status {
        DownloadStatus::Error | DownloadStatus::NoSpace => "error",
        DownloadStatus::Complete => "pausedUP",
        DownloadStatus::Paused | DownloadStatus::Stopped => "pausedDL",
        DownloadStatus::Downloading => {
            if download.bytes_per_second > 0 {
                "downloading"
            } else if download.sources > 0 {
                "queuedDL"
            } else {
                "stalledDL"
            }
        }
    }
}

/// Single item emitted in a Torznab RSS 2.0 feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorznabItem {
    pub title: String,
    pub hash_hex: String,
    pub file_name: String,
    pub size: u64,
    pub category: u32,
    pub seeders: u32,
    pub peers: u32,
    /// RFC 2822 publication date string (for example `"Mon, 14 Dec 2026 12:00:00 +0000"`).
    pub pub_date: String,
}

/// Builds the Torznab `t=caps` capabilities XML response.
pub fn torznab_caps() -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><caps><server title="njMule (eD2K)"/><limits default="100" max="100"/><searching>"#,
    );
    for (name, params) in [
        ("search", "q"),
        ("tv-search", "q,season,ep"),
        ("movie-search", "q"),
        ("music-search", "q"),
        ("book-search", "q"),
    ] {
        let _ = write!(xml, r#"<{name} available="yes" supportedParams="{params}"/>"#);
    }
    xml.push_str("</searching><categories>");
    write_category(&mut xml, CAT_MOVIES, "Movies", &[(2030, "Movies/SD"), (2040, "Movies/HD")]);
    write_category(&mut xml, CAT_AUDIO, "Audio", &[(3010, "Audio/MP3"), (3040, "Audio/Lossless")]);
    write_category(&mut xml, CAT_PC, "PC", &[]);
    write_category(&mut xml, CAT_TV, "TV", &[(5030, "TV/SD"), (5040, "TV/HD")]);
    write_category(&mut xml, CAT_BOOKS, "Books", &[(7020, "Books/EBook")]);
    write_category(&mut xml, CAT_OTHER, "Other", &[]);
    xml.push_str("</categories></caps>");
    xml
}

fn write_category(xml: &mut String, id: u32, name: &str, subs: &[(u32, &str)]) {
    let _ = write!(xml, r#"<category id="{id}" name="{}">"#, escape_xml(name));
    for &(sub_id, sub_name) in subs {
        let _ = write!(xml, r#"<subcat id="{sub_id}" name="{}"/>"#, escape_xml(sub_name));
    }
    xml.push_str("</category>");
}

/// Builds a Torznab RSS 2.0 XML feed for `items`.
pub fn torznab_feed(items: &[TorznabItem], self_url: &str) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>"#,
    );
    let _ = write!(
        xml,
        r#"<atom:link href="{}" rel="self" type="application/rss+xml"/><title>njMule</title><description>eD2K and Kad search results</description>"#,
        escape_xml(self_url),
    );
    for item in items {
        let lower_hash = item.hash_hex.to_ascii_lowercase();
        let btih = btih_for_md4(&lower_hash);
        let magnet = magnet_for(&lower_hash, &item.file_name, item.size);
        let ed2k = format!(
            "ed2k://|file|{}|{}|{}|/",
            item.file_name.replace('|', "_"),
            item.size,
            lower_hash.to_ascii_uppercase(),
        );
        xml.push_str("<item>");
        let _ = write!(xml, "<title>{}</title>", escape_xml(&item.title));
        let _ = write!(xml, r#"<guid isPermaLink="false">{}</guid>"#, escape_xml(&lower_hash));
        let _ = write!(xml, "<link>{}</link>", escape_xml(&magnet));
        let _ = write!(xml, "<description>{}</description>", escape_xml(&ed2k));
        let _ = write!(xml, "<pubDate>{}</pubDate>", escape_xml(&item.pub_date));
        let _ = write!(xml, "<size>{}</size>", item.size);
        let _ = write!(
            xml,
            r#"<enclosure url="{}" length="{}" type="application/x-bittorrent"/>"#,
            escape_xml(&magnet),
            item.size,
        );
        write_attr(&mut xml, "category", &item.category.to_string());
        write_attr(&mut xml, "size", &item.size.to_string());
        write_attr(&mut xml, "seeders", &item.seeders.to_string());
        write_attr(&mut xml, "peers", &item.peers.to_string());
        write_attr(&mut xml, "infohash", &btih);
        write_attr(&mut xml, "magneturl", &magnet);
        write_attr(&mut xml, "downloadvolumefactor", "0");
        write_attr(&mut xml, "uploadvolumefactor", "1");
        xml.push_str("</item>");
    }
    xml.push_str("</channel></rss>");
    xml
}

fn write_attr(xml: &mut String, name: &str, value: &str) {
    let _ = write!(xml, r#"<torznab:attr name="{name}" value="{}"/>"#, escape_xml(value));
}

/// Builds a Torznab `<error code="..." description="..."/>` XML document.
pub fn torznab_error(code: u16, description: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><error code="{code}" description="{}"/>"#, escape_xml(description))
}

/// Escapes XML special characters for text nodes and double-quoted attributes.
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Parses a comma-separated Torznab `cat` parameter (for example `"2000,5030"`).
pub fn parse_categories(text: &str) -> Vec<u32> {
    text.split(',').filter_map(|part| part.trim().parse::<u32>().ok()).collect()
}

fn category_group(cat: u32) -> u32 {
    (cat / 1000).saturating_mul(1000)
}

/// Maps requested Torznab categories to an njMule search `@type=...` filter word, if unanimous.
pub fn search_type_filter(categories: &[u32]) -> Option<&'static str> {
    let mut chosen: Option<&'static str> = None;
    for &cat in categories {
        let kind = match category_group(cat) {
            CAT_MOVIES | CAT_TV => "Video",
            CAT_AUDIO => "Audio",
            CAT_PC => "Pro",
            CAT_BOOKS => "Doc",
            _ => return None,
        };
        if let Some(prev) = chosen {
            if prev != kind {
                return None;
            }
        } else {
            chosen = Some(kind);
        }
    }
    chosen
}

/// Assigns a Torznab category ID to `file_name`, preferring matching `requested` categories.
pub fn category_for_result(file_name: &str, requested: &[u32]) -> u32 {
    let guessed = guess_category(file_name);
    let guessed_group = category_group(guessed);
    if let Some(&exact) = requested.iter().find(|&&c| category_group(c) == guessed_group) {
        return exact;
    }
    if let Some(&first) = requested.first() {
        return first;
    }
    guessed
}

fn guess_category(file_name: &str) -> u32 {
    let ext = file_name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "mp3" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wav" | "wma" => CAT_AUDIO,
        "epub" | "pdf" | "mobi" | "azw3" | "cbz" | "cbr" | "djvu" => CAT_BOOKS,
        "exe" | "msi" | "dmg" | "deb" | "rpm" | "iso" => CAT_PC,
        "mp4" | "m4v" | "mkv" | "webm" | "avi" | "mov" | "wmv" | "mpg" | "mpeg" | "ts" | "m2ts" => {
            if looks_like_tv_episode(file_name) {
                CAT_TV
            } else {
                CAT_MOVIES
            }
        }
        _ => {
            if looks_like_tv_episode(file_name) {
                CAT_TV
            } else {
                CAT_OTHER
            }
        }
    }
}

fn looks_like_tv_episode(name: &str) -> bool {
    let bytes = name.as_bytes();
    for i in 0..bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if !matches!(b, b's' | b'S') {
            continue;
        }
        let prev_ok = i == 0 || bytes.get(i.saturating_sub(1)).is_some_and(|p| !p.is_ascii_alphanumeric());
        if !prev_ok {
            continue;
        }
        let mut j = i.saturating_add(1);
        let mut s_digits = 0usize;
        while bytes.get(j).is_some_and(u8::is_ascii_digit) {
            j = j.saturating_add(1);
            s_digits = s_digits.saturating_add(1);
        }
        if !(1..=2).contains(&s_digits) {
            continue;
        }
        if bytes.get(j).is_some_and(|&c| matches!(c, b'e' | b'E')) {
            let mut k = j.saturating_add(1);
            let mut e_digits = 0usize;
            while bytes.get(k).is_some_and(u8::is_ascii_digit) {
                k = k.saturating_add(1);
                e_digits = e_digits.saturating_add(1);
            }
            if (1..=3).contains(&e_digits) {
                return true;
            }
        }
    }
    false
}

/// Builds a `t=tvsearch` query string combining `q`, optional `season` and `ep` as `SxxEyy` or `Sxx`.
pub fn tv_query(q: &str, season: &str, episode: &str) -> String {
    let base = q.trim();
    let s = season.trim().parse::<u32>().ok();
    let e = episode.trim().parse::<u32>().ok();
    let tag = match (s, e) {
        (Some(s), Some(e)) => format!("S{s:02}E{e:02}"),
        (Some(s), None) => format!("S{s:02}"),
        _ => String::new(),
    };
    if tag.is_empty() {
        base.to_owned()
    } else if base.is_empty() {
        tag
    } else {
        format!("{base} {tag}")
    }
}

/// Strips the trailing file extension while keeping dots in the release title (as Sonarr/Radarr expect).
pub fn release_title(file_name: &str) -> String {
    if let Some((stem, ext)) = file_name.rsplit_once('.')
        && !stem.is_empty()
        && ext.len() <= 5
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return stem.to_owned();
    }
    file_name.to_owned()
}

/// Whether every alphanumeric word of `query` appears in `file_name` (case and separators ignored).
pub fn name_matches_query(file_name: &str, query: &str) -> bool {
    let hay = words(file_name);
    for needle in words(query) {
        if !hay.iter().any(|word| word == &needle || word.contains(&needle)) {
            return false;
        }
    }
    true
}

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

// The words of a title as a search takes them: without the marks and single letters file names seldom keep, without what
// it would read as an operator, and not too many for it.
fn searchable(title: &str) -> String {
    const MOST_WORDS: usize = 8;
    let plain: String = title.chars().filter(|c| !matches!(c, '\'' | '\u{2019}')).collect();
    let words = plain.split(|c: char| !c.is_alphanumeric());
    let kept = words.filter(|word| word.chars().nth(1).is_some() || word.chars().any(char::is_numeric));
    let plain_words = kept.take(MOST_WORDS).map(|word| match word {
        "AND" | "OR" | "NOT" => word.to_lowercase(),
        _ => word.to_owned(),
    });
    plain_words.collect::<Vec<String>>().join(" ")
}

/// A search term extracted from Sonarr's missing episodes or Radarr's wanted movies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedTerm {
    pub query: String,
    pub source: String,
}

/// Extracts `"Series Title SxxEyy"` wanted terms from Sonarr `GET /api/v3/wanted/missing?includeSeries=true`.
pub fn parse_sonarr_missing(doc: &Value, source: &str) -> Vec<WantedTerm> {
    let Some(records) = doc.get("records").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for rec in records {
        let Some(title) = rec.get("series").and_then(|s| s.get("title")).and_then(Value::as_str) else {
            continue;
        };
        let Some(season) = rec.get("seasonNumber").and_then(Value::as_u64) else {
            continue;
        };
        let Some(episode) = rec.get("episodeNumber").and_then(Value::as_u64) else {
            continue;
        };
        let title = searchable(title);
        if title.is_empty() {
            continue;
        }
        out.push(WantedTerm { query: format!("{title} S{season:02}E{episode:02}"), source: source.to_owned() });
    }
    out
}

/// Extracts monitored, missing, available `"Movie Title Year"` terms from Radarr `GET /api/v3/movie`.
pub fn parse_radarr_movies(doc: &Value, source: &str, max: usize) -> Vec<WantedTerm> {
    let Some(movies) = doc.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for movie in movies {
        if out.len() >= max {
            break;
        }
        let monitored = movie.get("monitored").and_then(Value::as_bool).unwrap_or(false);
        let has_file = movie.get("hasFile").and_then(Value::as_bool).unwrap_or(true);
        let available = movie.get("isAvailable").and_then(Value::as_bool).unwrap_or(true);
        if !monitored || has_file || !available {
            continue;
        }
        let Some(title) = movie.get("title").and_then(Value::as_str).map(searchable).filter(|t| !t.is_empty()) else {
            continue;
        };
        let year = movie.get("year").and_then(Value::as_u64).unwrap_or(0);
        let query = if year > 0 { format!("{title} {year}") } else { title };
        out.push(WantedTerm { query, source: source.to_owned() });
    }
    out
}
