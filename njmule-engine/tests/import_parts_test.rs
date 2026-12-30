// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `import_parts` (per-part MD4 verification + cancellation), `local_copy_scan`
//! (size-first `walkdir` indexing + MD4 verification + hash set recovery), and the REST API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use md4::{Digest, Md4};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::download::import_parts::{self, ImportPartsTarget};
use njmule_engine::download::local_copy_scan;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

#[test]
fn should_import_matching_parts_and_support_cancellation_and_size_first_local_copy_scan() {
    let temp = TempDir::new().unwrap();
    let payload = vec![0x5Au8; 64 * 1024];
    let file_hash: [u8; 16] = Md4::digest(&payload).into();

    let copy_dir = temp.path().join("archive_copies");
    fs::create_dir_all(&copy_dir).unwrap();
    let decoy = copy_dir.join("wrong_size.bin");
    fs::write(&decoy, b"too short").unwrap();
    let wrong_content = copy_dir.join("same_size_wrong_data.bin");
    fs::write(&wrong_content, vec![0x11u8; payload.len()]).unwrap();
    let exact_copy = copy_dir.join("recovered_copy.bin");
    fs::write(&exact_copy, &payload).unwrap();

    let target = ImportPartsTarget {
        hash: file_hash,
        name: "target.bin".to_owned(),
        size: payload.len() as u64,
        part_hashes: Vec::new(),
        missing_parts: vec![0],
    };

    // Size-first scan visits all 3 files, only hashes the 2 same-size candidates, and matches exact_copy.
    let cancel = AtomicBool::new(false);
    let scan =
        local_copy_scan::scan_folders(std::slice::from_ref(&copy_dir), std::slice::from_ref(&target), &cancel, |_| {});
    assert!(!scan.cancelled);
    assert_eq!(scan.scanned_files, 3);
    assert_eq!(scan.candidate_files, 2);
    assert_eq!(scan.matches.len(), 1);
    assert_eq!(scan.matches[0].source_path, exact_copy);
    assert!(scan.matches[0].full_match);

    // Per-part import verifies and emits part 0.
    let mut imported = Vec::new();
    let report = import_parts::scan_matching_parts(
        &exact_copy,
        &target,
        &cancel,
        |_| {},
        |part| {
            imported.push((part.part, part.data.len()));
            Ok(())
        },
    )
    .unwrap();
    assert!(!report.cancelled);
    assert_eq!(report.imported_parts, 1);
    assert_eq!(report.imported_bytes, payload.len() as u64);
    assert_eq!(imported, vec![(0, payload.len())]);

    // Wrong-content file skips the mismatched part without importing anything.
    let bad_report = import_parts::scan_matching_parts(&wrong_content, &target, &cancel, |_| {}, |_| Ok(())).unwrap();
    assert_eq!(bad_report.imported_parts, 0);
    assert_eq!(bad_report.skipped_parts, 1);

    // Pre-cancelled token exits immediately without importing.
    cancel.store(true, Ordering::Relaxed);
    let cancelled_scan = local_copy_scan::scan_folders(&[copy_dir], std::slice::from_ref(&target), &cancel, |_| {});
    assert!(cancelled_scan.cancelled);
    let cancelled_import =
        import_parts::scan_matching_parts(&exact_copy, &target, &cancel, |_| {}, |_| Ok(())).unwrap();
    assert!(cancelled_import.cancelled);
    assert_eq!(cancelled_import.imported_parts, 0);
}

#[tokio::test]
async fn should_import_parts_and_scan_local_copies_via_rest_api() {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::create_dir_all(&dirs.temp).unwrap();

    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();

    // Add download #1 for direct part import.
    let data1 = vec![0x33u8; 32 * 1024];
    let hash1: [u8; 16] = Md4::digest(&data1).into();
    let src1 = temp.path().join("local1.bin");
    fs::write(&src1, &data1).unwrap();
    engine.add_download(FileLink::of("dl1.bin", data1.len() as u64, hash1).unwrap(), Some(true)).await.unwrap();

    // Add download #2 for folder LocalCopyScan.
    let data2 = vec![0x44u8; 40 * 1024];
    let hash2: [u8; 16] = Md4::digest(&data2).into();
    let scan_dir = temp.path().join("scan_here");
    fs::create_dir_all(&scan_dir).unwrap();
    fs::write(scan_dir.join("copy2.bin"), &data2).unwrap();
    engine.add_download(FileLink::of("dl2.bin", data2.len() as u64, hash2).unwrap(), Some(true)).await.unwrap();

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);

    // 1. Direct import parts into download #1.
    let hex1 = data_encoding::HEXUPPER.encode(&hash1);
    let mut req1 = Request::builder()
        .method(Method::POST)
        .uri(format!("/downloads/{hex1}/import-parts"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&json!({ "path": src1.to_string_lossy() })).unwrap()))
        .unwrap();
    req1.extensions_mut().insert(Caller::Admin);
    let res1 = app.clone().oneshot(req1).await.unwrap();
    assert!(matches!(res1.status(), StatusCode::OK | StatusCode::ACCEPTED));

    // Poll until idle.
    for _ in 0..40 {
        let mut sreq =
            Request::builder().method(Method::GET).uri("/downloads/import-status").body(Body::empty()).unwrap();
        sreq.extensions_mut().insert(Caller::Admin);
        let sres = app.clone().oneshot(sreq).await.unwrap();
        let status: Value =
            serde_json::from_slice(&axum::body::to_bytes(sres.into_body(), 1024 * 1024).await.unwrap()).unwrap();
        if status["running"] == false {
            assert_eq!(status["importedParts"], 1);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 2. LocalCopyScan over scan_dir imports download #2.
    let mut req2 = Request::builder()
        .method(Method::POST)
        .uri("/downloads/scan-local")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&json!({ "paths": [scan_dir.to_string_lossy()] })).unwrap()))
        .unwrap();
    req2.extensions_mut().insert(Caller::Admin);
    let res2 = app.clone().oneshot(req2).await.unwrap();
    assert!(matches!(res2.status(), StatusCode::OK | StatusCode::ACCEPTED));

    for _ in 0..40 {
        let mut sreq =
            Request::builder().method(Method::GET).uri("/downloads/import-status").body(Body::empty()).unwrap();
        sreq.extensions_mut().insert(Caller::Admin);
        let sres = app.clone().oneshot(sreq).await.unwrap();
        let status: Value =
            serde_json::from_slice(&axum::body::to_bytes(sres.into_body(), 1024 * 1024).await.unwrap()).unwrap();
        if status["running"] == false {
            assert_eq!(status["matchedFiles"], 1);
            assert_eq!(status["importedParts"], 1);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 3. Cancel endpoint responds 200 cleanly even when idle.
    let mut creq = Request::builder().method(Method::POST).uri("/downloads/import-cancel").body(Body::empty()).unwrap();
    creq.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.clone().oneshot(creq).await.unwrap().status(), StatusCode::OK);

    // 4. Relative paths are rejected with 400.
    let mut bad = Request::builder()
        .method(Method::POST)
        .uri("/downloads/scan-local")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"paths":["relative/folder"]}"#))
        .unwrap();
    bad.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.oneshot(bad).await.unwrap().status(), StatusCode::BAD_REQUEST);

    engine.stop().await;
}
