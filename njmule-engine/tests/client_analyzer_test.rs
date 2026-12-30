// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for the optional behavioural `ClientAnalyzer`: scoring formula, deficit cap, flag hold,
//! SUI-gated session merging, atomic persistence & pruning, `UploadManager` queue integration,
//! and REST API exposure.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::hash::ed2k;
use njmule_engine::files::shared_files::SharedFile;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle};
use njmule_engine::persist::preferences_codec;
use njmule_engine::protocol::ed2k::client_messages;
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::packet::frame_limits;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::remote::api_json;
use njmule_engine::remote::remote_api::{self, Caller};
use njmule_engine::upload::client_analyzer::{
    AnalyzerReason, AnalyzerRecord, CHUNK_UNIT, CORRUPT_SENDER_TTL_SECS, ClientAnalyzer, FAILED_UPLOAD_CONNECTED_ONLY,
    FILE_NAME, FLAG_FILE_FAKER, FLAG_HOLD_SECS, FLAG_UDP_FNF_FAKER, RETENTION_SECS, SCORE_MAX, SCORE_MIN,
    SCORE_NEUTRAL,
};
use njmule_engine::upload::credits::{self, Credits};
use njmule_engine::upload::upload_manager::{self, UploadManager};
use njmule_engine::upload::uploadable::Uploadable;
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::{mpsc, watch};
use tower::ServiceExt;

fn hash_of(seed: u8) -> [u8; 16] {
    let mut hash = [0u8; 16];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = seed.wrapping_add(u8::try_from(i).unwrap_or(0));
    }
    hash
}

fn make_hello(seed: u8, port: u16) -> Hello {
    Hello::of(
        hash_of(seed),
        0x0102_0300 + u32::from(seed),
        port,
        &Ours { nick: &format!("peer-{seed}"), udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
        0,
        0,
    )
}

fn make_link(id: u64, ip: IpAddr, port: u16, events: &mpsc::UnboundedSender<LinkEvent>) -> LinkHandle {
    let (duplex_a, _duplex_b) = tokio::io::duplex(4096);
    let (reader, writer) = tokio::io::split(duplex_a);
    let conn = TcpConnection::new(
        FrameReader::new(reader, None),
        FrameWriter::new(writer, None),
        SocketAddr::new(ip, port),
        None,
        false,
        frame_limits::client,
    );
    peer_link::start(id, conn, events.clone())
}

fn given_temp_dirs() -> (TempDir, AppDirectories) {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    (temp, dirs)
}

#[test]
fn should_score_every_behavioural_signal_with_deficit_cap_and_flag_hold() {
    let now = 1_800_000_000u64;
    let mut rec = AnalyzerRecord::new(now);
    assert!((rec.score(false) - SCORE_NEUTRAL).abs() < 1e-9);
    assert!(!rec.is_worth_keeping());

    // Fast reask: 3 reasks at 10 min avg (10 + 5 < 29 min) -> -0.025 * 3 = -0.075.
    rec.reask_count = 3;
    rec.reask_interval_sum_secs = 3 * 600;
    assert!(rec.is_fast_reasker());
    assert!((rec.score(false) - 0.925).abs() < 1e-6);

    // Normal reasks (25 min avg: 25 + 5 >= 29 min) are not penalized.
    rec.reask_interval_sum_secs = 3 * (25 * 60);
    assert!(!rec.is_fast_reasker());
    assert!((rec.score(false) - SCORE_NEUTRAL).abs() < 1e-9);

    // XS spam (> 3 refused) + XS exploit (> 10 sent and > 3 * answers) + chat spam + failed downloads.
    let mut bad = AnalyzerRecord::new(now);
    bad.chat_spam_count = 2; // -0.05
    bad.fast_xs_requests = 4; // -0.10
    bad.xs_requests_sent = 12;
    bad.xs_answers_received = 2; // -0.50
    bad.failed_download_sessions = 3; // -0.30
    bad.set_flag(FLAG_FILE_FAKER, now); // -0.50
    bad.set_flag(FLAG_UDP_FNF_FAKER, now); // -0.50
    bad.failed_upload_sessions = FAILED_UPLOAD_CONNECTED_ONLY + 1;
    assert!(bad.requires_connected_slot());
    // Clamped to SCORE_MIN.
    assert!((bad.score(false) - SCORE_MIN).abs() < 1e-9);

    let reasons = bad.reasons(true);
    for expected in [
        AnalyzerReason::CorruptSender,
        AnalyzerReason::XsSpam,
        AnalyzerReason::XsExploit,
        AnalyzerReason::FileFaker,
        AnalyzerReason::UdpFnfFaker,
        AnalyzerReason::FailedDownloads,
        AnalyzerReason::FailedUploads,
        AnalyzerReason::ChatSpam,
    ] {
        assert!(reasons.contains(&expected), "missing reason {expected:?}");
        assert!(!expected.code().is_empty());
    }

    // Flag hold: cannot clear before 2 hours, clears at >= 2 hours.
    assert!(!bad.clear_flag(FLAG_FILE_FAKER, now + FLAG_HOLD_SECS - 1));
    assert!(bad.has_flag(FLAG_FILE_FAKER));
    assert!(bad.clear_flag(FLAG_FILE_FAKER, now + FLAG_HOLD_SECS));
    assert!(!bad.has_flag(FLAG_FILE_FAKER));

    // Transfer balance: positive chunks reward up to SCORE_MAX; deficit capped at -(1 - got/sent).
    let mut generous = AnalyzerRecord::new(now);
    generous.downloaded_weighted = CHUNK_UNIT * 150;
    generous.uploaded_weighted = CHUNK_UNIT;
    assert!((generous.score(true) - SCORE_MAX).abs() < 1e-9);
    assert!(generous.reasons(false).contains(&AnalyzerReason::PositiveRatio));
    // When has_needed_parts is false, balance does not apply.
    assert!((generous.score(false) - SCORE_NEUTRAL).abs() < 1e-9);

    let mut leecher = AnalyzerRecord::new(now);
    leecher.downloaded_weighted = CHUNK_UNIT * 5;
    leecher.uploaded_weighted = CHUNK_UNIT * 20; // raw deficit = -1.5, cap = -(1 - 5/20) = -0.75 => 1.0 - 0.75 = 0.25
    assert!((leecher.score(true) - 0.25).abs() < 1e-6);
}

#[test]
fn should_gate_updates_by_sui_and_persist_with_retention_and_pruning() {
    let temp = TempDir::new().unwrap();
    let now = 1_800_000_000u64;
    let mut analyzer = ClientAnalyzer::load(temp.path(), false, now);
    assert!(!analyzer.is_enabled());

    let h_untrusted = hash_of(1);
    let h_discarded = hash_of(2);
    let h_seeded = hash_of(3);
    let h_corrupt = hash_of(4);
    let h_neutral = hash_of(5);

    // Untrusted updates stay in temporary session until merge_verified.
    analyzer.record_file_faker(h_untrusted, false, now);
    analyzer.record_reask(h_untrusted, false, 120, now);
    analyzer.record_reask(h_untrusted, false, 120, now);
    analyzer.record_reask(h_untrusted, false, 120, now);
    assert!(analyzer.get(&h_untrusted).is_none());

    // Disabled analyzer always returns neutral 1.0 and no summary.
    analyzer.merge_verified(h_untrusted, now);
    assert!(analyzer.get(&h_untrusted).is_some());
    assert!((analyzer.score_factor(&h_untrusted, true, false) - SCORE_NEUTRAL).abs() < 1e-9);
    assert!(analyzer.summary(&h_untrusted, false, now).is_none());

    // Enabling reveals score and reasons.
    analyzer.set_enabled(true);
    let factor = analyzer.score_factor(&h_untrusted, true, false);
    assert!(factor < 0.5, "expected penalized factor, got {factor}");
    // Untrusted lookup still returns neutral 1.0.
    assert!((analyzer.score_factor(&h_untrusted, false, false) - SCORE_NEUTRAL).abs() < 1e-9);
    let summary = analyzer.summary(&h_untrusted, false, now).unwrap();
    assert!(summary.score_milli < 500);
    assert!(summary.reasons.contains(&AnalyzerReason::FileFaker));
    assert!(summary.reasons.contains(&AnalyzerReason::FastReask));

    // Discarded unverified session never touches persistent records.
    analyzer.record_chat_spam(h_discarded, false, now);
    analyzer.discard_session(&h_discarded);
    analyzer.merge_verified(h_discarded, now);
    assert!(analyzer.get(&h_discarded).is_none());

    // Seed from credits + weighted download/upload tracking.
    analyzer.seed_from_credits(h_seeded, CHUNK_UNIT * 2, CHUNK_UNIT * 6, now);
    analyzer.record_download_bytes(h_seeded, true, ed2k::PARTSIZE, true, true, now);
    analyzer.record_upload_bytes(h_seeded, true, ed2k::PARTSIZE, true, now);
    analyzer.record_xs_request_sent(h_seeded, true, now);
    analyzer.record_xs_answer_received(h_seeded, true, now);
    analyzer.record_udp_fnf_faker(h_seeded, true, now);
    analyzer.record_failed_download(h_seeded, true, now);

    // Neutral entry (below 1 chunk, no penalties) gets pruned on save.
    analyzer.record_upload_bytes(h_neutral, true, 1024, false, now);

    // Corrupt sender remembered for 60 days.
    analyzer.record_corrupt_sender(h_corrupt, now);
    assert!(analyzer.is_corrupt_sender(&h_corrupt, now));
    let corrupt_summary = analyzer.summary(&h_corrupt, false, now).unwrap();
    assert_eq!(corrupt_summary.score_milli, 10);
    assert_eq!(corrupt_summary.reasons, vec![AnalyzerReason::CorruptSender]);

    analyzer.save(now).unwrap();
    assert!(temp.path().join(FILE_NAME).exists());

    // Reload round-trip preserves worth-keeping records and corrupt senders, dropping neutral record.
    let mut reloaded = ClientAnalyzer::load(temp.path(), true, now + 100);
    assert_eq!(reloaded.record_count(), 2);
    assert_eq!(reloaded.corrupt_sender_count(), 1);
    assert!(reloaded.get(&h_untrusted).is_some());
    assert!(reloaded.get(&h_seeded).is_some());
    assert!(reloaded.get(&h_neutral).is_none());
    assert!(reloaded.is_corrupt_sender(&h_corrupt, now + 100));

    // Corrupt sender expires after 60 days; regular records expire after 150 days.
    assert!(!reloaded.is_corrupt_sender(&h_corrupt, now + CORRUPT_SENDER_TTL_SECS + 1));
    let removed = reloaded.prune(now + RETENTION_SECS + 1);
    assert_eq!(removed, 3);
    assert_eq!(reloaded.record_count(), 0);
    assert_eq!(reloaded.corrupt_sender_count(), 0);

    // Corrupt file falls back cleanly to an empty analyzer.
    fs::write(temp.path().join(FILE_NAME), b"BAD!").unwrap();
    assert_eq!(ClientAnalyzer::load(temp.path(), true, now).record_count(), 0);
}

#[tokio::test]
async fn should_apply_behavioural_score_and_connected_only_slot_in_upload_manager() {
    let dir = TempDir::new().unwrap();
    let (reads_tx, _reads_rx) = mpsc::unbounded_channel();
    let (events_tx, _events_rx) = mpsc::unbounded_channel();
    let credits = Credits::load(dir.path(), credits::system_clock());
    let settings = upload_manager::Settings {
        max_upload_kibps: 0,
        upload_capacity_kibps: 0,
        max_slots: 1,
        slot_speed_kibps: 0,
        queue_size: 100,
        save_wait_time: false,
        obfuscation: false,
        friend_slot: None,
    };
    let mut manager = UploadManager::new(reads_tx, credits, settings);
    let file_hash = hash_of(0x40);
    let data_path = dir.path().join("sample.bin");
    fs::write(&data_path, vec![0u8; 4096]).unwrap();

    let find = |file: &[u8; 16]| {
        if *file == file_hash {
            Some(Uploadable {
                hash: file_hash,
                name: "sample.bin".to_owned(),
                size: 4096,
                part_hashes: Vec::new(),
                parts: None,
                data: data_path.clone(),
                aich_hash: None,
            })
        } else {
            None
        }
    };

    let ours = make_hello(0x01, 4662);
    let now = Instant::now();
    let visible: Option<Vec<SharedFile>> = None;
    let sources = |_file: &[u8; 16]| None;
    let req = client_messages::for_file(client::STARTUPLOADREQ, &file_hash);

    // 1. Occupy the single slot with peer A so peers B and C wait in queue.
    let link_a = make_link(10, IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)), 4662, &events_tx);
    let hello_a = make_hello(10, 4662);
    manager.received(&link_a, &hello_a, true, &req, &ours, &find, &visible, &sources, now);
    assert_eq!(manager.slot_count(), 1);

    // Peer B arrived earlier (waited longer), Peer C arrived 20 seconds later.
    let link_b = make_link(11, IpAddr::V4(Ipv4Addr::new(198, 51, 100, 11)), 4663, &events_tx);
    let hello_b = make_hello(11, 4663);
    manager.received(&link_b, &hello_b, true, &req, &ours, &find, &visible, &sources, now + Duration::from_secs(1));

    let link_c = make_link(12, IpAddr::V4(Ipv4Addr::new(198, 51, 100, 12)), 4664, &events_tx);
    let hello_c = make_hello(12, 4664);
    manager.received(&link_c, &hello_c, true, &req, &ours, &find, &visible, &sources, now + Duration::from_secs(20));

    // With ClientAnalyzer disabled, peer B ranks ahead of peer C because B waited longer.
    let t_check = now + Duration::from_secs(120);
    let now_unix = 1_800_000_000u64;
    manager.analyzer_mut().record_file_faker(hello_b.user_hash, true, now_unix);
    manager.analyzer_mut().record_udp_fnf_faker(hello_b.user_hash, true, now_unix);
    assert_eq!(manager.rank_of(&hello_b.user_hash, t_check), Some(1));
    assert_eq!(manager.rank_of(&hello_c.user_hash, t_check), Some(2));

    // Enabling ClientAnalyzer drops peer B's behavioural multiplier to 0.01, so peer C jumps to rank 1.
    manager.set_client_analyzer_enabled(true);
    assert_eq!(manager.rank_of(&hello_c.user_hash, t_check), Some(1));
    assert_eq!(manager.rank_of(&hello_b.user_hash, t_check), Some(2));

    // Connected-only restriction: after > 3 consecutive failed uploads, a disconnected peer is not called proactively.
    for _ in 0..=FAILED_UPLOAD_CONNECTED_ONLY {
        manager.analyzer_mut().record_failed_upload(hello_c.user_hash, true, now_unix);
    }
    manager.closed(link_c.id());
    manager.closed(link_b.id());
    manager.closed(link_a.id()); // frees the slot
    manager.tick(settings, &find, t_check);
    let calls = manager.take_calls();
    assert!(
        !calls.iter().any(|c| c.user_hash == hello_c.user_hash),
        "peer with >3 consecutive failed uploads should not be called while disconnected"
    );

    // Verify JSON serialization attaches analyzerScore and analyzerReasons when present.
    let mut sample = crate::api_samples::upload();
    sample.analyzer_score_milli = Some(450);
    sample.analyzer_reasons = vec!["file_faker".to_owned()];
    let json = api_json::upload(&sample);
    assert_eq!(json.get("analyzerScore").and_then(Value::as_f64), Some(0.45));
    assert_eq!(json.get("analyzerReasons").and_then(Value::as_array).map(Vec::len), Some(1));
}

#[tokio::test]
async fn should_toggle_client_analyzer_preference_via_rest_api_and_persist_file() {
    let (_temp, dirs) = given_temp_dirs();
    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    // Seed a penalized client in clientanalyzer.met before starting the engine.
    let now_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut seeded = ClientAnalyzer::load(&dirs.config, true, now_unix);
    seeded.record_file_faker(hash_of(99), true, now_unix);
    seeded.save(now_unix).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();
    assert!(!engine.preferences().client_analyzer);

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);

    // Turn upload.clientAnalyzer on through PATCH /preferences.
    let mut changes = BTreeMap::new();
    changes.insert("upload.clientAnalyzer".to_owned(), "true".to_owned());
    let mut put_req = Request::builder()
        .method(Method::PATCH)
        .uri("/preferences")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&changes).unwrap()))
        .unwrap();
    put_req.extensions_mut().insert(Caller::Admin);
    let res = app.clone().oneshot(put_req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(engine.preferences().client_analyzer);

    // GET /uploads and GET /clients/known respond cleanly with analyzer enabled.
    for uri in ["/uploads", "/clients/known"] {
        let mut req = Request::builder().uri(uri).body(Body::empty()).unwrap();
        req.extensions_mut().insert(Caller::Admin);
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(value.is_array());
    }

    engine.stop().await;
}
