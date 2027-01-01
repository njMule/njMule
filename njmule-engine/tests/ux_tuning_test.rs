// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `similar_names` (trigram Dice + containment) and `GET /api/v1/files/similar`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::similar_names::{self, Candidate, CandidateSource};
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

use crate::api_samples;
use crate::fake_engine::FakeEngine;

#[test]
fn should_rank_similar_file_names_with_trigram_dice_and_containment() {
    assert_eq!(similar_names::normalize("Ubuntu_24.04-LTS.iso"), "ubuntu 24 04 lts");
    assert!((similar_names::similarity("Ubuntu.24.04.iso", "ubuntu_24.04.iso") - 1.0).abs() < 0.001);
    assert_eq!(similar_names::similarity("", "anything"), 0.0);

    let candidates = vec![
        Candidate {
            hash: [1u8; 16],
            name: "Alpine.Linux.3.21.standard.x86_64.iso".to_owned(),
            size: 200_000_000,
            source: CandidateSource::Download,
        },
        Candidate {
            hash: [2u8; 16],
            name: "Alpine_Linux_3.21_extended_x86_64.iso".to_owned(),
            size: 700_000_000,
            source: CandidateSource::Shared,
        },
        Candidate {
            hash: [3u8; 16],
            name: "Completely_Unrelated_Track.flac".to_owned(),
            size: 40_000_000,
            source: CandidateSource::Shared,
        },
    ];

    let matches = similar_names::find_similar("Alpine Linux 3.21 standard", &candidates, None, 0.35, 10);
    assert_eq!(matches.len(), 2);
    assert_eq!(matches[0].hash, [1u8; 16]);
    assert!(matches[0].score > matches[1].score);

    let excluded = similar_names::find_similar("Alpine Linux 3.21 standard", &candidates, Some([1u8; 16]), 0.35, 10);
    assert_eq!(excluded.len(), 1);
    assert_eq!(excluded[0].hash, [2u8; 16]);
}

#[tokio::test]
async fn should_serve_similar_files_over_rest_api() {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::create_dir_all(&dirs.temp).unwrap();

    let prefs = Preferences { ed2k_enabled: false, kad_enabled: false, ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();
    engine
        .add_download(FileLink::of("Debian_12_Bookworm_netinst.iso", 650_000_000, [0xA1u8; 16]).unwrap(), Some(true))
        .await
        .unwrap();
    engine
        .add_download(FileLink::of("Random_Photo_Archive.zip", 10_000_000, [0xA2u8; 16]).unwrap(), Some(true))
        .await
        .unwrap();

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);

    let arr = similar_to(&app, "Debian+12+Bookworm", Caller::Guest).await;
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["name"], "Debian_12_Bookworm_netinst.iso");
    assert_eq!(arr[0]["source"], "download");

    engine.stop().await;
}

#[tokio::test]
async fn should_tell_a_guest_no_shared_file_named_like_another() {
    let temp = TempDir::new().unwrap();
    let fake = FakeEngine::new(temp.path());
    fake.with(|fake| fake.files = vec![api_samples::shared()]);
    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(fake, None, closing, None, None);
    let name = api_samples::shared().name.replace(' ', "+");

    let to_admin = similar_to(&app, &name, Caller::Admin).await;
    let to_guest = similar_to(&app, &name, Caller::Guest).await;

    assert_eq!(to_admin[0]["source"], "shared");
    assert!(to_guest.is_empty());
}

async fn similar_to(app: &Router, name: &str, caller: Caller) -> Vec<Value> {
    let mut request =
        Request::builder().uri(format!("/files/similar?name={name}&limit=5")).body(Body::empty()).unwrap();
    request.extensions_mut().insert(caller);
    let answer = app.clone().oneshot(request).await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    serde_json::from_slice(&axum::body::to_bytes(answer.into_body(), 1024 * 1024).await.unwrap()).unwrap()
}
