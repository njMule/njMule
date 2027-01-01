// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Manual and automatic PowerShare, source availability estimation, upload queue lanes, and API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use njmule_engine::api::shared_file_info::SharedFileInfo;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::shared_files::SharedFile;
use njmule_engine::files::source_availability::{
    CACHE_EXPIRE, CACHE_FRESH, LOOKUP_INTERVAL, Lookup, SourceAvailability,
};
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle};
use njmule_engine::protocol::ed2k::client_messages;
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::packet::frame_limits;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::remote::remote_api;
use njmule_engine::search::search_expr::SearchExpr;
use njmule_engine::server::server_list::Address;
use njmule_engine::upload::credits::{self, Credits};
use njmule_engine::upload::power_share::{
    self, AUTO_HYSTERESIS, PowerShareFileMode, PowerShareGlobal, PowerSharePolicy, PowerShareState,
};
use njmule_engine::upload::upload_manager::{self, UploadManager};
use njmule_engine::upload::uploadable::Uploadable;
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tower::ServiceExt;

use crate::flow_lab::{self, FakeServer, Recorder, ServerConfig};
use crate::free_port;
use crate::scripted_source::{Link, ScriptedSource};

fn hash(byte: u8) -> [u8; 16] {
    [byte; 16]
}

fn hello(user: u8, port: u16) -> Hello {
    Hello::of(
        hash(user),
        0x0102_0300 + u32::from(user),
        port,
        &Ours { nick: &format!("peer-{user}"), udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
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

#[test]
fn should_take_the_most_of_what_clients_the_server_and_kad_tell() {
    let (file, now) = (hash(0x11), Instant::now());
    for (local, server, found_on_kad, complete) in [
        (None, None, 0, None),
        (Some(2), None, 0, Some(2)),
        (Some(2), Some((5, 9)), 0, Some(5)),
        (Some(6), Some((5, 9)), 0, Some(6)),
        // Ten on Kad, of which three ask us for the rest.
        (None, None, 10, Some(7)),
        // The server tells that a third of the sources have it whole.
        (None, Some((3, 9)), 30, Some(10)),
        // Too few sources to tell.
        (None, Some((1, 2)), 10, Some(7)),
        // Kad found only those that ask us.
        (None, None, 2, Some(1)),
        // A server that knows of no complete source does not count us.
        (None, Some((0, 9)), 0, None),
    ] {
        let mut availability = SourceAvailability::default();
        availability.next_lookup(&[file], true, true, now);
        availability.record_local(file, local, 3, now);
        if let Some((complete, total)) = server {
            availability.record_server(file, complete, total, now);
        }
        (0..found_on_kad).for_each(|user| availability.record_kad(&file, hash(user)));

        let estimated = availability.complete_sources(&file, now);

        assert_eq!(estimated, complete, "{local:?} told, {server:?} on the server, {found_on_kad} on Kad");
    }
}

#[test]
fn should_forget_what_was_told_too_long_ago() {
    let (file, now) = (hash(0x11), Instant::now());
    let mut availability = SourceAvailability::default();
    availability.record_server(file, 5, 9, now);

    for (later, complete) in [(CACHE_EXPIRE - Duration::from_secs(1), Some(5)), (CACHE_EXPIRE, None)] {
        assert_eq!(availability.complete_sources(&file, now + later), complete);
    }
}

#[test]
fn should_ask_each_network_about_a_file_once_in_twelve_hours_and_about_one_file_a_minute() {
    let (first, second, start) = (hash(0x11), hash(0x22), Instant::now());
    let mut availability = SourceAvailability::default();
    let about = |file, server, kad| Some(Lookup { file, server, kad });
    for (at, server, kad, lookup) in [
        (Duration::ZERO, true, false, about(first, true, false)),
        (LOOKUP_INTERVAL - Duration::from_secs(1), true, false, None),
        (LOOKUP_INTERVAL, true, false, about(second, true, false)),
        // Kad is connected later.
        (LOOKUP_INTERVAL * 2, true, true, about(first, false, true)),
        (LOOKUP_INTERVAL * 3, true, true, about(second, false, true)),
        (LOOKUP_INTERVAL * 4, true, true, None),
        (CACHE_FRESH, true, true, about(first, true, false)),
    ] {
        assert_eq!(availability.next_lookup(&[first, second], server, kad, start + at), lookup, "after {at:?}");
    }
}

#[test]
fn should_decide_anew_once_the_first_count_comes() {
    let (file, now) = (hash(0x11), Instant::now());
    let policy = PowerSharePolicy { global: PowerShareGlobal::Auto, ..PowerSharePolicy::default() };
    let mut state = PowerShareState::default();
    let mut decide = |complete, after| {
        state.evaluate(file, "rare.bin", 4096, 0, complete, &policy, now + Duration::from_secs(after))
    };

    assert!(!decide(None, 0), "nobody told yet");
    assert!(decide(Some(1), 10), "rare, whatever was guessed before");
    assert!(decide(Some(9), 20), "held for a while once counted");
}

#[test]
fn should_enforce_powershare_slot_cap_and_reserve_at_least_one_normal_slot() {
    assert_eq!(power_share::max_power_share_slots(0, 75, true), 0);
    assert_eq!(power_share::max_power_share_slots(1, 75, true), 0);
    assert_eq!(power_share::max_power_share_slots(1, 75, false), 1);
    assert_eq!(power_share::max_power_share_slots(2, 75, true), 1);
    assert_eq!(power_share::max_power_share_slots(4, 75, true), 3);
    assert_eq!(power_share::max_power_share_slots(4, 95, true), 3); // never starves normal slot
    assert_eq!(power_share::max_power_share_slots(4, 75, false), 4); // no normal peers waiting -> all slots usable
    assert_eq!(power_share::max_power_share_slots(10, 50, true), 5);
}

#[test]
fn should_evaluate_auto_powershare_hysteresis_stop_copies_keywords_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(power_share::FILE_NAME);
    let t0 = Instant::now();
    let h_rare = hash(0xaa);
    let h_other = hash(0xbb);

    // Enum parsing & display round-trip.
    assert_eq!("AUTO".parse::<PowerShareGlobal>().unwrap(), PowerShareGlobal::Auto);
    assert_eq!("ON".parse::<PowerShareGlobal>().unwrap().to_string(), "ON");
    assert!("INVALID".parse::<PowerShareGlobal>().is_err());
    assert_eq!("on".parse::<PowerShareFileMode>().unwrap(), PowerShareFileMode::On);
    assert!("bogus".parse::<PowerShareFileMode>().is_err());

    let mut state = PowerShareState::load(&file);
    assert_eq!(state.mode(&h_rare), PowerShareFileMode::Default);

    // Persist per-file overrides and reload.
    state.set_mode(h_rare, PowerShareFileMode::Auto);
    state.set_mode(h_other, PowerShareFileMode::On);
    state.save(&file).unwrap();
    let mut reloaded = PowerShareState::load(&file);
    assert_eq!(reloaded.mode(&h_rare), PowerShareFileMode::Auto);
    assert_eq!(reloaded.mode(&h_other), PowerShareFileMode::On);

    // Policy with keywords + stop copies.
    let policy = PowerSharePolicy::from_raw(PowerShareGlobal::Off, 75, 3, "ubuntu | debian");
    // Explicit On always active regardless of keywords or global Off.
    assert!(reloaded.evaluate(h_other, "random.bin", 1000, 10_000, Some(99), &policy, t0));

    // Auto with non-matching keyword stays off.
    assert!(!reloaded.evaluate(h_rare, "fedora.iso", 1000, 0, Some(1), &policy, t0));

    // Reset auto hysteresis via set_mode, then match keyword with <= 2 complete sources -> turns ON.
    reloaded.set_mode(h_rare, PowerShareFileMode::Auto);
    assert!(reloaded.evaluate(h_rare, "ubuntu-24.04.iso", 1000, 0, Some(2), &policy, t0));

    // Sources jump to 6 within 30 min hysteresis -> stays ON.
    assert!(reloaded.evaluate(h_rare, "ubuntu-24.04.iso", 1000, 0, Some(6), &policy, t0 + Duration::from_secs(600)));

    // After 30 min hysteresis with >= 5 sources -> turns OFF.
    let t_after = t0 + AUTO_HYSTERESIS + Duration::from_secs(1);
    assert!(!reloaded.evaluate(h_rare, "ubuntu-24.04.iso", 1000, 0, Some(5), &policy, t_after));

    // Drops back to 1 source within hysteresis -> stays OFF.
    assert!(!reloaded.evaluate(
        h_rare,
        "ubuntu-24.04.iso",
        1000,
        0,
        Some(1),
        &policy,
        t_after + Duration::from_secs(60)
    ));

    // After another 30 min hysteresis -> turns ON again.
    let t_again = t_after + AUTO_HYSTERESIS + Duration::from_secs(1);
    assert!(reloaded.evaluate(h_rare, "ubuntu-24.04.iso", 1000, 0, Some(1), &policy, t_again));

    // Reaching stop_copies (3 * 1000 = 3000 bytes) turns OFF immediately regardless of hysteresis.
    assert!(!reloaded.evaluate(h_rare, "ubuntu-24.04.iso", 1000, 3000, Some(0), &policy, t_again));
    assert!(!power_share::stop_copies_reached(1000, 2999, 3));
    assert!(power_share::stop_copies_reached(1000, 3000, 3));
    assert!(!power_share::stop_copies_reached(1000, 10_000, 0));

    // Clearing override back to Default removes it from persisted file.
    reloaded.set_mode(h_rare, PowerShareFileMode::Default);
    reloaded.retain_auto_for(&HashSet::new());
    reloaded.save(&file).unwrap();
    assert_eq!(PowerShareState::load(&file).mode(&h_rare), PowerShareFileMode::Default);
}

#[tokio::test]
async fn should_serve_friend_then_powershare_then_normal_while_reserving_one_normal_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (reads_tx, _reads_rx) = mpsc::unbounded_channel();
    let (events_tx, _events_rx) = mpsc::unbounded_channel();
    let credits = Credits::load(dir.path(), credits::system_clock());
    let settings = upload_manager::Settings {
        max_upload_kibps: 0,
        upload_capacity_kibps: 0,
        max_slots: 2,
        slot_speed_kibps: 0,
        queue_size: 100,
        save_wait_time: false,
        obfuscation: false,
        friend_slot: None,
    };
    let mut manager = UploadManager::new(reads_tx, credits, settings);
    let ps_file = hash(0x55);
    let normal_file = hash(0x66);
    manager.set_power_shared(move |f| *f == ps_file);
    manager.set_power_share_slot_percent(75); // with 2 max_slots and normal waiting -> at most 1 PowerShare slot

    let data_path = dir.path().join("f.bin");
    fs::write(&data_path, vec![0u8; 4096]).unwrap();

    let find = |file: &[u8; 16]| {
        if *file == ps_file || *file == normal_file {
            Some(Uploadable {
                hash: *file,
                name: "f.bin".to_owned(),
                size: 4096,
                data: data_path.clone(),
                part_hashes: Vec::new(),
                parts: None,
                aich_hash: None,
            })
        } else {
            None
        }
    };
    let visible: Option<Vec<SharedFile>> = None;
    let sources = |_: &[u8; 16]| None;
    let ours = hello(0x01, 4662);
    let t0 = Instant::now();

    // First occupy both slots with two initial peers so the next 3 peers all enter the waiting queue.
    let mut links = Vec::new();
    let mut blockers = Vec::new();
    for (idx, user) in [1u8, 2u8].into_iter().enumerate() {
        let addr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, user));
        let handle = make_link(idx as u64 + 1, addr, 4662, &events_tx);
        let peer = hello(user, 4662);
        let start_req = client_messages::for_file(client::STARTUPLOADREQ, &normal_file);
        manager.received(&handle, &peer, true, &start_req, &ours, &find, &visible, &sources, t0);
        blockers.push(handle.id());
        links.push(handle);
    }
    assert_eq!(manager.slot_count(), 2);

    // Enqueue 1 normal peer first, then 2 PowerShare peers slightly later.
    for (idx, (user, file, delay)) in [
        (10u8, normal_file, Duration::from_secs(1)),
        (20u8, ps_file, Duration::from_secs(2)),
        (21u8, ps_file, Duration::from_secs(3)),
    ]
    .into_iter()
    .enumerate()
    {
        let addr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, user));
        let handle = make_link(idx as u64 + 10, addr, 4662, &events_tx);
        let peer = hello(user, 4662);
        let start_req = client_messages::for_file(client::STARTUPLOADREQ, &file);
        manager.received(&handle, &peer, true, &start_req, &ours, &find, &visible, &sources, t0 + delay);
        links.push(handle);
    }

    // PowerShare peers rank ahead of the normal peer even though the normal peer waited longer.
    let rank_ps = manager.rank_of(&hash(20), t0 + Duration::from_secs(4)).unwrap();
    let rank_normal = manager.rank_of(&hash(10), t0 + Duration::from_secs(4)).unwrap();
    assert!(rank_ps < rank_normal, "PowerShare peer ({rank_ps}) should rank ahead of normal ({rank_normal})");

    // Close both blocker slots and run tick: 1 slot goes to PowerShare (user 20), 1 MUST go to Normal (user 10).
    for id in blockers {
        manager.closed(id);
    }
    manager.tick(settings, &find, t0 + Duration::from_secs(5));
    let uploads = manager.uploads(t0 + Duration::from_secs(5));
    let active_users: HashSet<[u8; 16]> = uploads.iter().filter(|u| u.sent.is_some()).map(|u| u.user_hash).collect();
    assert_eq!(active_users.len(), 2);
    assert!(active_users.contains(&hash(20)), "first slot should serve PowerShare peer");
    assert!(active_users.contains(&hash(10)), "second slot must be reserved for normal peer");
    assert!(!active_users.contains(&hash(21)), "second PowerShare peer must wait while cap is full");

    drop(links);
}

#[tokio::test]
async fn should_configure_powershare_end_to_end_via_engine_and_rest_api() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = AppDirectories::under_root(dir.path()).unwrap();
    dirs.create_all().unwrap();
    fs::create_dir_all(&dirs.downloads).unwrap();
    fs::write(dirs.downloads.join("rare-release.mkv"), vec![0x42u8; 8192]).unwrap();

    let mut switches = Switches::of(&[]);
    switches.automatic_connections = false;
    let engine = Engine::start_with(dirs.clone(), switches).await.unwrap();

    // Wait for the shared file to be hashed.
    let shared_file = {
        let mut found = None;
        for _ in 0..80 {
            let list = engine.shared_files().await;
            if let Some(item) = list.into_iter().find(|f| f.name == "rare-release.mkv") {
                found = Some(item);
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        found.expect("shared file should be hashed")
    };
    assert_eq!(shared_file.power_share, PowerShareFileMode::Default);
    assert!(!shared_file.power_share_active);

    // Call PUT /api/v1/shared/{hash}/powershare through the remote API router.
    let (_stop_tx, stop_rx) = watch::channel(false);
    let router = remote_api::router(engine.clone(), None, stop_rx, None, None);
    let hash_hex = data_encoding::HEXUPPER.encode(&shared_file.hash);

    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/shared/{hash_hex}/powershare"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"mode":"on"}"#))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // GET /shared reflects powerShare = "on" and powerShareActive = true.
    let list_req = Request::builder().method(Method::GET).uri("/shared").body(Body::empty()).unwrap();
    let list_resp = router.clone().oneshot(list_req).await.unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(list_resp.into_body(), 1024 * 1024).await.unwrap();
    let items: Value = serde_json::from_slice(&body).unwrap();
    let entry = items.as_array().unwrap().iter().find(|v| v["hash"] == hash_hex).unwrap();
    assert_eq!(entry["powerShare"], "on");
    assert_eq!(entry["powerShareActive"], true);

    // Invalid mode returns 400; unknown file hash returns 404.
    let bad = Request::builder()
        .method(Method::PUT)
        .uri(format!("/shared/{hash_hex}/powershare"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"mode":"turbo"}"#))
        .unwrap();
    assert_eq!(router.clone().oneshot(bad).await.unwrap().status(), StatusCode::BAD_REQUEST);

    let missing = Request::builder()
        .method(Method::PUT)
        .uri(format!("/shared/{}/powershare", "FF".repeat(16)))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"mode":"on"}"#))
        .unwrap();
    assert_eq!(router.clone().oneshot(missing).await.unwrap().status(), StatusCode::NOT_FOUND);

    // Global preference upload.powerShare=ON activates files set to Default.
    assert!(engine.set_power_share(shared_file.hash, PowerShareFileMode::Default).await);
    let mut changes = BTreeMap::new();
    changes.insert("upload.powerShare".to_owned(), "ON".to_owned());
    changes.insert("upload.powerShareSlotPercent".to_owned(), "60".to_owned());
    changes.insert("upload.powerShareStopCopies".to_owned(), "5".to_owned());
    changes.insert("upload.powerShareKeywords".to_owned(), "rare".to_owned());
    engine.update_preferences(&changes).unwrap();

    let updated = engine.shared_files().await.into_iter().find(|f| f.hash == shared_file.hash).unwrap();
    assert_eq!(updated.power_share, PowerShareFileMode::Default);
    assert!(updated.power_share_active);

    // Persist file exists in config dir.
    assert!(dirs.config.join(power_share::FILE_NAME).exists());

    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn should_power_share_a_file_somebody_waits_for_once_the_server_counts_few_complete_sources() {
    let Some(lan) = flow_lab::lan_address() else {
        return;
    };
    for (complete, active) in [(1, true), (40, false)] {
        let mut counting = Counting::start(lan, complete).await;

        counting.when_a_client_asks_for_the_file().await;

        counting.then_the_file_has_complete_sources(complete).await;
        counting.then_it_is_power_shared(active).await;
    }
}

/// An engine that shares a file and decides by itself whether to PowerShare it, and a server that counts its sources.
struct Counting {
    engine: Engine,
    _server: FakeServer,
    _profile: tempfile::TempDir,
    asking: Option<Link>,
}

impl Counting {
    async fn start(address: Ipv4Addr, complete: u32) -> Self {
        let config =
            ServerConfig { client_id: flow_lab::high_id(address), welcome: String::new(), results: Vec::new() };
        let server = FakeServer::start(address, config, &mut Recorder::default()).await;
        server.answer_searches(move |expression| {
            let SearchExpr::Keyword(word) = expression else {
                return Vec::new();
            };
            let Some(hash) = word.strip_prefix("ed2k::") else {
                return Vec::new();
            };
            let mut file = FakeServer::file("rare.bin", 8192, complete.into());
            file.hash = hex::decode(hash).unwrap().try_into().unwrap();
            vec![file]
        });
        let profile = tempfile::tempdir().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        dirs.create_all().unwrap();
        fs::create_dir_all(&dirs.downloads).unwrap();
        fs::write(dirs.downloads.join("rare.bin"), vec![0x42u8; 8192]).unwrap();
        let port = free_port::free_port();
        let preferences =
            format!("net.tcpPort={port}\nsecurity.filterLan=false\nnet.kad.enabled=false\nupload.powerShare=AUTO\n");
        fs::write(dirs.config.join("njmule.properties"), preferences).unwrap();
        let engine = Engine::start_with(dirs, Switches::QUIET).await.unwrap();
        engine.connect_server(Some(Address::new(u32::from(address), server.port()))).await.unwrap();
        let counting = Self { engine, _server: server, _profile: profile, asking: None };
        counting.until("the file is shared", |file| file.hash != [0; 16]).await;
        counting
    }

    async fn when_a_client_asks_for_the_file(&mut self) {
        let file = self.engine.shared_files().await[0].hash;
        let mut link = ScriptedSource::call(self.engine.listen_port(), &hello(7, 4662)).await;
        link.send(&client_messages::for_file(client::STARTUPLOADREQ, &file)).await;
        self.asking = Some(link);
    }

    async fn then_the_file_has_complete_sources(&self, complete: u32) {
        self.until("the server counted", |file| file.complete_sources == Some(complete)).await;
    }

    async fn then_it_is_power_shared(&self, active: bool) {
        assert_eq!(self.engine.shared_files().await[0].power_share_active, active);
    }

    async fn until(&self, what: &str, is: impl Fn(&SharedFileInfo) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !self.engine.shared_files().await.first().is_some_and(&is) {
            assert!(Instant::now() < deadline, "waited in vain: {what}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
