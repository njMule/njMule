// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `.emulecollection` parsing, encoding (text and binary v1/v2), RSA signing and
//! verification (SHA-1 and SHA-256), key persistence, and REST API endpoints.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::fs;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::crypto::rsa;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::collection::{self, Collection, CollectionFile, KEY_FILE_NAME, SignatureStatus};
use njmule_engine::persist::preferences_codec;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

fn hash_of(seed: u8) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, b) in out.iter_mut().enumerate() {
        *b = seed.wrapping_add(u8::try_from(i).unwrap_or(0));
    }
    out
}

fn given_temp_dirs() -> (TempDir, AppDirectories) {
    let temp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(temp.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    (temp, dirs)
}

#[test]
fn should_round_trip_binary_v1_v2_signed_and_text_collections() {
    let temp = TempDir::new().unwrap();
    let key = collection::load_or_create_key(temp.path()).unwrap();
    assert!(temp.path().join(KEY_FILE_NAME).exists());
    // Loading again returns the same key.
    let reloaded_key = collection::load_or_create_key(temp.path()).unwrap();
    assert_eq!(key.public_key(), reloaded_key.public_key());

    assert!(collection::has_collection_extension("Jazz_Live.emulecollection"));
    assert!(collection::has_collection_extension("Jazz_Live.EMULECOLLECTION"));
    assert!(!collection::has_collection_extension("Jazz_Live.zip"));
    assert_eq!(collection::display_name("Jazz_Live.emulecollection"), "Jazz_Live");

    let mut aich = [0u8; 20];
    aich[0] = 0xAA;
    aich[19] = 0x55;

    let sample = Collection {
        name: "Alpine Linux Releases".to_owned(),
        text_format: false,
        author_name: None,
        author_key_hash: None,
        signature: SignatureStatus::Unsigned,
        files: vec![
            CollectionFile {
                hash: hash_of(1),
                size: 250_000_000,
                name: "alpine-standard-3.21.iso".to_owned(),
                file_type: Some("Pro".to_owned()),
                aich_hash: Some(aich),
                comment: Some("Verified image".to_owned()),
                rating: 5,
            },
            CollectionFile {
                hash: hash_of(2),
                size: u64::from(u32::MAX) + 8192, // forces binary v2 (64-bit size)
                name: "alpine-archive-4gb-plus.tar".to_owned(),
                file_type: None,
                aich_hash: None,
                comment: None,
                rating: 0,
            },
        ],
    };

    // 1. Binary v2 unsigned round-trip.
    let unsigned_bytes = sample.encode_binary(None).unwrap();
    assert_eq!(&unsigned_bytes[..4], &collection::VERSION_2.to_le_bytes());
    let parsed_unsigned = Collection::parse(&unsigned_bytes, "fallback.emulecollection").unwrap();
    assert_eq!(parsed_unsigned.name, "Alpine Linux Releases");
    assert!(!parsed_unsigned.text_format);
    assert_eq!(parsed_unsigned.signature, SignatureStatus::Unsigned);
    assert!(parsed_unsigned.author_name.is_none());
    assert_eq!(parsed_unsigned.files.len(), 2);
    assert_eq!(parsed_unsigned.files[0].aich_hash, Some(aich));
    assert_eq!(parsed_unsigned.files[0].comment.as_deref(), Some("Verified image"));
    assert_eq!(parsed_unsigned.files[0].rating, 5);
    assert_eq!(parsed_unsigned.files[1].size, u64::from(u32::MAX) + 8192);

    // 2. Binary v1 signed round-trip (files < 4 GiB).
    let v1_col = Collection { files: vec![sample.files[0].clone()], ..sample.clone() };
    let signed_bytes = v1_col.encode_binary(Some(("Alice", &key))).unwrap();
    assert_eq!(&signed_bytes[..4], &collection::VERSION_1.to_le_bytes());
    let parsed_signed = Collection::parse(&signed_bytes, "ignored").unwrap();
    assert_eq!(parsed_signed.signature, SignatureStatus::Valid);
    assert_eq!(parsed_signed.author_name.as_deref(), Some("Alice"));
    assert!(parsed_signed.author_key_hash.as_ref().is_some_and(|h| h.len() == 32));

    // 3. Tampering with the signed payload invalidates the signature and strips author info.
    let mut tampered = signed_bytes.clone();
    let last_idx = tampered.len() - 1;
    tampered[last_idx] ^= 0xFF;
    let parsed_tampered = Collection::parse(&tampered, "ignored").unwrap();
    assert_eq!(parsed_tampered.signature, SignatureStatus::Invalid);
    assert!(parsed_tampered.author_name.is_none());
    assert!(parsed_tampered.author_key_hash.is_none());

    // 4. Text format round-trip with comments and blank lines.
    let text_bytes = sample.encode_text().unwrap();
    let mut with_comments = b"# Comment line\n\n".to_vec();
    with_comments.extend_from_slice(&text_bytes);
    let parsed_text = Collection::parse(&with_comments, "MyPack.emulecollection").unwrap();
    assert!(parsed_text.text_format);
    assert_eq!(parsed_text.name, "MyPack");
    assert_eq!(parsed_text.signature, SignatureStatus::Unsigned);
    assert_eq!(parsed_text.files.len(), 2);

    // 5. Empty or garbage input fails cleanly.
    assert!(Collection::parse(b"not a valid collection", "bad").is_err());
    assert!(Collection::parse(&[], "empty").is_err());
    assert!(!rsa::verify_sha256(&key.public_key(), b"hello", b"short"));
}

#[tokio::test]
async fn should_create_and_inspect_collections_via_rest_api() {
    let (_temp, dirs) = given_temp_dirs();
    let prefs =
        Preferences { ed2k_enabled: false, kad_enabled: false, nick: "Curator".to_owned(), ..Preferences::default() };
    preferences_codec::save(&dirs.config.join(preferences_codec::FILE_NAME), &prefs).unwrap();

    let engine = Engine::start_with(dirs.clone(), Switches::of(&[])).await.unwrap();
    let dl_hash = hash_of(33);
    let link = FileLink::of("Document_v1.pdf", 8192, dl_hash).unwrap();
    engine.add_download(link.clone(), Some(true)).await.unwrap();

    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);

    // Create a signed binary collection from download hash + explicit link and save it to incoming.
    let extra_link = FileLink::of("Bonus_Track.flac", 65_536, hash_of(34)).unwrap().to_uri();
    let create_body = json!({
        "name": "Curated Pack",
        "hashes": [data_encoding::HEXUPPER.encode(&dl_hash)],
        "links": [extra_link],
        "textFormat": false,
        "sign": true,
        "saveToIncoming": true
    });
    let mut create_req = Request::builder()
        .method(Method::POST)
        .uri("/collections/create")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&create_body).unwrap()))
        .unwrap();
    create_req.extensions_mut().insert(Caller::Admin);
    let create_res = app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(create_res.status(), StatusCode::OK);
    let created: Value =
        serde_json::from_slice(&axum::body::to_bytes(create_res.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(created["fileName"], "Curated Pack.emulecollection");
    assert_eq!(created["signature"], "valid");
    assert_eq!(created["fileCount"], 2);
    let saved_path = created["savedPath"].as_str().unwrap().to_owned();
    assert!(std::path::Path::new(&saved_path).exists());

    // Inspect via contentBase64.
    let inspect_b64 = json!({ "contentBase64": created["contentBase64"] });
    let mut req_b64 = Request::builder()
        .method(Method::POST)
        .uri("/collections/inspect")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&inspect_b64).unwrap()))
        .unwrap();
    req_b64.extensions_mut().insert(Caller::Admin);
    let res_b64 = app.clone().oneshot(req_b64).await.unwrap();
    assert_eq!(res_b64.status(), StatusCode::OK);
    let inspected: Value =
        serde_json::from_slice(&axum::body::to_bytes(res_b64.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(inspected["name"], "Curated Pack");
    assert_eq!(inspected["signature"], "valid");
    assert_eq!(inspected["authorName"], "Curator");
    assert_eq!(inspected["files"].as_array().unwrap().len(), 2);

    // Inspect via local file path.
    let inspect_path = json!({ "path": saved_path });
    let mut req_path = Request::builder()
        .method(Method::POST)
        .uri("/collections/inspect")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(&inspect_path).unwrap()))
        .unwrap();
    req_path.extensions_mut().insert(Caller::Admin);
    let res_path = app.clone().oneshot(req_path).await.unwrap();
    assert_eq!(res_path.status(), StatusCode::OK);

    // Create a text collection (unsigned) and an unsigned binary collection.
    for (text_fmt, expected_text) in [(true, true), (false, false)] {
        let req_body = json!({
            "name": "Simple Pack",
            "links": [extra_link],
            "textFormat": text_fmt,
            "sign": false,
            "saveToIncoming": false
        });
        let mut req = Request::builder()
            .method(Method::POST)
            .uri("/collections/create")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&req_body).unwrap()))
            .unwrap();
        req.extensions_mut().insert(Caller::Admin);
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1024 * 1024).await.unwrap()).unwrap();
        assert_eq!(body["signature"], "unsigned");
        assert!(body["savedPath"].is_null());

        let inspect_body = json!({ "name": "Simple Pack.emulecollection", "contentBase64": body["contentBase64"] });
        let mut ireq = Request::builder()
            .method(Method::POST)
            .uri("/collections/inspect")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&inspect_body).unwrap()))
            .unwrap();
        ireq.extensions_mut().insert(Caller::Admin);
        let ires = app.clone().oneshot(ireq).await.unwrap();
        assert_eq!(ires.status(), StatusCode::OK);
        let ibody: Value =
            serde_json::from_slice(&axum::body::to_bytes(ires.into_body(), 1024 * 1024).await.unwrap()).unwrap();
        assert_eq!(ibody["textFormat"], expected_text);
        assert_eq!(ibody["signature"], "unsigned");
    }

    // Invalid requests fail with 400.
    for (uri, payload) in [
        ("/collections/create", r#"{"name":"Empty","hashes":[]}"#),
        ("/collections/inspect", r#"{}"#),
        ("/collections/inspect", r#"{"contentBase64":"!!!not-base64!!!"}"#),
        ("/collections/inspect", r#"{"path":"relative/file.emulecollection"}"#),
    ] {
        let mut bad_req = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(payload))
            .unwrap();
        bad_req.extensions_mut().insert(Caller::Admin);
        assert_eq!(app.clone().oneshot(bad_req).await.unwrap().status(), StatusCode::BAD_REQUEST);
    }

    engine.stop().await;
}
