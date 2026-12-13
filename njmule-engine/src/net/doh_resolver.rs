// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! DNS over HTTPS (RFC 8484) resolver for routing host lookups through the configured proxy instead of leaking them to
//! the system DNS resolver.
//!
//! Wire DNS queries (RFC 1035) are sent with `GET` and the `dns` base64url query parameter via
//! [`crate::net::http_route::client`], so requests automatically honour the configured proxy and bound network
//! interface. Local names (single-label names, `.local`, `.lan`, `.localhost`, `.internal`, `.home.arpa`) are never
//! forwarded to an external DoH endpoint.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use data_encoding::BASE64URL_NOPAD;
use reqwest::StatusCode;
use reqwest::header::ACCEPT;
use tokio::time::Instant;
use url::{Host, Url};

use crate::net::http_route;
use crate::net::routes::Routes;

/// Default DoH resolver endpoint: an IP literal so reaching it requires no bootstrap DNS lookup.
pub const DEFAULT_URL: &str = "https://1.1.1.1/dns-query";
/// Default per-lookup timeout for DoH queries.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum accepted DNS wire response body (64 KiB, per RFC 8484).
pub const MAX_REPLY_BYTES: usize = 64 * 1024;
/// Maximum accepted length of a configured DoH URL.
pub const MAX_URL_LENGTH: usize = 2048;

/// DNS record type A (IPv4 address).
pub const TYPE_A: u16 = 1;
/// DNS record type TXT (text strings).
pub const TYPE_TXT: u16 = 16;
/// DNS record type AAAA (IPv6 address).
pub const TYPE_AAAA: u16 = 28;

const CLASS_IN: u16 = 1;
const HEADER_LEN: usize = 12;
const MAX_DOMAIN_LEN: usize = 253;
const MAX_LABEL_LEN: usize = 63;
const DNS_MESSAGE_MEDIA_TYPE: &str = "application/dns-message";

/// A well-known DoH provider entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provider {
    pub name: &'static str,
    pub url: &'static str,
}

/// Built-in DoH providers. IP-literal endpoints avoid a bootstrap DNS lookup when a proxy does not resolve names
/// itself.
pub const PROVIDERS: &[Provider] = &[
    Provider { name: "Cloudflare", url: "https://1.1.1.1/dns-query" },
    Provider { name: "Google", url: "https://8.8.8.8/dns-query" },
    Provider { name: "Quad9", url: "https://9.9.9.9/dns-query" },
    Provider { name: "Mullvad", url: "https://dns.mullvad.net/dns-query" },
    Provider { name: "AdGuard", url: "https://dns.adguard-dns.com/dns-query" },
    Provider { name: "Control D", url: "https://freedns.controld.com/p0" },
    Provider { name: "OpenDNS", url: "https://doh.opendns.com/dns-query" },
];

/// Parsed TXT answer records and their minimum TTL.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TxtAnswer {
    pub records: Vec<Vec<u8>>,
    pub ttl: u32,
}

/// Whether `text` is a valid DoH endpoint URL: `https://` for any host, or `http://` only for loopback/`localhost`,
/// without embedded credentials and within [`MAX_URL_LENGTH`].
pub fn is_valid_doh_url(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LENGTH {
        return false;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host() else {
        return false;
    };
    match url.scheme() {
        "https" => true,
        "http" => is_loopback_host(&host),
        _ => false,
    }
}

fn is_loopback_host(host: &Host<&str>) -> bool {
    match host {
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
        Host::Domain(domain) => {
            let lower = domain.trim_end_matches('.').to_ascii_lowercase();
            lower == "localhost" || lower.ends_with(".localhost")
        }
    }
}

/// Whether `name` is a local or LAN host name that must never be sent to a public DoH resolver.
///
/// IP address literals return `false` (they do not require DNS resolution at all).
pub fn is_local_name(name: &str) -> bool {
    let host = name.trim().trim_end_matches('.');
    if host.is_empty() {
        return false;
    }
    let bare = host.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(host);
    if bare.parse::<IpAddr>().is_ok() {
        return false;
    }
    if !host.contains('.') {
        return true;
    }
    let lower = host.to_ascii_lowercase();
    matches_local_suffix(&lower)
}

fn matches_local_suffix(lower: &str) -> bool {
    const SUFFIXES: [&str; 5] = [".localhost", ".local", ".lan", ".internal", ".home.arpa"];
    SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
}

/// Builds a wire-format DNS query (RFC 1035) with ID 0 (RFC 8484 caching) and RD=1 for `name` and record `qtype`.
/// Returns `None` if `name` is empty, an IP literal, or not a valid domain name.
pub fn build_query(name: &str, qtype: u16) -> Option<Vec<u8>> {
    let trimmed = name.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return None;
    }
    let ascii = match Host::parse(trimmed).ok()? {
        Host::Domain(domain) => domain,
        Host::Ipv4(_) | Host::Ipv6(_) => return None,
    };
    if ascii.is_empty() || ascii.len() > MAX_DOMAIN_LEN {
        return None;
    }

    let mut message = Vec::with_capacity(ascii.len().saturating_add(18));
    // Header: ID = 0, Flags = RD (0x0100), QDCOUNT = 1, ANCOUNT = 0, NSCOUNT = 0, ARCOUNT = 0.
    message.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in ascii.split('.') {
        if label.is_empty() || label.len() > MAX_LABEL_LEN {
            return None;
        }
        let len = u8::try_from(label.len()).ok()?;
        message.push(len);
        message.extend_from_slice(label.as_bytes());
    }
    message.push(0);
    message.extend_from_slice(&qtype.to_be_bytes());
    message.extend_from_slice(&CLASS_IN.to_be_bytes());
    Some(message)
}

/// Extracts IPv4 (`A`) and IPv6 (`AAAA`) addresses from a DNS wire-format response.
/// Returns an empty list on malformed packets or non-zero RCODE.
pub fn parse_addresses(message: &[u8]) -> Vec<IpAddr> {
    let Some((rcode, records)) = parse_answer_records(message) else {
        return Vec::new();
    };
    if rcode != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for record in records {
        if record.rclass != CLASS_IN {
            continue;
        }
        if record.rtype == TYPE_A
            && let Ok(octets) = <[u8; 4]>::try_from(record.rdata)
        {
            out.push(IpAddr::V4(Ipv4Addr::from(octets)));
        } else if record.rtype == TYPE_AAAA
            && let Ok(octets) = <[u8; 16]>::try_from(record.rdata)
        {
            out.push(IpAddr::V6(Ipv6Addr::from(octets)));
        }
    }
    out
}

/// Extracts `TXT` records and their minimum TTL from a DNS wire-format response.
/// Returns `Some(TxtAnswer::default())` on NXDOMAIN (RCODE 3) and `None` on malformed packets or other errors.
pub fn parse_txt(message: &[u8]) -> Option<TxtAnswer> {
    let (rcode, records) = parse_answer_records(message)?;
    if rcode == 3 {
        return Some(TxtAnswer::default());
    }
    if rcode != 0 {
        return None;
    }
    let mut answer = TxtAnswer::default();
    let mut min_ttl: Option<u32> = None;
    for record in records {
        if record.rclass != CLASS_IN || record.rtype != TYPE_TXT {
            continue;
        }
        let mut joined = Vec::new();
        let mut cursor = 0_usize;
        while cursor < record.rdata.len() {
            let chunk_len = usize::from(*record.rdata.get(cursor)?);
            let start = cursor.checked_add(1)?;
            let end = start.checked_add(chunk_len)?;
            let chunk = record.rdata.get(start..end)?;
            joined.extend_from_slice(chunk);
            cursor = end;
        }
        answer.records.push(joined);
        min_ttl = Some(min_ttl.map_or(record.ttl, |current| current.min(record.ttl)));
    }
    answer.ttl = min_ttl.unwrap_or(0);
    Some(answer)
}

struct AnswerRecord<'a> {
    rtype: u16,
    rclass: u16,
    ttl: u32,
    rdata: &'a [u8],
}

fn parse_answer_records(message: &[u8]) -> Option<(u8, Vec<AnswerRecord<'_>>)> {
    if message.len() < HEADER_LEN {
        return None;
    }
    let flags = read_u16(message, 2)?;
    // Must be a standard query response (QR = 1, OPCODE = 0).
    if flags & 0x8000 == 0 || flags & 0x7800 != 0 {
        return None;
    }
    let rcode = u8::try_from(flags & 0x000F).ok()?;
    let qdcount = read_u16(message, 4)?;
    let ancount = read_u16(message, 6)?;

    let mut offset = HEADER_LEN;
    for _ in 0..qdcount {
        offset = skip_name(message, offset)?;
        offset = offset.checked_add(4)?;
        if offset > message.len() {
            return None;
        }
    }

    let mut records = Vec::new();
    for _ in 0..ancount {
        offset = skip_name(message, offset)?;
        let rtype = read_u16(message, offset)?;
        let rclass = read_u16(message, offset.checked_add(2)?)?;
        let ttl = read_u32(message, offset.checked_add(4)?)?;
        let rdlen = usize::from(read_u16(message, offset.checked_add(8)?)?);
        let rdata_start = offset.checked_add(10)?;
        let rdata_end = rdata_start.checked_add(rdlen)?;
        let rdata = message.get(rdata_start..rdata_end)?;
        records.push(AnswerRecord { rtype, rclass, ttl, rdata });
        offset = rdata_end;
    }
    Some((rcode, records))
}

fn skip_name(message: &[u8], mut offset: usize) -> Option<usize> {
    // At most 128 labels can fit in a 255-byte domain name; guard against crafted packets.
    for _ in 0..=128 {
        let tag = *message.get(offset)?;
        if tag == 0 {
            return offset.checked_add(1);
        }
        match tag & 0xC0 {
            0xC0 => {
                // Compression pointer: 2 bytes; verify the second byte exists.
                let end = offset.checked_add(2)?;
                if end > message.len() {
                    return None;
                }
                return Some(end);
            }
            0x00 => {
                let next = offset.checked_add(1)?.checked_add(usize::from(tag))?;
                if next > message.len() {
                    return None;
                }
                offset = next;
            }
            _ => return None,
        }
    }
    None
}

fn read_u16(message: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let bytes: [u8; 2] = message.get(at..end)?.try_into().ok()?;
    Some(u16::from_be_bytes(bytes))
}

fn read_u32(message: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let bytes: [u8; 4] = message.get(at..end)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes))
}

/// Sends a single RFC 8484 DoH `GET` query for `name` and `qtype` over `routes`.
pub async fn query(routes: &Routes, doh_url: &str, name: &str, qtype: u16, timeout: Duration) -> io::Result<Vec<u8>> {
    if !is_valid_doh_url(doh_url) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("invalid DoH URL: {doh_url}")));
    }
    let wire = build_query(name, qtype)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("invalid DNS host name: {name}")))?;
    let encoded = BASE64URL_NOPAD.encode(&wire);
    let mut url = Url::parse(doh_url.trim())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("invalid DoH URL: {e}")))?;
    url.query_pairs_mut().append_pair("dns", &encoded);

    let deadline = Instant::now().checked_add(timeout).unwrap_or_else(Instant::now);
    let client = http_route::client(routes)?;
    let mut response = within(deadline, client.get(url).header(ACCEPT, DNS_MESSAGE_MEDIA_TYPE).send())
        .await?
        .map_err(http_failure)?;
    let status = response.status();
    if status != StatusCode::OK {
        return Err(io::Error::other(format!("DoH server returned HTTP {}", status.as_u16())));
    }
    let mut body = Vec::new();
    while let Some(chunk) = within(deadline, response.chunk()).await?.map_err(http_failure)? {
        if body.len().saturating_add(chunk.len()) > MAX_REPLY_BYTES {
            return Err(io::Error::other("DoH response exceeded the 64 KiB limit"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Resolves `A` and `AAAA` records for `name` in parallel via DoH over `routes`.
pub async fn lookup(routes: &Routes, doh_url: &str, name: &str, timeout: Duration) -> io::Result<Vec<IpAddr>> {
    let (res_a, res_aaaa) =
        tokio::join!(query(routes, doh_url, name, TYPE_A, timeout), query(routes, doh_url, name, TYPE_AAAA, timeout),);
    let mut addresses = Vec::new();
    let mut first_error = None;
    let mut any_ok = false;
    for result in [res_a, res_aaaa] {
        match result {
            Ok(body) => {
                any_ok = true;
                for ip in parse_addresses(&body) {
                    if !addresses.contains(&ip) {
                        addresses.push(ip);
                    }
                }
            }
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }
    if any_ok { Ok(addresses) } else { Err(first_error.unwrap_or_else(|| io::Error::other("DoH lookup failed"))) }
}

/// Resolves `host:port` using DoH over `routes` when a proxy with DoH is enabled and `host` is not a local name;
/// otherwise uses the system resolver. IP literals are returned immediately without any lookup.
///
/// When DoH is active for a non-local name, a DoH failure returns an error rather than silently falling back to the
/// system DNS resolver.
pub async fn resolve_host(host: &str, port: u16, routes: &Routes) -> io::Result<Vec<SocketAddr>> {
    let trimmed = host.trim();
    let bare = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(trimmed);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let proxy = routes.proxy();
    if proxy.uses_doh() && !is_local_name(trimmed) {
        let addresses = lookup(routes, &proxy.doh_url, trimmed, DEFAULT_TIMEOUT).await?;
        if addresses.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("DoH returned no addresses for {trimmed}")));
        }
        return Ok(addresses.into_iter().map(|ip| SocketAddr::new(ip, port)).collect());
    }
    let resolved = tokio::net::lookup_host((trimmed, port)).await?;
    Ok(resolved.collect())
}

async fn within<T>(deadline: Instant, work: impl Future<Output = T>) -> io::Result<T> {
    let timed_out = || io::Error::new(io::ErrorKind::TimedOut, "DoH query timed out");
    if Instant::now() >= deadline {
        return Err(timed_out());
    }
    tokio::time::timeout_at(deadline, work).await.map_err(|_| timed_out())
}

fn http_failure(err: reqwest::Error) -> io::Error {
    if err.is_timeout() {
        io::Error::new(io::ErrorKind::TimedOut, "DoH query timed out")
    } else {
        io::Error::other(format!("DoH request failed: {err}"))
    }
}
