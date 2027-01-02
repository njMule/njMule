// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for DNS over HTTPS (RFC 8484) wire codec, endpoint validation, local-name filtering and routed lookups.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use data_encoding::BASE64URL_NOPAD;
use njmule_engine::config::bind_interface::Binding;
use njmule_engine::config::proxy_settings::{ProxySettings, ProxyType};
use njmule_engine::net::doh_resolver::{self, DEFAULT_URL, MAX_URL_LENGTH, TYPE_A, TYPE_AAAA, TYPE_TXT, TxtAnswer};
use njmule_engine::net::routes::Routes;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[test]
fn should_validate_doh_urls_requiring_https_except_for_loopback() {
    let valid = [
        DEFAULT_URL,
        "https://dns.quad9.net/dns-query",
        "https://[2606:4700:4700::1111]/dns-query",
        "http://127.0.0.1:8053/dns-query",
        "http://localhost:8053/dns-query",
        "http://sub.localhost/dns-query",
        "http://[::1]:8053/dns-query",
    ];
    let too_long = format!("https://1.1.1.1/{}", "a".repeat(MAX_URL_LENGTH));
    let invalid = [
        "",
        "   ",
        "http://1.1.1.1/dns-query",
        "http://example.com/dns-query",
        "ftp://1.1.1.1/dns-query",
        "https://user:pass@1.1.1.1/dns-query",
        "https://user@1.1.1.1/dns-query",
        "not a url",
        too_long.as_str(),
    ];

    for url in valid {
        then_doh_url_validity_is(url, true);
    }
    for url in invalid {
        then_doh_url_validity_is(url, false);
    }
}

#[test]
fn should_treat_single_label_and_local_suffix_names_as_local() {
    let local = [
        "localhost",
        "localhost.",
        "nas",
        "printer.local",
        "router.LAN",
        "service.internal",
        "box.home.arpa",
        "app.localhost",
    ];
    let non_local = ["example.com", "server.ed2k.org.", "1.1.1.1", "127.0.0.1", "[::1]", ""];

    for name in local {
        then_local_name_is(name, true);
    }
    for name in non_local {
        then_local_name_is(name, false);
    }
}

#[test]
fn should_build_rfc8484_wire_query_and_reject_invalid_names() {
    let query = when_query_is_built("example.com.", TYPE_A).expect("valid domain query");
    then_query_header_and_question_match(
        &query,
        &[7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0],
        TYPE_A,
    );

    let idn = when_query_is_built("münchen.de", TYPE_AAAA).expect("valid IDN query");
    assert!(idn.windows(4).any(|window| window == b"xn--"), "expected punycode label in {idn:?}");

    let long_label = format!("{}.example", "a".repeat(64));
    let long_domain = format!("{}.{}.{}.{}.com", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(63));
    for bad in ["", ".", "1.1.1.1", "::1", "bad..example.com", long_label.as_str(), long_domain.as_str()] {
        assert!(when_query_is_built(bad, TYPE_A).is_none(), "expected rejection for {bad:?}");
    }
}

#[test]
fn should_parse_a_and_aaaa_answers_with_compression_pointers() {
    let question = given_dns_query("peer.example.com", TYPE_A);
    let ipv4 = Ipv4Addr::new(203, 0, 113, 42);
    let ipv6 = Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 7);
    let response = given_dns_response(
        &question,
        0,
        &[
            (5, 300, &[0xC0, 0x0C]), // CNAME ignored
            (TYPE_A, 120, &ipv4.octets()),
            (TYPE_AAAA, 60, &ipv6.octets()),
        ],
    );

    let found = doh_resolver::parse_addresses(&response);

    assert_eq!(found, vec![IpAddr::V4(ipv4), IpAddr::V6(ipv6)]);

    // Error RCODE, query packet (QR=0), and truncated packets return empty safely.
    let servfail = given_dns_response(&question, 2, &[(TYPE_A, 60, &ipv4.octets())]);
    assert!(doh_resolver::parse_addresses(&servfail).is_empty());
    assert!(doh_resolver::parse_addresses(&question).is_empty());
    for cut in 0..response.len() {
        let _ = doh_resolver::parse_addresses(&response[..cut]);
    }
}

#[test]
fn should_parse_multi_chunk_txt_answers_and_handle_nxdomain() {
    let question = given_dns_query("txt.example.com", TYPE_TXT);
    let mut rdata_first = Vec::new();
    rdata_first.push(5);
    rdata_first.extend_from_slice(b"hello");
    rdata_first.push(6);
    rdata_first.extend_from_slice(b" world");
    let mut rdata_second = Vec::new();
    rdata_second.push(3);
    rdata_second.extend_from_slice(b"v=1");

    let response = given_dns_response(&question, 0, &[(TYPE_TXT, 600, &rdata_first), (TYPE_TXT, 120, &rdata_second)]);
    let parsed = doh_resolver::parse_txt(&response).expect("valid TXT response");
    assert_eq!(parsed, TxtAnswer { records: vec![b"hello world".to_vec(), b"v=1".to_vec()], ttl: 120 });

    let nxdomain = given_dns_response(&question, 3, &[]);
    assert_eq!(doh_resolver::parse_txt(&nxdomain), Some(TxtAnswer::default()));

    let servfail = given_dns_response(&question, 2, &[]);
    assert_eq!(doh_resolver::parse_txt(&servfail), None);

    let truncated_txt = given_dns_response(&question, 0, &[(TYPE_TXT, 60, &[10, b'a', b'b'])]);
    assert_eq!(doh_resolver::parse_txt(&truncated_txt), None);
}

#[tokio::test]
async fn should_resolve_host_through_loopback_doh_endpoint_over_routes() {
    let expected_v4 = Ipv4Addr::new(198, 51, 100, 9);
    let expected_v6 = Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 9);
    let (doh_url, doh_hits) = given_mock_doh_server(Some(expected_v4), Some(expected_v6)).await;

    let routes = Routes::direct();
    let ips = doh_resolver::lookup(&routes, &doh_url, "server.example.test", Duration::from_secs(3))
        .await
        .expect("DoH lookup succeeded");

    assert_eq!(ips, vec![IpAddr::V4(expected_v4), IpAddr::V6(expected_v6)]);
    assert_eq!(doh_hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn should_route_resolve_host_through_http_proxy_when_doh_is_enabled() {
    let expected_v4 = Ipv4Addr::new(203, 0, 113, 55);
    let (proxy_port, proxy_hits) = given_mock_http_proxy_doh_responder(expected_v4).await;
    let routes = given_routes_with_http_proxy_doh(proxy_port, "http://127.0.0.1:8053/dns-query");

    let resolved = doh_resolver::resolve_host("dynamic.example.test", 4661, &routes)
        .await
        .expect("proxy DoH resolution succeeded");

    assert_eq!(resolved, vec![SocketAddr::new(IpAddr::V4(expected_v4), 4661)]);
    assert_eq!(proxy_hits.load(Ordering::SeqCst), 2, "both A and AAAA queries must pass through the proxy");
}

#[tokio::test]
async fn should_not_fall_back_to_system_dns_when_doh_fails_behind_proxy() {
    let (doh_url, _) = given_failing_doh_server().await;
    let proxy_port = given_mock_http_proxy_forwarding_to_failing().await;
    let routes = given_routes_with_http_proxy_doh(proxy_port, &doh_url);

    // Non-local name fails instead of leaking to system DNS.
    let err = doh_resolver::resolve_host("example.com", 4661, &routes).await.unwrap_err();
    assert!(err.to_string().contains("500") || err.to_string().contains("DoH"), "{err}");

    // IP literals still return immediately without touching DoH.
    let literal = doh_resolver::resolve_host("198.51.100.7", 4662, &routes).await.unwrap();
    assert_eq!(literal, vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7)), 4662)]);

    // Local names bypass DoH and resolve locally.
    let local = doh_resolver::resolve_host("localhost", 4662, &routes).await.unwrap();
    assert!(local.iter().all(|addr| addr.ip().is_loopback() && addr.port() == 4662));
}

#[tokio::test]
async fn should_look_up_the_host_of_an_address_through_doh() {
    let expected = Ipv4Addr::new(203, 0, 113, 56);
    let (proxy_port, _) = given_mock_http_proxy_doh_responder(expected).await;
    let routes = given_routes_with_http_proxy_doh(proxy_port, "http://127.0.0.1:8053/dns-query");

    let found = doh_resolver::resolve_address("node.example.test:4672", &routes).await.unwrap();

    assert_eq!(found, [SocketAddr::from((expected, 4672))]);
}

#[tokio::test]
async fn should_take_no_address_without_a_host_or_a_port() {
    for address in ["", "node.example.test", ":4672", "node.example.test:", "node.example.test:99999"] {
        let refused = doh_resolver::resolve_address(address, &Routes::direct()).await.unwrap_err();

        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput, "{address}");
    }
}

fn then_doh_url_validity_is(url: &str, expected: bool) {
    assert_eq!(doh_resolver::is_valid_doh_url(url), expected, "unexpected validity for {url:?}");
}

fn then_local_name_is(name: &str, expected: bool) {
    assert_eq!(doh_resolver::is_local_name(name), expected, "unexpected local classification for {name:?}");
}

fn when_query_is_built(name: &str, qtype: u16) -> Option<Vec<u8>> {
    doh_resolver::build_query(name, qtype)
}

fn then_query_header_and_question_match(query: &[u8], expected_qname: &[u8], expected_qtype: u16) {
    assert_eq!(&query[..12], &[0x00, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    let end_name = 12 + expected_qname.len();
    assert_eq!(&query[12..end_name], expected_qname);
    assert_eq!(&query[end_name..end_name + 2], &expected_qtype.to_be_bytes());
    assert_eq!(&query[end_name + 2..], &[0x00, 0x01]);
}

fn given_dns_query(name: &str, qtype: u16) -> Vec<u8> {
    doh_resolver::build_query(name, qtype).expect("valid query")
}

fn given_dns_response(query: &[u8], rcode: u8, answers: &[(u16, u32, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&query[..2]); // ID
    let flags: u16 = 0x8180 | u16::from(rcode & 0x0F); // QR=1, RD=1, RA=1
    out.extend_from_slice(&flags.to_be_bytes());
    out.extend_from_slice(&1_u16.to_be_bytes()); // QDCOUNT
    out.extend_from_slice(&u16::try_from(answers.len()).unwrap().to_be_bytes()); // ANCOUNT
    out.extend_from_slice(&0_u16.to_be_bytes()); // NSCOUNT
    out.extend_from_slice(&0_u16.to_be_bytes()); // ARCOUNT
    out.extend_from_slice(&query[12..]); // Question section
    for &(rtype, ttl, rdata) in answers {
        out.extend_from_slice(&[0xC0, 0x0C]); // compression pointer to question name
        out.extend_from_slice(&rtype.to_be_bytes());
        out.extend_from_slice(&1_u16.to_be_bytes()); // CLASS IN
        out.extend_from_slice(&ttl.to_be_bytes());
        out.extend_from_slice(&u16::try_from(rdata.len()).unwrap().to_be_bytes());
        out.extend_from_slice(rdata);
    }
    out
}

#[derive(Clone)]
struct MockDohState {
    ipv4: Option<Ipv4Addr>,
    ipv6: Option<Ipv6Addr>,
    hits: Arc<AtomicUsize>,
}

#[derive(Deserialize)]
struct DohParams {
    dns: String,
}

async fn given_mock_doh_server(ipv4: Option<Ipv4Addr>, ipv6: Option<Ipv6Addr>) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let state = MockDohState { ipv4, ipv6, hits: Arc::clone(&hits) };
    let app = Router::new().route("/dns-query", get(handle_doh_get)).with_state(state);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://127.0.0.1:{port}/dns-query"), hits)
}

async fn handle_doh_get(
    State(state): State<MockDohState>,
    headers: HeaderMap,
    Query(params): Query<DohParams>,
) -> (StatusCode, Vec<u8>) {
    state.hits.fetch_add(1, Ordering::SeqCst);
    let accept = headers.get("accept").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if accept != "application/dns-message" {
        return (StatusCode::NOT_ACCEPTABLE, Vec::new());
    }
    let Ok(wire) = BASE64URL_NOPAD.decode(params.dns.as_bytes()) else {
        return (StatusCode::BAD_REQUEST, Vec::new());
    };
    let qtype = extract_qtype(&wire).unwrap_or(0);
    let body = match qtype {
        TYPE_A => state.ipv4.map_or_else(
            || given_dns_response(&wire, 0, &[]),
            |ip| given_dns_response(&wire, 0, &[(TYPE_A, 60, &ip.octets())]),
        ),
        TYPE_AAAA => state.ipv6.map_or_else(
            || given_dns_response(&wire, 0, &[]),
            |ip| given_dns_response(&wire, 0, &[(TYPE_AAAA, 60, &ip.octets())]),
        ),
        _ => given_dns_response(&wire, 0, &[]),
    };
    (StatusCode::OK, body)
}

fn extract_qtype(wire: &[u8]) -> Option<u16> {
    let mut i = 12;
    while i < wire.len() {
        let len = usize::from(*wire.get(i)?);
        i += 1;
        if len == 0 {
            let bytes: [u8; 2] = wire.get(i..i + 2)?.try_into().ok()?;
            return Some(u16::from_be_bytes(bytes));
        }
        i += len;
    }
    None
}

async fn given_failing_doh_server() -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route("/dns-query", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://127.0.0.1:{port}/dns-query"), hits)
}

// Minimal HTTP proxy that intercepts plain HTTP GET requests sent via Proxy::all("http://127.0.0.1:<port>")
// and responds with RFC 8484 DNS wire answers.
async fn given_mock_http_proxy_doh_responder(ipv4: Ipv4Addr) -> (u16, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let counter = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let counter = Arc::clone(&counter);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let Ok(n) = socket.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                let req = String::from_utf8_lossy(&buf[..n]);
                let dns_param = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .and_then(|uri| uri.split_once("dns="))
                    .map(|(_, value)| value.split('&').next().unwrap_or_default())
                    .unwrap_or_default();
                let wire = BASE64URL_NOPAD.decode(dns_param.as_bytes()).unwrap_or_default();
                let qtype = extract_qtype(&wire).unwrap_or(0);
                let body = if qtype == TYPE_A {
                    given_dns_response(&wire, 0, &[(TYPE_A, 60, &ipv4.octets())])
                } else {
                    given_dns_response(&wire, 0, &[])
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    (port, hits)
}

async fn given_mock_http_proxy_forwarding_to_failing() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });
    port
}

fn given_routes_with_http_proxy_doh(proxy_port: u16, doh_url: &str) -> Routes {
    let settings = ProxySettings {
        kind: ProxyType::Http,
        host: "127.0.0.1".to_owned(),
        port: proxy_port,
        doh_enabled: true,
        doh_url: doh_url.to_owned(),
        ..ProxySettings::default()
    };
    Routes::new(move || settings.clone(), || Binding::Any)
}
