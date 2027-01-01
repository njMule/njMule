// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for the opt-in Sonarr/Radarr bridge (`remote::arr_compat` and `remote::arr_bridge`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use njmule_engine::api::download_info::{DownloadInfo, DownloadPriority, DownloadStatus};
use njmule_engine::api::engine_event::EngineEvent;
use njmule_engine::api::nj_mule_engine::NjMuleEngine;
use njmule_engine::api::search_result::{Media, Origin, SearchResult};
use njmule_engine::files::part_file::PartMap;
use njmule_engine::remote::api_token;
use njmule_engine::remote::arr_bridge::ArrBridge;
use njmule_engine::remote::arr_compat::{
    self, TorznabItem, btih_for_md4, category_for_result, ed2k_link_for, escape_xml, hash_from_arr, magnet_for,
    md4_from_btih, name_matches_query, parse_arr_link, parse_categories, parse_radarr_movies, parse_sonarr_missing,
    qbit_state, release_title, search_type_filter, torznab_caps, torznab_error, torznab_feed, tv_query,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::fake_engine::FakeEngine;

const MD4_HEX: &str = "0123456789abcdef0123456789abcdef";
const MD4_BYTES: [u8; 16] =
    [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];

fn sample_download(status: DownloadStatus, bps: u64, sources: usize, category: u32) -> DownloadInfo {
    DownloadInfo {
        hash: MD4_BYTES,
        name: "My.Show.S01E02.1080p.mkv".to_owned(),
        size: 1_000_000,
        completed: if status == DownloadStatus::Complete { 1_000_000 } else { 250_000 },
        status,
        priority: DownloadPriority::Normal,
        category,
        sources,
        transferring: usize::from(bps > 0),
        bytes_per_second: bps,
        parts: PartMap { size: 1_000_000, missing: Vec::new(), requested: Vec::new(), sources: Vec::new() },
        preview_first: false,
        auto_swap: false,
    }
}

#[test]
fn should_translate_between_ed2k_and_arr_hashes_magnets_states_and_xml() {
    let btih = btih_for_md4(MD4_HEX);
    assert_eq!(btih, format!("{MD4_HEX}00000000"));
    assert_eq!(md4_from_btih(&btih.to_uppercase()).as_deref(), Some(MD4_HEX));
    assert_eq!(md4_from_btih("0123456789abcdef0123456789abcdef00000001"), None);
    assert_eq!(hash_from_arr(&btih), Some(MD4_BYTES));
    assert_eq!(hash_from_arr(MD4_HEX), Some(MD4_BYTES));
    assert_eq!(hash_from_arr("short"), None);

    let magnet = magnet_for(MD4_HEX, "Movie 2026.mkv", 42_000);
    let parsed = parse_arr_link(&magnet).unwrap();
    assert_eq!(parsed.hash, MD4_BYTES);
    assert_eq!(parsed.name, "Movie 2026.mkv");
    assert_eq!(parsed.size, 42_000);

    let ed2k_magnet = format!("magnet:?xt=urn:ed2k:{MD4_HEX}&xl=99");
    let parsed_ed2k_magnet = parse_arr_link(&ed2k_magnet).unwrap();
    assert_eq!(parsed_ed2k_magnet.name, MD4_HEX);
    assert_eq!(parsed_ed2k_magnet.size, 99);

    let ed2k = ed2k_link_for(&parsed);
    let reparsed = parse_arr_link(&ed2k).unwrap();
    assert_eq!(reparsed.hash, MD4_BYTES);
    assert_eq!(reparsed.size, 42_000);
    assert!(parse_arr_link("magnet:?xt=urn:btih:notvalid&xl=0").is_none());

    assert_eq!(qbit_state(&sample_download(DownloadStatus::Error, 0, 0, 0)), "error");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::NoSpace, 0, 0, 0)), "error");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::Complete, 0, 0, 0)), "pausedUP");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::Paused, 0, 0, 0)), "pausedDL");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::Downloading, 1024, 2, 0)), "downloading");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::Downloading, 0, 3, 0)), "queuedDL");
    assert_eq!(qbit_state(&sample_download(DownloadStatus::Downloading, 0, 0, 0)), "stalledDL");

    assert_eq!(parse_categories("2000, 5030, bad"), vec![2000, 5030]);
    assert_eq!(search_type_filter(&[2000, 5040]), Some("Video"));
    assert_eq!(search_type_filter(&[3010]), Some("Audio"));
    assert_eq!(search_type_filter(&[4000]), Some("Pro"));
    assert_eq!(search_type_filter(&[7020]), Some("Doc"));
    assert_eq!(search_type_filter(&[2000, 3000]), None);

    assert_eq!(category_for_result("Show.S02E05.mkv", &[5040, 2000]), 5040);
    assert_eq!(category_for_result("Film.2026.mkv", &[]), 2000);
    assert_eq!(category_for_result("Album.flac", &[]), 3000);
    assert_eq!(category_for_result("Book.epub", &[]), 7000);
    assert_eq!(category_for_result("Tool.iso", &[]), 4000);
    assert_eq!(category_for_result("notes.txt", &[]), 8000);

    assert_eq!(tv_query("Severance", "2", "4"), "Severance S02E04");
    assert_eq!(tv_query("Severance", "2", ""), "Severance S02");
    assert_eq!(tv_query("Severance", "", ""), "Severance");
    assert_eq!(release_title("My.Show.S01E02.1080p.mkv"), "My.Show.S01E02.1080p");
    assert!(name_matches_query("My.Show.S01E02.1080p.mkv", "my show s01e02"));
    assert!(!name_matches_query("Other.Show.S01E02.mkv", "my show"));

    let caps = torznab_caps();
    assert!(caps.contains("<caps>") && caps.contains("tv-search") && caps.contains("Movies/HD"));
    let err = torznab_error(100, "Bad <key> & \"quote\"");
    assert!(err.contains("Bad &lt;key&gt; &amp; &quot;quote&quot;"));
    assert_eq!(escape_xml("a'b"), "a&apos;b");

    let feed = torznab_feed(
        &[TorznabItem {
            title: "Show.S01E02".to_owned(),
            hash_hex: MD4_HEX.to_owned(),
            file_name: "Show.S01E02.mkv".to_owned(),
            size: 5000,
            category: 5040,
            seeders: 4,
            peers: 9,
            pub_date: "Mon, 14 Dec 2026 12:00:00 +0000".to_owned(),
        }],
        "/torznab/api",
    );
    assert!(feed.contains(&btih) && feed.contains("downloadvolumefactor") && feed.contains("ed2k://|file|"));

    let sonarr = json!({
        "records": [
            {"series": {"title": "Dark"}, "seasonNumber": 1, "episodeNumber": 3},
            {"series": {"title": ""}, "seasonNumber": 1, "episodeNumber": 4}
        ]
    });
    let wanted_tv = parse_sonarr_missing(&sonarr, "sonarr");
    assert_eq!(wanted_tv.len(), 1);
    assert_eq!(wanted_tv[0].query, "Dark S01E03");

    let radarr = json!([
        {"title": "Dune", "year": 2021, "monitored": true, "hasFile": false, "isAvailable": true},
        {"title": "AlreadyHave", "year": 2020, "monitored": true, "hasFile": true, "isAvailable": true}
    ]);
    let wanted_movies = parse_radarr_movies(&radarr, "radarr", 10);
    assert_eq!(wanted_movies.len(), 1);
    assert_eq!(wanted_movies[0].query, "Dune 2021");
}

#[tokio::test]
async fn should_serve_qbit_v2_and_torznab_endpoints_only_when_enabled() {
    let dir = TempDir::new().unwrap();
    let engine = FakeEngine::new(dir.path());
    let token = api_token::load_or_create(&engine.directories().config).unwrap();
    let guard = Arc::new(|_| true);
    let app = ArrBridge::new(engine.clone(), engine.directories().config.clone(), guard).router();

    // Disabled by default -> 404 on both surfaces.
    let disabled = app
        .clone()
        .oneshot(Request::builder().method("GET").uri("/api/v2/app/version").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::NOT_FOUND);
    let disabled_tz = app
        .clone()
        .oneshot(Request::builder().method("GET").uri("/torznab/api?t=caps").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(disabled_tz.status(), StatusCode::NOT_FOUND);

    // Enable bridge + seed a download and search support.
    engine.with(|fake| {
        fake.preferences.arr_bridge_enabled = true;
        fake.preferences.arr_search_wait_seconds = arr_compat::MIN_SEARCH_WAIT_SECONDS;
        fake.adding = true;
        fake.connected = Some(true);
        fake.downloads.push(sample_download(DownloadStatus::Downloading, 2048, 5, 0));
        fake.changing = vec!["pause", "resume", "cancel", "clearCompleted", "priority", "category"];
        fake.searching_as = Some(42);
    });

    // Unauthenticated call returns 403 Forbidden.
    let unauth = app
        .clone()
        .oneshot(Request::builder().method("GET").uri("/api/v2/app/version").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::FORBIDDEN);

    // Wrong login password returns "Fails." without Set-Cookie.
    let bad_login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v2/auth/login")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("username=admin&password=wrong"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_login.status(), StatusCode::OK);
    assert!(bad_login.headers().get(header::SET_COOKIE).is_none());
    let bad_body = axum::body::to_bytes(bad_login.into_body(), 1024).await.unwrap();
    assert_eq!(&bad_body[..], b"Fails.");

    // Valid login issues SID cookie.
    let login = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v2/auth/login")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("username=sonarr&password={token}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let cookie =
        login.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap().split(';').next().unwrap().to_owned();
    assert!(cookie.starts_with("SID="));

    // App version, webapiVersion, buildInfo, preferences, transfer/info.
    for path in [
        "/api/v2/app/version",
        "/api/v2/app/webapiVersion",
        "/api/v2/app/buildInfo",
        "/api/v2/app/preferences",
        "/api/v2/transfer/info",
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder().method("GET").uri(path).header(header::COOKIE, &cookie).body(Body::empty()).unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "path {path}");
    }

    // Create category and list categories.
    let create_cat = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v2/torrents/createCategory")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("category=tv-sonarr"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_cat.status(), StatusCode::OK);

    let cats_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v2/torrents/categories")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let cats_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(cats_res.into_body(), 16 * 1024).await.unwrap()).unwrap();
    assert!(cats_json.get("tv-sonarr").is_some());

    // Add via multipart/form-data with synthetic magnet URI.
    let magnet = magnet_for(MD4_HEX, "Episode.S01E01.mkv", 123456);
    let multipart = format!(
        "--BOUND\r\nContent-Disposition: form-data; name=\"urls\"\r\n\r\n{magnet}\r\n--BOUND\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\ntv-sonarr\r\n--BOUND--\r\n"
    );
    let add_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v2/torrents/add")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "multipart/form-data; boundary=BOUND")
                .body(Body::from(multipart))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(add_res.status(), StatusCode::OK);
    assert_eq!(&axum::body::to_bytes(add_res.into_body(), 1024).await.unwrap()[..], b"Ok.");

    // Info, properties, files, pause, resume, topPrio, setCategory, setShareLimits, delete.
    let btih = btih_for_md4(MD4_HEX);
    let info_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v2/torrents/info?hashes={btih}"))
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let info_json: Value =
        serde_json::from_slice(&axum::body::to_bytes(info_res.into_body(), 16 * 1024).await.unwrap()).unwrap();
    assert_eq!(info_json.as_array().unwrap().len(), 1);
    assert_eq!(info_json[0]["hash"], btih);
    assert_eq!(info_json[0]["state"], "downloading");

    for path in [format!("/api/v2/torrents/properties?hash={btih}"), format!("/api/v2/torrents/files?hash={btih}")] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(&path)
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "path {path}");
    }

    for (ep, form) in [
        ("pause", format!("hashes={btih}")),
        ("resume", format!("hashes={btih}")),
        ("topPrio", format!("hashes={btih}")),
        ("setCategory", format!("hashes={btih}&category=tv-sonarr")),
        ("setShareLimits", format!("hashes={btih}")),
        ("delete", format!("hashes={btih}&deleteFiles=true")),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v2/torrents/{ep}"))
                    .header(header::COOKIE, &cookie)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(form))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "endpoint {ep}");
    }

    // Logout revokes the SID cookie.
    let logout = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v2/auth/logout")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::OK);
    let after_logout = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v2/app/version")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_logout.status(), StatusCode::FORBIDDEN);

    // Torznab: bad key -> XML error 100; caps -> XML caps; unknown t -> XML error 202; empty q -> placeholder RSS.
    let bad_tz = app
        .clone()
        .oneshot(Request::builder().method("GET").uri("/torznab/api?t=caps&apikey=nope").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let bad_tz_body =
        String::from_utf8(axum::body::to_bytes(bad_tz.into_body(), 16 * 1024).await.unwrap().to_vec()).unwrap();
    assert!(bad_tz_body.contains(r#"code="100""#));

    let caps_tz = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/torznab/api?t=caps&apikey={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let caps_body =
        String::from_utf8(axum::body::to_bytes(caps_tz.into_body(), 16 * 1024).await.unwrap().to_vec()).unwrap();
    assert!(caps_body.contains("<caps>"));

    let unknown_tz = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/torznab/api?t=bogus&apikey={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let unknown_body =
        String::from_utf8(axum::body::to_bytes(unknown_tz.into_body(), 16 * 1024).await.unwrap().to_vec()).unwrap();
    assert!(unknown_body.contains(r#"code="202""#));

    let rss_tz = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/torznab/api?t=tvsearch&apikey={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let rss_body =
        String::from_utf8(axum::body::to_bytes(rss_tz.into_body(), 16 * 1024).await.unwrap().to_vec()).unwrap();
    assert!(rss_body.contains("<rss") && rss_body.contains("njMule feed"));

    // Live Torznab tvsearch collects SearchResults until SearchEnded.
    let events_tx = engine.events.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        let _ = events_tx.send(EngineEvent::SearchResults {
            search: 42,
            results: vec![SearchResult {
                hash: MD4_BYTES,
                name: "Dark.S01E03.1080p.mkv".to_owned(),
                size: 987_654_321,
                file_type: Some("Video".to_owned()),
                sources: 12,
                complete_sources: Some(7),
                media: Media::default(),
                origin: Origin::default(),
                spam_rating: 0,
                aich_hash: None,
                aich_disputed: false,
                names: Vec::new(),
            }],
        });
        let _ = events_tx.send(EngineEvent::SearchEnded { search: 42, results: 1 });
    });
    let live_tz = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/torznab/api?t=tvsearch&q=Dark&season=1&ep=3&cat=5040&apikey={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let live_body =
        String::from_utf8(axum::body::to_bytes(live_tz.into_body(), 32 * 1024).await.unwrap().to_vec()).unwrap();
    assert!(live_body.contains("Dark.S01E03.1080p") && live_body.contains(&btih));
}
