// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for container magic-byte sniffing, warning-only fake-file detection, the bounded
//! seen-file index (with Bloom filter), and their engine + REST API integration.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;
use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use njmule_engine::api::download_info::DownloadInfo;
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::api::search_result::{Media, Name, SPAM_THRESHOLD, SearchResult};
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::container_sniffer::{
    self, ContainerVerdict, DetectedContainer, MIN_SNIFF_BYTES, SNIFF_PREFIX,
};
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::api_json;
use njmule_engine::remote::remote_api::{self, Caller};
use njmule_engine::search::fake_file_detector::{
    self, AssessmentInput, Confidence, FakeRules, RULES_FILE_NAME, Reason,
};
use njmule_engine::search::seen_file_index::{self, MAX_NAMES_PER_HASH, SeenFileIndex, TTL_SECS};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

fn hash_of(seed: u8) -> [u8; 16] {
    let mut hash = [0u8; 16];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = seed.wrapping_add(u8::try_from(i).unwrap_or(0));
    }
    hash
}

fn padded(prefix: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    let n = prefix.len().min(out.len());
    out[..n].copy_from_slice(&prefix[..n]);
    out
}

fn given_mp4_header() -> Vec<u8> {
    padded(b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2")
}

fn given_mkv_header() -> Vec<u8> {
    padded(&[0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01, 0x42, 0xF7, 0x81])
}

fn given_pe_header() -> Vec<u8> {
    padded(b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xFF\xFF")
}

fn given_html_header() -> Vec<u8> {
    b"  <!DOCTYPE html><html><body>fake</body></html>".to_vec()
}

fn given_temp_dirs() -> (TempDir, AppDirectories) {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    (temp, dirs)
}

#[test]
fn should_detect_all_supported_container_magic_headers() {
    assert_eq!(container_sniffer::detect_container(&[0u8; MIN_SNIFF_BYTES - 1]), DetectedContainer::Unknown);
    assert_eq!(container_sniffer::detect_container(&given_mp4_header()), DetectedContainer::Mp4);
    assert_eq!(container_sniffer::detect_container(&given_mkv_header()), DetectedContainer::Mkv);
    assert_eq!(container_sniffer::detect_container(&padded(b"RIFF\x10\x00\x00\x00AVI ")), DetectedContainer::Avi);
    assert_eq!(container_sniffer::detect_container(&padded(b"RIFF\x10\x00\x00\x00WAVE")), DetectedContainer::Wav);
    assert_eq!(
        container_sniffer::detect_container(&padded(&[
            0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA,
        ])),
        DetectedContainer::Asf
    );
    assert_eq!(container_sniffer::detect_container(&padded(b"FLV\x01\x05\x00\x00\x00\x09")), DetectedContainer::Flv);
    assert_eq!(container_sniffer::detect_container(&padded(b"OggS\x00\x02")), DetectedContainer::Ogg);
    assert_eq!(container_sniffer::detect_container(&padded(b"fLaC\x00\x00\x00\x22")), DetectedContainer::Flac);
    assert_eq!(container_sniffer::detect_container(&padded(b"ID3\x03\x00\x00")), DetectedContainer::Mp3);
    assert_eq!(container_sniffer::detect_container(&padded(&[0xFF, 0xFB, 0x90, 0x64])), DetectedContainer::Mp3);
    assert_eq!(container_sniffer::detect_container(&padded(&[0x00, 0x00, 0x01, 0xBA])), DetectedContainer::MpegPs);
    let mut ts = vec![0u8; 200];
    ts[0] = 0x47;
    ts[188] = 0x47;
    assert_eq!(container_sniffer::detect_container(&ts), DetectedContainer::MpegTs);
    assert_eq!(container_sniffer::detect_container(&padded(b"PK\x03\x04\x14\x00")), DetectedContainer::Zip);
    assert_eq!(container_sniffer::detect_container(&padded(b"Rar!\x1A\x07\x01\x00")), DetectedContainer::Rar);
    assert_eq!(
        container_sniffer::detect_container(&padded(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])),
        DetectedContainer::SevenZip
    );
    assert_eq!(container_sniffer::detect_container(&padded(b"%PDF-1.7\n")), DetectedContainer::Pdf);
    assert_eq!(container_sniffer::detect_container(&given_html_header()), DetectedContainer::Html);
    assert_eq!(container_sniffer::detect_container(&given_pe_header()), DetectedContainer::PeExecutable);
    assert_eq!(container_sniffer::detect_container(&padded(b"\x7FELF\x02\x01\x01")), DetectedContainer::ElfExecutable);
    assert_eq!(container_sniffer::detect_container(&padded(&[0xCF, 0xFA, 0xED, 0xFE])), DetectedContainer::MachO);
    assert_eq!(container_sniffer::detect_container(&padded(b"random bytes here")), DetectedContainer::Unknown);

    for container in [
        DetectedContainer::Unknown,
        DetectedContainer::Mp4,
        DetectedContainer::Mkv,
        DetectedContainer::Avi,
        DetectedContainer::Asf,
        DetectedContainer::Flv,
        DetectedContainer::MpegPs,
        DetectedContainer::MpegTs,
        DetectedContainer::Ogg,
        DetectedContainer::Flac,
        DetectedContainer::Mp3,
        DetectedContainer::Wav,
        DetectedContainer::Zip,
        DetectedContainer::Rar,
        DetectedContainer::SevenZip,
        DetectedContainer::Pdf,
        DetectedContainer::Html,
        DetectedContainer::PeExecutable,
        DetectedContainer::ElfExecutable,
        DetectedContainer::MachO,
    ] {
        assert!(!container.name().is_empty());
    }
    assert!(DetectedContainer::ElfExecutable.is_executable());
    assert!(DetectedContainer::Mkv.is_media());
    assert!(DetectedContainer::Zip.is_archive());
}

#[test]
fn should_classify_matching_mislabelled_and_fake_containers() {
    let mp4_ok = container_sniffer::sniff_bytes("movie.mp4", &given_mp4_header());
    assert_eq!(mp4_ok.verdict, ContainerVerdict::Matches);
    assert_eq!(mp4_ok.verdict.name(), "matches");

    let mkv_as_mp4 = container_sniffer::sniff_bytes("movie.mp4", &given_mkv_header());
    assert_eq!(mkv_as_mp4.verdict, ContainerVerdict::Mislabelled);
    assert_eq!(mkv_as_mp4.verdict.name(), "mislabelled");

    let exe_as_mp4 = container_sniffer::sniff_bytes("movie.mp4", &given_pe_header());
    assert_eq!(exe_as_mp4.verdict, ContainerVerdict::Fake);
    assert_eq!(exe_as_mp4.verdict.name(), "fake");

    let html_as_pdf = container_sniffer::sniff_bytes("manual.pdf", &given_html_header());
    assert_eq!(html_as_pdf.verdict, ContainerVerdict::Fake);

    let zip_as_video = container_sniffer::sniff_bytes("clip.avi", &padded(b"PK\x03\x04\x14\x00"));
    assert_eq!(zip_as_video.verdict, ContainerVerdict::Fake);

    let rar_as_zip = container_sniffer::sniff_bytes("bundle.zip", &padded(b"Rar!\x1A\x07\x00"));
    assert_eq!(rar_as_zip.verdict, ContainerVerdict::Mislabelled);

    let unknown_ext = container_sniffer::sniff_bytes("notes.txt", &given_mp4_header());
    assert_eq!(unknown_ext.verdict, ContainerVerdict::Unknown);
    assert_eq!(unknown_ext.verdict.name(), "unknown");
}

#[test]
fn should_sniff_files_from_disk_using_own_or_explicit_name() {
    let temp = TempDir::new().unwrap();
    let part = temp.path().join("001.part");
    let mut payload = given_pe_header();
    payload.resize(SNIFF_PREFIX + 128, 0xAB);
    fs::write(&part, &payload).unwrap();

    let as_mp4 = container_sniffer::sniff_file_as("Holiday.2026.mp4", &part).unwrap();
    assert_eq!(as_mp4.container, DetectedContainer::PeExecutable);
    assert_eq!(as_mp4.verdict, ContainerVerdict::Fake);

    let mp4_path = temp.path().join("trailer.mp4");
    fs::write(&mp4_path, given_mp4_header()).unwrap();
    let direct = container_sniffer::sniff_file(&mp4_path).unwrap();
    assert_eq!(direct.container, DetectedContainer::Mp4);
    assert_eq!(direct.verdict, ContainerVerdict::Matches);
}

#[test]
fn should_assess_confidence_across_all_heuristics_and_custom_rules() {
    let empty_media = Media::default();
    let empty_rules = FakeRules::default();
    assert!(empty_rules.is_empty());

    // Genuine: AICH + >= 3 complete sources and zero risk signals.
    let genuine = fake_file_detector::assess(
        &AssessmentInput {
            hash: hash_of(1),
            name: "LumenOS-4.2-amd64.iso",
            size: 3_000_000_000,
            complete_sources: Some(5),
            has_aich: true,
            aich_variants: 1,
            spam_rating: 0,
            media: &empty_media,
            alt_names: &[],
            seen_conflicting_names: 0,
            container_verdict: ContainerVerdict::Matches,
            fake_ratings: 0,
        },
        &empty_rules,
    );
    assert_eq!(genuine.confidence, Confidence::Genuine);
    assert_eq!(genuine.confidence.name(), "genuine");
    assert!(!genuine.confidence.is_warning());
    assert!(genuine.reasons.is_empty());

    // Double executable extension -> Fake.
    assert!(fake_file_detector::has_double_executable_extension("Documentary.2026.mp4.exe"));
    assert!(!fake_file_detector::has_double_executable_extension("installer.exe"));
    let double_ext = fake_file_detector::assess(
        &AssessmentInput {
            hash: hash_of(2),
            name: "Documentary.2026.mp4.exe",
            size: 20_000_000,
            complete_sources: Some(1),
            has_aich: false,
            aich_variants: 0,
            spam_rating: 0,
            media: &empty_media,
            alt_names: &[],
            seen_conflicting_names: 0,
            container_verdict: ContainerVerdict::Unknown,
            fake_ratings: 0,
        },
        &empty_rules,
    );
    assert_eq!(double_ext.confidence, Confidence::Fake);
    assert!(double_ext.confidence.is_warning());
    assert!(double_ext.reasons.contains(&Reason::DoubleExtension));
    assert_eq!(Reason::DoubleExtension.code(), "double_extension");

    // Multiple medium signals: conflicting names + seen under other names + tiny video + mismatch + multiple AICH + ratings.
    let bad_media = Media { length: 7200, bitrate: 2000, ..Media::default() };
    let alt_names = vec![
        Name { name: "Space Odyssey Documentary.mkv".to_owned(), sources: 4, complete_sources: None },
        Name { name: "Tax Software Crack Keygen.mkv".to_owned(), sources: 2, complete_sources: None },
    ];
    let combined = fake_file_detector::assess(
        &AssessmentInput {
            hash: hash_of(3),
            name: "Space Odyssey Documentary.mkv",
            size: 120_000,
            complete_sources: Some(2),
            has_aich: true,
            aich_variants: 2,
            spam_rating: 0,
            media: &bad_media,
            alt_names: &alt_names,
            seen_conflicting_names: 1,
            container_verdict: ContainerVerdict::Mislabelled,
            fake_ratings: 2,
        },
        &empty_rules,
    );
    assert_eq!(combined.confidence, Confidence::Fake);
    for expected in [
        Reason::ContainerMislabelled,
        Reason::ConflictingNames,
        Reason::SeenUnderOtherNames,
        Reason::DurationBitrateMismatch,
        Reason::TinyVideo,
        Reason::MultipleAich,
        Reason::NegativeRatings,
    ] {
        assert!(combined.reasons.contains(&expected), "missing reason {expected:?}");
        assert!(!expected.code().is_empty());
    }

    // Suspicious band (single medium signal: tiny video = 25).
    let suspicious = fake_file_detector::assess(
        &AssessmentInput {
            hash: hash_of(5),
            name: "short_clip.mp4",
            size: 100_000,
            complete_sources: None,
            has_aich: false,
            aich_variants: 0,
            spam_rating: 0,
            media: &empty_media,
            alt_names: &[],
            seen_conflicting_names: 0,
            container_verdict: ContainerVerdict::Unknown,
            fake_ratings: 0,
        },
        &empty_rules,
    );
    assert_eq!(suspicious.confidence, Confidence::Suspicious);
    assert_eq!(suspicious.confidence.name(), "suspicious");

    // Spam overrides score band.
    let spam = fake_file_detector::assess(
        &AssessmentInput {
            hash: hash_of(4),
            name: "normal.pdf",
            size: 500_000,
            complete_sources: None,
            has_aich: false,
            aich_variants: 0,
            spam_rating: SPAM_THRESHOLD,
            media: &empty_media,
            alt_names: &[],
            seen_conflicting_names: 0,
            container_verdict: ContainerVerdict::Unknown,
            fake_ratings: 0,
        },
        &empty_rules,
    );
    assert_eq!(spam.confidence, Confidence::Spam);
    assert_eq!(spam.confidence.name(), "spam");
    assert!(spam.reasons.contains(&Reason::SpamRated));

    // Custom FakeFileFilter.dat rules: hash, name substring, exact size and size range.
    let temp = TempDir::new().unwrap();
    let rules_path = temp.path().join(RULES_FILE_NAME);
    let target_hash = hash_of(9);
    let rules_text = format!(
        "# Comment line\n\nhash:{}\nname:codec_pack_setup\nsize:123456\nsize:900000..900500\n",
        data_encoding::HEXUPPER.encode(&target_hash),
    );
    fs::write(&rules_path, rules_text).unwrap();
    let loaded = FakeRules::load(&rules_path);
    assert!(!loaded.is_empty());
    assert!(loaded.matches(&target_hash, "anything.bin", 10));
    assert!(loaded.matches(&hash_of(10), "My_Codec_Pack_Setup_v2.zip", 10));
    assert!(loaded.matches(&hash_of(11), "other.bin", 123_456));
    assert!(loaded.matches(&hash_of(12), "other.bin", 900_250));
    assert!(!loaded.matches(&hash_of(13), "clean.iso", 500_000));

    let rule_hit = fake_file_detector::assess(
        &AssessmentInput {
            hash: target_hash,
            name: "clean.iso",
            size: 500_000,
            complete_sources: None,
            has_aich: false,
            aich_variants: 0,
            spam_rating: 0,
            media: &empty_media,
            alt_names: &[],
            seen_conflicting_names: 0,
            container_verdict: ContainerVerdict::Unknown,
            fake_ratings: 0,
        },
        &loaded,
    );
    assert_eq!(rule_hit.confidence, Confidence::LikelyFake);
    assert_eq!(rule_hit.confidence.name(), "likely_fake");
    assert!(rule_hit.reasons.contains(&Reason::CustomFilterRule));

    // Verify JSON serialization of assessed search results too.
    let mut sr = SearchResult::new(target_hash, "clean.iso", 500_000, 4, Some(2), Some("Pro"));
    sr.spam_rating = 0;
    let json = api_json::found_assessed(&sr, None, &rule_hit, true);
    assert_eq!(json.get("confidence").and_then(Value::as_str), Some("likely_fake"));
    assert_eq!(json.get("seenBefore").and_then(Value::as_bool), Some(true));
    assert_eq!(json.get("confidenceReasons").and_then(Value::as_array).map(|a| a.len()), Some(1));
}

#[test]
fn should_persist_seen_files_with_bloom_eviction_ttl_and_conflict_detection() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join(seen_file_index::FILE_NAME);
    let now = 1_800_000_000u64;

    let mut index = SeenFileIndex::with_capacity(3);
    assert!(index.is_empty());
    assert!(!index.is_dirty());

    let h1 = hash_of(1);
    let h2 = hash_of(2);
    let h3 = hash_of(3);
    let h4 = hash_of(4);

    assert!(!index.may_contain(&h1));
    index.record(h1, "Alpine Linux 3.21 ISO.iso", 200_000_000, now);
    index.record(h1, "Totally Unrelated Malware Pack.iso", 200_000_000, now + 10);
    // Case-insensitive duplicate name is not added twice.
    index.record(h1, "alpine linux 3.21 iso.iso", 200_000_000, now + 20);
    for i in 0..(MAX_NAMES_PER_HASH + 4) {
        index.record(h1, &format!("extra_variant_{i}.iso"), 200_000_000, now + 30);
    }
    assert!(index.may_contain(&h1));
    assert_eq!(index.get(&h1).unwrap().names.len(), MAX_NAMES_PER_HASH);
    assert!(index.conflicting_names_count(&h1, "Alpine Linux 3.21 ISO.iso") >= 1);

    // The one seen longest ago goes when exceeding max_entries = 3.
    index.record(h2, "file_two.mp4", 1_000_000, now + 31);
    index.record(h3, "file_three.mp4", 1_000_000, now + 32);
    index.record(h4, "file_four.mp4", 1_000_000, now + 33);
    assert_eq!(index.len(), 3);
    assert!(index.get(&h1).is_none());
    assert!(index.get(&h4).is_some());

    // Atomic save + reload round-trip.
    assert!(index.is_dirty());
    index.save(&path).unwrap();
    assert!(!index.is_dirty());
    // Saving while clean is a no-op.
    index.save(&path).unwrap();

    let mut reloaded = SeenFileIndex::load(&path, now + 100);
    assert_eq!(reloaded.len(), 3);
    assert_eq!(reloaded.get(&h2).unwrap().names, vec!["file_two.mp4"]);

    // TTL pruning removes stale entries after 180 days.
    let expired = now + TTL_SECS + 500;
    let removed = reloaded.prune(expired);
    assert_eq!(removed, 3);
    assert!(reloaded.is_empty());

    // Loading a corrupt file falls back cleanly to an empty index.
    fs::write(&path, b"BAD!corrupt").unwrap();
    assert!(SeenFileIndex::load(&path, now).is_empty());
}

#[test]
fn should_take_a_file_as_seen_before_only_when_an_earlier_search_found_it() {
    let start = 1_800_000_000u64;
    let mut index = SeenFileIndex::default();
    index.record(hash_of(1), "yesterday.iso", 1000, start - 86_400);
    index.record(hash_of(1), "yesterday.iso", 1000, start + 1);
    index.record(hash_of(2), "now.iso", 1000, start + 1);
    index.record(hash_of(2), "now again.iso", 1000, start + 600);

    let seen = [1, 2, 3].map(|file| index.seen_before(&hash_of(file), start));

    assert_eq!(seen, [true, false, false]);
}

#[test]
fn should_forget_the_files_seen_longest_ago_once_full() {
    let mut index = SeenFileIndex::with_capacity(100);
    for file in 0..100 {
        index.record(hash_of(file), "file.iso", 1000, 1_800_000_000 + u64::from(file));
    }
    index.record(hash_of(0), "file.iso", 1000, 1_800_000_500);

    index.record(hash_of(200), "new.iso", 1000, 1_800_000_501);

    let kept = [0, 1, 6, 7, 99, 200].map(|file| index.get(&hash_of(file)).is_some());
    assert_eq!(kept, [true, false, false, true, true, true]);
    assert_eq!(index.len(), 95);
}

#[test]
fn should_give_the_index_to_save_once_for_each_change() {
    let mut index = SeenFileIndex::default();
    index.record(hash_of(1), "file.iso", 1000, 1_800_000_000);

    let taken = index.take_unsaved().unwrap();

    assert_eq!(SeenFileIndex::decode(&taken, 1_800_000_000, 10).unwrap().len(), 1);
    assert_eq!(index.take_unsaved(), None);
    index.not_saved();
    assert!(index.take_unsaved().is_some());
}

#[tokio::test]
async fn should_expose_confidence_and_container_verdict_via_engine_and_rest_api() {
    let (_temp, dirs) = given_temp_dirs();
    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    // Seed FakeFileFilter.dat and seen_files.dat before starting the engine.
    let fake_hash = hash_of(42);
    let rules_text = format!("hash:{}\n", data_encoding::HEXUPPER.encode(&fake_hash));
    fs::write(dirs.config.join(RULES_FILE_NAME), rules_text).unwrap();

    let mut seen = SeenFileIndex::default();
    let now_unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    seen.record(fake_hash, "Completely Different Movie Title.mp4", 10_000_000, now_unix.saturating_sub(3600));
    seen.save(&dirs.config.join(seen_file_index::FILE_NAME)).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();

    // 1. Add a download and overwrite its .part file with a PE header disguised as an .mp4.
    let dl_hash = hash_of(77);
    let link = FileLink::of("Holiday_Clip.mp4", 4096, dl_hash).unwrap();
    let added: DownloadInfo = engine.add_download(link, Some(false)).await.unwrap();
    let part_path = engine.preview_target(dl_hash, false).await.unwrap().path;
    let mut pe_bytes = given_pe_header();
    pe_bytes.resize(4096, 0xCC);
    fs::write(&part_path, &pe_bytes).unwrap();

    // Verify assess_search_results directly on Engine.
    let search_item = SearchResult::new(fake_hash, "Ubuntu Desktop ISO.mp4.exe", 10_000_000, 5, Some(1), None);
    let search_assessed = engine.assess_search_results(vec![search_item], now_unix).await;
    assert_eq!(search_assessed.len(), 1);
    assert_eq!(search_assessed[0].0.confidence, Confidence::Fake);
    assert!(search_assessed[0].1, "expected seen_before=true from persisted seen_files.dat");
    assert!(search_assessed[0].0.reasons.contains(&Reason::DoubleExtension));
    assert!(search_assessed[0].0.reasons.contains(&Reason::SeenUnderOtherNames));
    assert!(search_assessed[0].0.reasons.contains(&Reason::CustomFilterRule));

    // Verify assess_downloads directly on Engine once leading bytes have arrived so sniffing runs.
    let mut sniffable = added.clone();
    sniffable.completed = 4096;
    sniffable.parts.missing.clear();
    let dl_assessed = engine.assess_downloads(vec![sniffable]).await;
    assert_eq!(dl_assessed.len(), 1);
    assert_eq!(dl_assessed[0].1, ContainerVerdict::Fake);
    assert_eq!(dl_assessed[0].0.confidence, Confidence::Fake);
    assert!(dl_assessed[0].0.reasons.contains(&Reason::ContainerFake));

    // Verify REST API GET /downloads and GET /downloads/{hash} return confidence fields.
    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);
    let mut list_req = Request::builder().uri("/downloads").body(Body::empty()).unwrap();
    list_req.extensions_mut().insert(Caller::Admin);
    let response = app.clone().oneshot(list_req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let list: Value = serde_json::from_slice(&body).unwrap();
    let first = &list.as_array().unwrap()[0];
    assert!(first.get("confidence").and_then(Value::as_str).is_some());
    assert!(first.get("containerVerdict").and_then(Value::as_str).is_some());

    let detail_uri = format!("/downloads/{}", data_encoding::HEXUPPER.encode(&dl_hash));
    let mut detail_req = Request::builder().uri(&detail_uri).body(Body::empty()).unwrap();
    detail_req.extensions_mut().insert(Caller::Admin);
    let detail = app.oneshot(detail_req).await.unwrap();
    assert_eq!(detail.status(), StatusCode::OK);
    let detail_bytes = axum::body::to_bytes(detail.into_body(), 1024 * 1024).await.unwrap();
    let detail_json: Value = serde_json::from_slice(&detail_bytes).unwrap();
    assert!(detail_json.get("confidence").and_then(Value::as_str).is_some());
    assert!(Path::new(&part_path).exists());

    engine.stop().await;
}
