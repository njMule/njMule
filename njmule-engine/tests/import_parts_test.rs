// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `import_parts` (per-part MD4 verification + cancellation), `local_copy_scan`
//! (size-first `walkdir` indexing + MD4 verification + hash set recovery), and the REST API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use md4::{Digest, Md4};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::download::import_parts::{self, ImportPartsReport, ImportPartsTarget, PartTaken};
use njmule_engine::download::local_copy_scan;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::hash::ed2k;
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tower::ServiceExt;

use crate::fake_engine::FakeEngine;

const WAIT: Duration = Duration::from_secs(5);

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
            PartTaken::Written
        },
    )
    .unwrap();
    assert!(!report.cancelled);
    assert_eq!(report.imported_parts, 1);
    assert_eq!(report.imported_bytes, payload.len() as u64);
    assert_eq!(imported, vec![(0, payload.len())]);

    // Wrong-content file skips the mismatched part without importing anything.
    let bad_report =
        import_parts::scan_matching_parts(&wrong_content, &target, &cancel, |_| {}, |_| PartTaken::Written).unwrap();
    assert_eq!(bad_report.imported_parts, 0);
    assert_eq!(bad_report.skipped_parts, 1);

    // Pre-cancelled token exits immediately without importing.
    cancel.store(true, Ordering::Relaxed);
    let cancelled_scan = local_copy_scan::scan_folders(&[copy_dir], std::slice::from_ref(&target), &cancel, |_| {});
    assert!(cancelled_scan.cancelled);
    let cancelled_import =
        import_parts::scan_matching_parts(&exact_copy, &target, &cancel, |_| {}, |_| PartTaken::Written).unwrap();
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
    assert_eq!(app.clone().oneshot(bad).await.unwrap().status(), StatusCode::BAD_REQUEST);

    // 5. Invalid download hash and unknown download hash return 400 / 404.
    let mut bad_hash = Request::builder()
        .method(Method::POST)
        .uri("/downloads/not-a-hash/import-parts")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&json!({ "path": src1.to_string_lossy() })).unwrap()))
        .unwrap();
    bad_hash.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.clone().oneshot(bad_hash).await.unwrap().status(), StatusCode::BAD_REQUEST);

    let missing_hex = "00112233445566778899AABBCCDDEEFF";
    let mut not_found = Request::builder()
        .method(Method::POST)
        .uri(format!("/downloads/{missing_hex}/import-parts"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&json!({ "path": src1.to_string_lossy() })).unwrap()))
        .unwrap();
    not_found.extensions_mut().insert(Caller::Admin);
    assert_eq!(app.clone().oneshot(not_found).await.unwrap().status(), StatusCode::NOT_FOUND);

    // 6. Multi-part download without hash set recovers its hash set and parts via REST API.
    let mp_size = (njmule_engine::files::hash::ed2k::PARTSIZE as usize) + 1024;
    let mut mp_data = vec![0x77u8; mp_size];
    for (idx, b) in mp_data.iter_mut().enumerate().skip(njmule_engine::files::hash::ed2k::PARTSIZE as usize) {
        *b = (idx & 0xFF) as u8;
    }
    let part0 = njmule_engine::files::hash::ed2k::md4(&mp_data[..njmule_engine::files::hash::ed2k::PARTSIZE as usize]);
    let part1 = njmule_engine::files::hash::ed2k::md4(&mp_data[njmule_engine::files::hash::ed2k::PARTSIZE as usize..]);
    let mp_root = njmule_engine::files::hash::ed2k::file_hash(&[part0, part1]).unwrap();
    let mp_src = temp.path().join("multipart.bin");
    fs::write(&mp_src, &mp_data).unwrap();
    engine.add_download(FileLink::of("mp.bin", mp_size as u64, mp_root).unwrap(), Some(true)).await.unwrap();

    let mp_hex = data_encoding::HEXUPPER.encode(&mp_root);
    let mut req_mp = Request::builder()
        .method(Method::POST)
        .uri(format!("/downloads/{mp_hex}/import-parts"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&json!({ "path": mp_src.to_string_lossy() })).unwrap()))
        .unwrap();
    req_mp.extensions_mut().insert(Caller::Admin);
    assert!(matches!(app.clone().oneshot(req_mp).await.unwrap().status(), StatusCode::OK | StatusCode::ACCEPTED));

    for _ in 0..80 {
        let mut sreq =
            Request::builder().method(Method::GET).uri("/downloads/import-status").body(Body::empty()).unwrap();
        sreq.extensions_mut().insert(Caller::Admin);
        let sres = app.clone().oneshot(sreq).await.unwrap();
        let status: Value =
            serde_json::from_slice(&axum::body::to_bytes(sres.into_body(), 1024 * 1024).await.unwrap()).unwrap();
        if status["running"] == false {
            assert_eq!(status["importedParts"], 2);
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    engine.stop().await;
}

#[test]
fn should_cover_multipart_hashset_discovery_partial_matches_and_edge_cases() {
    use njmule_engine::files::hash::ed2k;

    let temp = TempDir::new().unwrap();
    let cancel = AtomicBool::new(false);

    // Empty source file is rejected.
    let empty_file = temp.path().join("empty.bin");
    fs::write(&empty_file, []).unwrap();
    let dummy_target = ImportPartsTarget {
        hash: [1u8; 16],
        name: "dummy.bin".to_owned(),
        size: 1024,
        part_hashes: Vec::new(),
        missing_parts: vec![0],
    };
    assert!(
        import_parts::scan_matching_parts(&empty_file, &dummy_target, &cancel, |_| {}, |_| PartTaken::Written).is_err()
    );

    // Build a two-part file (PARTSIZE + 2048 bytes).
    let part_len = ed2k::PARTSIZE as usize;
    let total_len = part_len + 2048;
    let mut full_data = vec![0xA5u8; total_len];
    for b in &mut full_data[part_len..] {
        *b = 0x5A;
    }
    let h0 = ed2k::md4(&full_data[..part_len]);
    let h1 = ed2k::md4(&full_data[part_len..]);
    let root = ed2k::file_hash(&[h0, h1]).unwrap();

    let scan_dir = temp.path().join("multi_scan");
    fs::create_dir_all(&scan_dir).unwrap();
    let full_copy = scan_dir.join("full.bin");
    fs::write(&full_copy, &full_data).unwrap();

    // Partial copy: part 0 matches, part 1 differs.
    let mut partial_data = full_data.clone();
    partial_data[part_len] ^= 0xFF;
    let partial_copy = scan_dir.join("partial.bin");
    fs::write(&partial_copy, &partial_data).unwrap();

    // Truncated copy (smaller than total_len).
    let short_copy = temp.path().join("short.bin");
    fs::write(&short_copy, &full_data[..1024]).unwrap();

    // 1. Multi-part target without hash set: wrong size and wrong root fail cleanly.
    let no_hashset_target = ImportPartsTarget {
        hash: root,
        name: "multi.bin".to_owned(),
        size: total_len as u64,
        part_hashes: Vec::new(),
        missing_parts: vec![0, 1],
    };
    assert!(
        import_parts::scan_matching_parts(&short_copy, &no_hashset_target, &cancel, |_| {}, |_| PartTaken::Written)
            .is_err()
    );
    assert!(
        import_parts::scan_matching_parts(&partial_copy, &no_hashset_target, &cancel, |_| {}, |_| PartTaken::Written)
            .is_err()
    );

    // 2. Same-size exact copy recovers the hash set and imports both parts.
    let mut parts_got = Vec::new();
    let report = import_parts::scan_matching_parts(
        &full_copy,
        &no_hashset_target,
        &cancel,
        |_| {},
        |p| {
            parts_got.push(p.part);
            PartTaken::Written
        },
    )
    .unwrap();
    assert_eq!(report.discovered_hash_set, Some(vec![h0, h1]));
    assert_eq!(report.imported_parts, 2);
    assert_eq!(parts_got, vec![0, 1]);

    // 3. Target with hash set and short/out-of-range parts skips them cleanly.
    let with_hashset = ImportPartsTarget {
        hash: root,
        name: "multi.bin".to_owned(),
        size: total_len as u64,
        part_hashes: vec![h0, h1],
        missing_parts: vec![0, 1, 5],
    };
    let short_report =
        import_parts::scan_matching_parts(&short_copy, &with_hashset, &cancel, |_| {}, |_| PartTaken::Written).unwrap();
    assert_eq!(short_report.imported_parts, 0);
    assert_eq!(short_report.skipped_parts, 3);

    // 4. LocalCopyScan: empty target list returns immediately; multi-part scan finds both full & partial matches.
    let empty_scan = local_copy_scan::scan_folders(std::slice::from_ref(&scan_dir), &[], &cancel, |_| {});
    assert_eq!(empty_scan.scanned_files, 0);

    let scan_full = local_copy_scan::scan_folders(
        std::slice::from_ref(&scan_dir),
        std::slice::from_ref(&no_hashset_target),
        &cancel,
        |_| {},
    );
    assert_eq!(scan_full.matches.len(), 1);
    assert!(scan_full.matches[0].full_match);
    assert_eq!(scan_full.matches[0].discovered_hash_set, Some(vec![h0, h1]));

    let scan_partial = local_copy_scan::scan_folders(
        std::slice::from_ref(&scan_dir),
        std::slice::from_ref(&with_hashset),
        &cancel,
        |_| {},
    );
    assert_eq!(scan_partial.matches.len(), 2);
    assert!(scan_partial.matches.iter().any(|m| m.full_match));
    assert!(scan_partial.matches.iter().any(|m| !m.full_match));

    // 5. Exact PARTSIZE multiple appends EMPTY_PART_HASH.
    let exact_one_part = temp.path().join("exact_part.bin");
    fs::write(&exact_one_part, &full_data[..part_len]).unwrap();
    let mut f = fs::File::open(&exact_one_part).unwrap();
    let exact_hashes = import_parts::hash_file_parts(&mut f, ed2k::PARTSIZE, &cancel).unwrap();
    assert_eq!(exact_hashes, vec![h0, ed2k::EMPTY_PART_HASH]);
}

/// An import whose engine has yet to take the hash set found in the source file.
struct ImportWaitingForTheEngine {
    dir: TempDir,
    engine: FakeEngine,
    api: Router,
    import: Option<JoinHandle<Value>>,
    status: Option<Value>,
}

impl ImportWaitingForTheEngine {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let engine = FakeEngine::new(dir.path());
        let api = remote_api::router(engine.clone(), None, watch::channel(false).1, None, None);
        Self { dir, engine, api, import: None, status: None }
    }

    async fn given_an_import_gives_the_engine_a_hash_set(&mut self) {
        let data = vec![0x77; usize::try_from(ed2k::PARTSIZE).unwrap() + 1024];
        let hashes: Vec<_> = data.chunks(usize::try_from(ed2k::PARTSIZE).unwrap()).map(ed2k::md4).collect();
        let hash = ed2k::file_hash(&hashes).unwrap();
        let source = self.dir.path().join("copy.bin");
        fs::write(&source, &data).unwrap();
        let (name, size) = ("download.bin".to_owned(), data.len() as u64);
        let target = ImportPartsTarget { hash, name, size, part_hashes: Vec::new(), missing_parts: vec![0, 1] };
        let given = self.engine.with(|fake| {
            fake.import_targets.push(target);
            fake.hash_set_given.clone()
        });
        let path = format!("/downloads/{}/import-parts", data_encoding::HEXUPPER.encode(&hash));
        let body = json!({ "path": source.to_string_lossy() }).to_string();
        self.import = Some(tokio::spawn(answer(self.api.clone(), Method::POST, path, body)));
        timeout(WAIT, given.notified()).await.unwrap();
    }

    // The engine takes the hash set once the status is told, or after a while: a status that waits for the import then
    // tells that it ended, instead of blocking the test. Tokio's timers would stop with the thread it blocks.
    async fn when_the_status_is_asked_for(&mut self) {
        let taken = self.engine.with(|fake| fake.hash_set_taken.clone());
        let (told, telling) = mpsc::channel::<()>();
        let engine = thread::spawn(move || {
            let _ = telling.recv_timeout(WAIT);
            taken.notify_one();
        });
        self.status = Some(self.status().await);
        drop(told);
        engine.join().unwrap();
    }

    fn then_the_import_is_told_to_run(&self) {
        assert_eq!(self.status.as_ref().map(|status| &status["running"]), Some(&json!(true)));
    }

    async fn then_the_import_ends_with_both_parts(&mut self) {
        timeout(WAIT, self.import.take().unwrap()).await.unwrap().unwrap();
        let status = async {
            loop {
                let status = self.status().await;
                if status["running"] == false {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        };
        assert_eq!(timeout(WAIT, status).await.unwrap()["importedParts"], 2);
    }

    async fn status(&self) -> Value {
        answer(self.api.clone(), Method::GET, "/downloads/import-status".to_owned(), String::new()).await
    }
}

async fn answer(api: Router, method: Method, path: String, body: String) -> Value {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    request.extensions_mut().insert(Caller::Admin);
    let response = api.oneshot(request).await.unwrap();
    serde_json::from_slice(&axum::body::to_bytes(response.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}

#[tokio::test]
async fn should_tell_the_status_of_an_import_while_the_engine_takes_its_hash_set() {
    let mut test = ImportWaitingForTheEngine::new();
    test.given_an_import_gives_the_engine_a_hash_set().await;

    test.when_the_status_is_asked_for().await;

    test.then_the_import_is_told_to_run();
    test.then_the_import_ends_with_both_parts().await;
}

// A download of three parts, and a whole copy of it.
fn given_a_copy_of_three_parts(folder: &TempDir) -> (ImportPartsTarget, PathBuf) {
    let part = usize::try_from(ed2k::PARTSIZE).unwrap();
    let data: Vec<u8> = (0..part * 2 + 1000).map(|i| u8::try_from(i / part + 1).unwrap()).collect();
    let copy = folder.path().join("copy.bin");
    fs::write(&copy, &data).unwrap();
    let part_hashes: Vec<[u8; 16]> = data.chunks(part).map(ed2k::md4).collect();
    let target = ImportPartsTarget {
        hash: [7; 16],
        name: "target.bin".to_owned(),
        size: data.len() as u64,
        part_hashes,
        missing_parts: vec![0, 1, 2],
    };
    (target, copy)
}

fn when_the_copy_is_imported(
    target: &ImportPartsTarget,
    copy: &Path,
    take: impl Fn(usize) -> PartTaken,
) -> Result<ImportPartsReport, String> {
    import_parts::scan_matching_parts(copy, target, &AtomicBool::new(false), |_| {}, |offered| take(offered.part))
}

#[test]
fn should_go_on_past_a_part_the_download_got_meanwhile() {
    let folder = TempDir::new().unwrap();
    let (target, copy) = given_a_copy_of_three_parts(&folder);

    let report =
        when_the_copy_is_imported(
            &target,
            &copy,
            |part| {
                if part == 1 { PartTaken::AlreadyThere } else { PartTaken::Written }
            },
        )
        .unwrap();

    assert_eq!((report.scanned_parts, report.imported_parts, report.skipped_parts), (3, 2, 1));
}

#[test]
fn should_end_once_the_download_takes_no_more_parts() {
    let folder = TempDir::new().unwrap();
    let (target, copy) = given_a_copy_of_three_parts(&folder);

    let ended = when_the_copy_is_imported(&target, &copy, |_| PartTaken::Refused);

    assert!(ended.unwrap_err().contains("takes no more parts"));
}
