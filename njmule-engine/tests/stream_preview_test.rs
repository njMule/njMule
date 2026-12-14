// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for HTTP Range preview streaming, scoped `StreamTokenStore`, MIME sniffing, and `PartFile` download seeking.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use njmule_engine::api::download_info::PreviewTarget;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::files::hash::ed2k;
use njmule_engine::files::part_file::{PartFile, SEEK_PRIORITY_TTL};
use njmule_engine::net::http_route;
use njmule_engine::remote::control_endpoint::ControlEndpoint;
use njmule_engine::remote::remote_api::{self, Caller, StreamScope, StreamTokenOnly};
use njmule_engine::remote::stream_tokens::{
    ByteRange, MAX_PER_SCOPE, ParsedRange, StreamTokenStore, detect_mime, is_preview_stream_request,
    mime_from_extension, parse_byte_range, sniff_magic,
};
use rand::SeedableRng;
use rand::rngs::StdRng;
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

use crate::fake_engine::{FakeEngine, HASH};

#[test]
fn should_mint_check_expire_evict_and_revoke_stream_tokens() {
    let origin = Instant::now();
    let elapsed_secs = Arc::new(AtomicU64::new(0));
    let clock_secs = Arc::clone(&elapsed_secs);
    let store =
        StreamTokenStore::with_clock(Arc::new(move || origin + Duration::from_secs(clock_secs.load(Ordering::SeqCst))));

    // Evicts oldest past MAX_PER_SCOPE.
    let mut tokens = Vec::new();
    for _ in 0..(MAX_PER_SCOPE + 2) {
        tokens.push(store.mint("session-a", Duration::from_secs(60)));
    }
    assert_eq!(store.count("session-a"), MAX_PER_SCOPE);
    assert_eq!(store.check(&tokens[0]), None);
    assert_eq!(store.check(&tokens[1]), None);
    assert_eq!(store.check(&tokens[2]).as_deref(), Some("session-a"));

    // Activity refreshes idle TTL; advancing past TTL expires idle tokens.
    elapsed_secs.store(50, Ordering::SeqCst);
    assert_eq!(store.check(&tokens[2]).as_deref(), Some("session-a"));
    elapsed_secs.store(90, Ordering::SeqCst);
    assert_eq!(store.check(&tokens[2]).as_deref(), Some("session-a"));
    assert_eq!(store.check(&tokens[3]), None);

    // Revoking a scope drops all remaining tokens for that scope only.
    let other = store.mint("session-b", Duration::from_secs(60));
    store.touch_scope("session-b");
    store.revoke_scope("session-a");
    assert_eq!(store.count("session-a"), 0);
    assert_eq!(store.check(&other).as_deref(), Some("session-b"));
    assert_eq!(store.check(""), None);
    store.clear();
    assert_eq!(store.count("session-b"), 0);
}

#[test]
fn should_parse_http_byte_ranges_and_sniff_media_mime_types() {
    assert_eq!(parse_byte_range("bytes=0-9", 100), ParsedRange::Partial(ByteRange { start: 0, end: 9 }));
    assert_eq!(parse_byte_range("bytes=90-500", 100), ParsedRange::Partial(ByteRange { start: 90, end: 99 }));
    assert_eq!(parse_byte_range("bytes=25-", 100), ParsedRange::Partial(ByteRange { start: 25, end: 99 }));
    assert_eq!(parse_byte_range("bytes=-10", 100), ParsedRange::Partial(ByteRange { start: 90, end: 99 }));
    assert_eq!(parse_byte_range("bytes=-500", 100), ParsedRange::Partial(ByteRange { start: 0, end: 99 }));
    assert_eq!(parse_byte_range("bytes=100-110", 100), ParsedRange::Unsatisfiable);
    assert_eq!(parse_byte_range("bytes=50-40", 100), ParsedRange::Unsatisfiable);
    assert_eq!(parse_byte_range("bytes=-0", 100), ParsedRange::Unsatisfiable);
    assert_eq!(parse_byte_range("bytes=0-1", 0), ParsedRange::Unsatisfiable);
    assert_eq!(parse_byte_range("bytes=0-1, 4-5", 100), ParsedRange::Full);
    assert_eq!(parse_byte_range("items=0-1", 100), ParsedRange::Full);

    assert_eq!(sniff_magic(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00"), Some("video/mp4"));
    assert_eq!(sniff_magic(b"\x00\x00\x00\x18ftypqt  \x00\x00\x02\x00"), Some("video/quicktime"));
    assert_eq!(sniff_magic(b"\x00\x00\x00\x18ftypM4A \x00\x00\x02\x00"), Some("audio/mp4"));
    assert_eq!(sniff_magic(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01matroska"), Some("video/x-matroska"));
    assert_eq!(sniff_magic(b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81\x01webm"), Some("video/webm"));
    assert_eq!(sniff_magic(b"RIFF\x00\x00\x00\x00AVI LIST"), Some("video/x-msvideo"));
    assert_eq!(sniff_magic(b"RIFF\x00\x00\x00\x00WAVEfmt "), Some("audio/wav"));
    assert_eq!(sniff_magic(b"fLaC\x00\x00\x00\x22"), Some("audio/flac"));
    assert_eq!(sniff_magic(b"OggS\x00\x02"), Some("application/ogg"));
    assert_eq!(sniff_magic(b"ID3\x03\x00\x00"), Some("audio/mpeg"));
    assert_eq!(sniff_magic(b"FLV\x01\x05"), Some("video/x-flv"));
    assert_eq!(sniff_magic(b"plain text"), None);

    assert_eq!(mime_from_extension("clip.mp4"), "video/mp4");
    assert_eq!(mime_from_extension("clip.mkv"), "video/x-matroska");
    assert_eq!(mime_from_extension("clip.webm"), "video/webm");
    assert_eq!(mime_from_extension("clip.avi"), "video/x-msvideo");
    assert_eq!(mime_from_extension("clip.mov"), "video/quicktime");
    assert_eq!(mime_from_extension("clip.wmv"), "video/x-ms-wmv");
    assert_eq!(mime_from_extension("clip.mpeg"), "video/mpeg");
    assert_eq!(mime_from_extension("clip.ts"), "video/mp2t");
    assert_eq!(mime_from_extension("clip.flv"), "video/x-flv");
    assert_eq!(mime_from_extension("clip.ogv"), "video/ogg");
    assert_eq!(mime_from_extension("song.mp3"), "audio/mpeg");
    assert_eq!(mime_from_extension("song.flac"), "audio/flac");
    assert_eq!(mime_from_extension("song.ogg"), "audio/ogg");
    assert_eq!(mime_from_extension("song.opus"), "audio/opus");
    assert_eq!(mime_from_extension("song.m4a"), "audio/mp4");
    assert_eq!(mime_from_extension("song.aac"), "audio/aac");
    assert_eq!(mime_from_extension("song.wav"), "audio/wav");
    assert_eq!(mime_from_extension("song.wma"), "audio/x-ms-wma");
    assert_eq!(mime_from_extension("readme.bin"), "application/octet-stream");

    assert!(is_preview_stream_request(&format!("/api/v1/downloads/{HASH}/preview"), Some("token=abc123")));
    assert!(is_preview_stream_request(&format!("/api/v1/shared/{HASH}/preview"), Some("token=abc123")));
    assert!(!is_preview_stream_request(&format!("/api/v1/downloads/{HASH}/preview"), None));
    assert!(!is_preview_stream_request(&format!("/api/v1/downloads/{HASH}/data"), Some("token=abc123")));
}

#[test]
fn should_prioritize_seek_range_blocks_in_part_file_until_ttl_expires() {
    let dir = TempDir::new().unwrap();
    let size = ed2k::PARTSIZE * 3 + 1024;
    let mut part = PartFile::create(1, dir.path(), "movie.mkv", size, [0x42; 16], None, Vec::new()).unwrap();
    let source_parts = vec![true; part.part_count()];
    let mut rng = StdRng::seed_from_u64(7);

    // Seek into the middle of part 2 (offset 2*PARTSIZE + 500_000 .. +600_000).
    let seek_start = ed2k::part_start(2) + 500_000;
    let seek_end = seek_start + 100_000;
    let now = Instant::now();
    part.set_seek_range(seek_start, seek_end, now);
    assert!(!part.is_range_available(seek_start, seek_end));
    assert_eq!(part.active_seek(now), Some((seek_start, seek_end)));
    assert_eq!(part.active_seek(now + SEEK_PRIORITY_TTL), None);

    // Next requested blocks must come directly from part 2 overlapping [seek_start, seek_end].
    let blocks = part.next_blocks(&source_parts, 2, &mut rng);
    assert!(!blocks.is_empty());
    assert!(blocks[0].start >= seek_start && blocks[0].start <= seek_end, "got {:?}", blocks[0]);

    // Once written to disk, is_range_available reports true.
    part.written(seek_start, seek_end + 1);
    assert!(part.is_range_available(seek_start, seek_end));
}

#[tokio::test]
async fn should_serve_full_and_partial_range_preview_streams_with_scoped_token() {
    let dir = TempDir::new().unwrap();
    let file_path = dir.path().join("clip.mp4");
    let mut payload = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00".to_vec();
    payload.extend_from_slice(&vec![0x5Au8; 400]);
    std::fs::write(&file_path, &payload).unwrap();
    assert_eq!(detect_mime(&file_path, "clip.mp4"), "video/mp4");

    let engine = FakeEngine::new(dir.path());
    engine.with(|fake| {
        fake.preview_target = Some(PreviewTarget {
            path: file_path.clone(),
            name: "clip.mp4".to_owned(),
            size: u64::try_from(payload.len()).unwrap(),
            complete: true,
        });
    });

    let (_stop, closing) = watch::channel(false);
    let tokens = StreamTokenStore::new();
    let app = remote_api::router_with_tokens(engine, None, closing, None, None, tokens.clone());

    // Mint a stream link as admin.
    let mut mint_req =
        Request::builder().method("GET").uri(format!("/downloads/{HASH}/preview-link")).body(Body::empty()).unwrap();
    mint_req.extensions_mut().insert(Caller::Admin);
    mint_req.extensions_mut().insert(StreamScope("sess-1".to_owned()));
    let mint_res = app.clone().oneshot(mint_req).await.unwrap();
    assert_eq!(mint_res.status(), StatusCode::OK);
    let mint_bytes = axum::body::to_bytes(mint_res.into_body(), 16 * 1024).await.unwrap();
    let mint_json: serde_json::Value = serde_json::from_slice(&mint_bytes).unwrap();
    let token = mint_json["token"].as_str().unwrap().to_owned();

    // Guest cannot mint preview links.
    let mut guest_req =
        Request::builder().method("GET").uri(format!("/downloads/{HASH}/preview-link")).body(Body::empty()).unwrap();
    guest_req.extensions_mut().insert(Caller::Guest);
    let guest_res = app.clone().oneshot(guest_req).await.unwrap();
    assert_eq!(guest_res.status(), StatusCode::FORBIDDEN);

    // Token-only request with wrong token is rejected with 401.
    let mut bad_req = Request::builder()
        .method("GET")
        .uri(format!("/downloads/{HASH}/preview?token=wrong"))
        .body(Body::empty())
        .unwrap();
    bad_req.extensions_mut().insert(StreamTokenOnly);
    let bad_res = app.clone().oneshot(bad_req).await.unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNAUTHORIZED);

    // Valid token + Range returns 206 Partial Content with exact bytes and headers.
    let mut range_req = Request::builder()
        .method("GET")
        .uri(format!("/downloads/{HASH}/preview?token={token}"))
        .header(header::RANGE, "bytes=10-29")
        .body(Body::empty())
        .unwrap();
    range_req.extensions_mut().insert(StreamTokenOnly);
    let range_res = app.clone().oneshot(range_req).await.unwrap();
    assert_eq!(range_res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(range_res.headers().get(header::ACCEPT_RANGES).unwrap(), "bytes");
    assert_eq!(range_res.headers().get(header::CONTENT_TYPE).unwrap(), "video/mp4");
    assert_eq!(range_res.headers().get(header::CONTENT_RANGE).unwrap(), &format!("bytes 10-29/{}", payload.len()));
    assert_eq!(range_res.headers().get(header::CONTENT_LENGTH).unwrap(), "20");
    let slice = axum::body::to_bytes(range_res.into_body(), 16 * 1024).await.unwrap();
    assert_eq!(&slice[..], &payload[10..30]);

    // Unsatisfiable range returns 416 with Content-Range: bytes */total.
    let mut oob_req = Request::builder()
        .method("GET")
        .uri(format!("/shared/{HASH}/preview?token={token}"))
        .header(header::RANGE, "bytes=99999-100000")
        .body(Body::empty())
        .unwrap();
    oob_req.extensions_mut().insert(StreamTokenOnly);
    let oob_res = app.clone().oneshot(oob_req).await.unwrap();
    assert_eq!(oob_res.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(oob_res.headers().get(header::CONTENT_RANGE).unwrap(), &format!("bytes */{}", payload.len()));

    // Revoking the session scope invalidates the token immediately.
    tokens.revoke_scope("sess-1");
    let mut revoked_req = Request::builder()
        .method("GET")
        .uri(format!("/downloads/{HASH}/preview?token={token}"))
        .body(Body::empty())
        .unwrap();
    revoked_req.extensions_mut().insert(StreamTokenOnly);
    let revoked_res = app.oneshot(revoked_req).await.unwrap();
    assert_eq!(revoked_res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn should_wait_for_seek_blocks_when_download_seeking_is_enabled() {
    let dir = TempDir::new().unwrap();
    let file_path = dir.path().join("001.part");
    let payload = vec![0x33u8; 256];
    std::fs::write(&file_path, &payload).unwrap();

    let ready = Arc::new(AtomicBool::new(false));
    let engine = FakeEngine::new(dir.path());
    engine.with(|fake| {
        fake.preferences.download_seeking = true;
        fake.preview_target =
            Some(PreviewTarget { path: file_path.clone(), name: "stream.mkv".to_owned(), size: 256, complete: false });
        fake.seek_ready = Some(Arc::clone(&ready));
    });

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine, None, closing, None, None);

    // Flip seek_ready to true after 300 ms while the HTTP Range request is waiting.
    let flipper = Arc::clone(&ready);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        flipper.store(true, Ordering::SeqCst);
    });

    let mut req = Request::builder()
        .method("GET")
        .uri(format!("/downloads/{HASH}/preview"))
        .header(header::RANGE, "bytes=100-149")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(Caller::Admin);
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    let bytes = axum::body::to_bytes(res.into_body(), 16 * 1024).await.unwrap();
    assert_eq!(bytes.len(), 50);
    assert!(bytes.iter().all(|&b| b == 0x33));
}

#[tokio::test]
async fn should_serve_shared_preview_over_control_endpoint_and_return_503_when_seeking_is_off() {
    let dir = TempDir::new().unwrap();
    let file_path = dir.path().join("track.flac");
    let mut payload = b"fLaC\x00\x00\x00\x22".to_vec();
    payload.extend_from_slice(&[0x77u8; 120]);
    std::fs::write(&file_path, &payload).unwrap();

    let engine = FakeEngine::new(dir.path());
    engine.with(|fake| {
        fake.preview_target = Some(PreviewTarget {
            path: file_path.clone(),
            name: "track.flac".to_owned(),
            size: u64::try_from(payload.len()).unwrap(),
            complete: false,
        });
        fake.seek_ready = Some(Arc::new(AtomicBool::new(false)));
    });

    let endpoint = ControlEndpoint::start(engine.clone(), None).await.unwrap();
    let client = http_route::lan_client(Duration::from_secs(5)).unwrap();

    // Mint shared preview link using bearer token.
    let link_res = client
        .get(format!("{}/shared/{HASH}/preview-link", endpoint.url()))
        .header(header::AUTHORIZATION, format!("Bearer {}", endpoint.token()))
        .send()
        .await
        .unwrap();
    assert_eq!(link_res.status(), StatusCode::OK);
    let link_bytes = link_res.bytes().await.unwrap();
    let link_json: serde_json::Value = serde_json::from_slice(&link_bytes).unwrap();
    let path = link_json["path"].as_str().unwrap();
    let base = endpoint.url().strip_suffix("/api/v1").unwrap();

    // Unauthenticated player fetches full shared stream via ?token= only (200 OK).
    let full_res = client.get(format!("{base}{path}")).send().await.unwrap();
    assert_eq!(full_res.status(), StatusCode::OK);
    assert_eq!(full_res.headers().get(header::CONTENT_TYPE).unwrap(), "audio/flac");
    let full_bytes = full_res.bytes().await.unwrap();
    assert_eq!(&full_bytes[..], &payload[..]);

    // Unfinished download when download.seeking=false returns 503 with Retry-After.
    let dl_path = path.replace("/shared/", "/downloads/");
    let unavail = client.get(format!("{base}{dl_path}")).send().await.unwrap();
    assert_eq!(unavail.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavail.headers().get(header::RETRY_AFTER).unwrap(), "5");

    endpoint.stop().await;

    // Exercise Engine::preview_target and Engine::seek_download directly on a real Engine instance.
    let eng_dir = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(&eng_dir.path().join("njmule")).unwrap();
    std::fs::create_dir_all(&dirs.config).unwrap();
    std::fs::write(
        dirs.config.join("njmule.properties"),
        "net.ed2k.enabled=false\nnet.kad.enabled=false\nnet.autoConnect=false\nnet.upnp=false\n",
    )
    .unwrap();
    let real = Engine::start(dirs).await.unwrap();
    assert!(real.preview_target([0x11; 16], false).await.is_none());
    assert!(real.preview_target([0x11; 16], true).await.is_none());
    assert!(real.seek_download([0x11; 16], 0, 10).await.is_none());
    real.stop().await;
}
