// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for Gluetun VPN sidecar port forwarding synchronisation (`upnp::gluetun_port_sync`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::config::schedule::{DayOfWeek, Rule, Schedule};
use njmule_engine::engine::Engine;
use njmule_engine::net::http_route;
use njmule_engine::upnp::gluetun_port_sync::{
    self, DEFAULT_URL, GluetunConfig, GluetunPortSync, GluetunUpdate, POLL_INTERVAL, parse_port_response,
    parse_public_ip_response, parse_vpn_status_response, poll_once, resolve_config, validate_url,
};
use strum::VariantArray;
use tempfile::TempDir;
use tokio::net::TcpListener;

use crate::free_port;

#[derive(Clone)]
struct MockState {
    expected_key: Option<String>,
    port: Arc<Mutex<u16>>,
    vpn_status: String,
    public_ip: String,
}

async fn start_server(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), handle)
}

fn check_key(state: &MockState, headers: &HeaderMap) -> Result<(), StatusCode> {
    if let Some(expected) = &state.expected_key {
        let got = headers.get("x-api-key").and_then(|v| v.to_str().ok());
        if got != Some(expected.as_str()) {
            return Err(StatusCode::UNAUTHORIZED);
        }
    }
    Ok(())
}

#[test]
fn should_parse_gluetun_json_responses_and_reject_invalid_ports() {
    assert_eq!(parse_port_response(r#"{"port":51413}"#).unwrap(), Some(51413));
    assert_eq!(parse_port_response(r#"{"port":0}"#).unwrap(), None);
    assert_eq!(parse_port_response(r#"{}"#).unwrap(), None);
    assert!(parse_port_response(r#"{"port":70000}"#).is_err());
    assert!(parse_port_response("not json").is_err());

    assert_eq!(parse_vpn_status_response(r#"{"status":"running"}"#).as_deref(), Some("running"));
    assert_eq!(parse_vpn_status_response(r#"{"status":"  "}"#), None);
    assert_eq!(parse_public_ip_response(r#"{"public_ip":"198.51.100.7"}"#).as_deref(), Some("198.51.100.7"));
    assert_eq!(parse_public_ip_response(r#"{"public_ip":""}"#), None);
}

#[test]
fn should_validate_urls_redact_api_key_in_debug_and_resolve_env_overrides() {
    assert!(validate_url("http://127.0.0.1:8000").is_ok());
    assert!(validate_url("https://gluetun.internal:8000").is_ok());
    assert!(validate_url("").is_err());
    assert!(validate_url("ftp://127.0.0.1:8000").is_err());
    assert!(validate_url("http://user:pass@127.0.0.1:8000").is_err());

    let cfg = GluetunConfig { enabled: true, url: DEFAULT_URL.to_owned(), api_key: "super-secret-key".to_owned() };
    let rendered = format!("{cfg:?}");
    assert!(!rendered.contains("super-secret-key"));
    assert!(rendered.contains("<redacted>"));

    let prefs = Preferences::default();
    let from_env = resolve_config(&prefs, Some("http://gluetun:8000"), None, Some("file-secret"));
    assert!(from_env.enabled);
    assert_eq!(from_env.url, "http://gluetun:8000");
    assert_eq!(from_env.api_key, "file-secret");

    let env_wins = resolve_config(&prefs, Some("http://gluetun:8000"), Some("env-secret"), Some("file-secret"));
    assert_eq!(env_wins.api_key, "env-secret");
}

#[tokio::test]
async fn should_poll_v340_endpoints_with_api_key_and_report_changes() {
    let state = MockState {
        expected_key: Some("secret-token".to_owned()),
        port: Arc::new(Mutex::new(41234)),
        vpn_status: "running".to_owned(),
        public_ip: "203.0.113.10".to_owned(),
    };
    let app = Router::new()
        .route(
            "/v1/portforward",
            get(|State(s): State<MockState>, headers: HeaderMap| async move {
                check_key(&s, &headers)?;
                let port = *s.port.lock().unwrap();
                Ok::<_, StatusCode>(format!(r#"{{"port":{port}}}"#))
            }),
        )
        .route(
            "/v1/vpn/status",
            get(|State(s): State<MockState>, headers: HeaderMap| async move {
                check_key(&s, &headers)?;
                Ok::<_, StatusCode>(format!(r#"{{"status":"{}"}}"#, s.vpn_status))
            }),
        )
        .route(
            "/v1/publicip/ip",
            get(|State(s): State<MockState>, headers: HeaderMap| async move {
                check_key(&s, &headers)?;
                Ok::<_, StatusCode>(format!(r#"{{"public_ip":"{}"}}"#, s.public_ip))
            }),
        )
        .with_state(state.clone());

    let (base, server) = start_server(app).await;
    let client = http_route::lan_client(Duration::from_secs(5)).unwrap();

    // Missing/wrong key fails cleanly without leaking the key.
    let unauthorized = poll_once(&client, &base, "wrong-key").await;
    assert!(unauthorized.error.as_deref().is_some_and(|e| e.contains("401") && !e.contains("wrong-key")));

    // Correct key returns port, VPN status and public IP.
    let ok = poll_once(&client, &base, "secret-token").await;
    assert_eq!(
        ok,
        GluetunUpdate {
            port: Some(41234),
            vpn_status: Some("running".to_owned()),
            public_ip: Some("203.0.113.10".to_owned()),
            error: None,
        }
    );

    // Background loop emits once on startup and again only when the port changes.
    let seen = Arc::new(Mutex::new(Vec::<GluetunUpdate>::new()));
    let seen_cb = Arc::clone(&seen);
    let sync = GluetunPortSync::start(
        base,
        "secret-token".to_owned(),
        Duration::from_secs(1),
        Arc::new(move |update| seen_cb.lock().unwrap().push(update)),
    );

    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(seen.lock().unwrap()[0].port, Some(41234));

    *state.port.lock().unwrap() = 54321;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    sync.stop().await;
    server.abort();

    let updates = seen.lock().unwrap();
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[1].port, Some(54321));
}

#[tokio::test]
async fn should_fall_back_to_legacy_openvpn_endpoints_on_404() {
    let app = Router::new()
        .route("/v1/openvpn/portforwarded", get(|| async { r#"{"port":39876}"# }))
        .route("/v1/openvpn/status", get(|| async { r#"{"status":"running"}"# }))
        .route("/v1/publicip/ip", get(|| async { r#"{"public_ip":"198.51.100.99"}"# }));

    let (base, server) = start_server(app).await;
    let client = http_route::lan_client(Duration::from_secs(5)).unwrap();
    let update = gluetun_port_sync::poll_once(&client, &base, "").await;
    server.abort();

    assert_eq!(update.error, None);
    assert_eq!(update.port, Some(39876));
    assert_eq!(update.vpn_status.as_deref(), Some("running"));
    assert_eq!(update.public_ip.as_deref(), Some("198.51.100.99"));
}

#[tokio::test]
async fn should_handle_invalid_inputs_network_errors_and_drop_cleanly() {
    let client = http_route::lan_client(Duration::from_secs(2)).unwrap();

    let bad_url = poll_once(&client, "not-a-url", "").await;
    assert!(bad_url.error.is_some());

    let bad_header = poll_once(&client, "http://127.0.0.1:8000", "bad\nkey").await;
    assert!(bad_header.error.as_deref().is_some_and(|e| e.contains("gluetun.apiKey")));

    // Bind and drop a listener so the port refuses connections immediately.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);
    let refused = poll_once(&client, &format!("http://{closed_addr}"), "").await;
    assert!(refused.error.is_some());

    // Dropping GluetunPortSync without calling stop() aborts cleanly.
    let sync = GluetunPortSync::start(
        format!("http://{closed_addr}"),
        String::new(),
        Duration::from_secs(60),
        Arc::new(|_| {}),
    );
    drop(sync);
}

#[tokio::test]
async fn should_sync_engine_ports_report_status_and_disable_via_preferences() {
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target_port = probe.local_addr().unwrap().port();
    drop(probe);

    let fail_now = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let fail_flag = Arc::clone(&fail_now);
    let app = Router::new()
        .route(
            "/v1/portforward",
            get(move |headers: HeaderMap| {
                let fail_flag = Arc::clone(&fail_flag);
                async move {
                    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("engine-key") {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    if fail_flag.load(std::sync::atomic::Ordering::SeqCst) {
                        return Err(StatusCode::INTERNAL_SERVER_ERROR);
                    }
                    Ok::<_, StatusCode>(format!(r#"{{"port":{target_port}}}"#))
                }
            }),
        )
        .route("/v1/vpn/status", get(|| async { r#"{"status":"running"}"# }))
        .route("/v1/publicip/ip", get(|| async { r#"{"public_ip":"198.51.100.42"}"# }));
    let (base, server) = start_server(app).await;

    let tmp = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(&tmp.path().join("njmule")).unwrap();
    std::fs::create_dir_all(&dirs.config).unwrap();
    let initial_tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let init_port = initial_tcp.local_addr().unwrap().port();
    drop(initial_tcp);
    std::fs::write(
        dirs.config.join("njmule.properties"),
        format!(
            "net.tcpPort={init_port}\nnet.udpPort={init_port}\nnet.ed2k.enabled=false\nnet.kad.enabled=false\nnet.autoConnect=false\nnet.upnp=false\ngluetun.enabled=true\ngluetun.url={base}\ngluetun.apiKey=engine-key\n"
        ),
    )
    .unwrap();

    let engine = Engine::start(dirs).await.unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let status = engine.status().await.unwrap();
        if status.gluetun.as_ref().and_then(|g| g.port) == Some(target_port)
            && engine.preferences().tcp_port == target_port
            && engine.preferences().udp_port == target_port
        {
            let g = status.gluetun.unwrap();
            assert_eq!(g.vpn_status.as_deref(), Some("running"));
            assert_eq!(g.public_ip.as_deref(), Some("198.51.100.42"));
            assert_eq!(g.error, None);
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out waiting for Gluetun sync; status={status:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Triggering a config reload to a failing endpoint surfaces the error in status.gluetun.
    fail_now.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut changes = BTreeMap::new();
    changes.insert("gluetun.apiKey".to_owned(), "wrong-key".to_owned());
    engine.update_preferences(&changes).unwrap();
    let err_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let status = engine.status().await.unwrap();
        if status.gluetun.as_ref().and_then(|g| g.error.as_deref()).is_some() {
            break;
        }
        assert!(tokio::time::Instant::now() < err_deadline, "timed out waiting for Gluetun error; status={status:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // Turning Gluetun off clears status.gluetun cleanly.
    let mut off = BTreeMap::new();
    off.insert("gluetun.enabled".to_owned(), "false".to_owned());
    engine.update_preferences(&off).unwrap();
    let off_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let status = engine.status().await.unwrap();
        if status.gluetun.is_none() {
            break;
        }
        assert!(tokio::time::Instant::now() < off_deadline, "timed out waiting for Gluetun off; status={status:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    engine.stop().await;
    server.abort();
}

#[test]
fn should_wait_longer_after_each_failed_poll_up_to_ten_minutes() {
    for (failures, seconds) in [(0, 60), (1, 60), (2, 120), (3, 240), (4, 480), (5, 600), (40, 600)] {
        let pause = gluetun_port_sync::pause_after(POLL_INTERVAL, failures);

        assert_eq!(pause, Duration::from_secs(seconds), "after {failures} failures");
    }
}

#[tokio::test]
async fn should_keep_the_limits_of_a_schedule_rule_out_of_the_preferences_it_saves() {
    let port = free_port::free_port();
    let app = Router::new().route("/v1/portforward", get(move || async move { format!(r#"{{"port":{port}}}"#) }));
    let (base, server) = start_server(app).await;
    let tmp = TempDir::new().unwrap();
    let engine = given_an_engine_limited_by_its_schedule(&tmp, 300, 50).await;

    let on = [("gluetun.enabled", "true".to_owned()), ("gluetun.url", base)];
    engine.update_preferences(&on.map(|(key, value)| (key.to_owned(), value)).into_iter().collect()).unwrap();

    then_the_port_becomes(&engine, port).await;
    assert_eq!(engine.preferences().max_upload_kibps, 300);
    engine.stop().await;
    server.abort();
}

// An engine whose upload limit of `own` KiB/s a rule that always holds replaces with `ruled`.
async fn given_an_engine_limited_by_its_schedule(folder: &TempDir, own: u32, ruled: u32) -> Engine {
    let dirs = AppDirectories::under_root(&folder.path().join("njmule")).unwrap();
    std::fs::create_dir_all(&dirs.config).unwrap();
    let offline = "net.ed2k.enabled=false\nnet.kad.enabled=false\nnet.autoConnect=false\nnet.upnp=false\n";
    let port = free_port::free_port();
    std::fs::write(
        dirs.config.join("njmule.properties"),
        format!("net.tcpPort={port}\nnet.udpPort={port}\nlimits.uploadKiBps={own}\n{offline}"),
    )
    .unwrap();
    let engine = Engine::start(dirs).await.unwrap();
    let rule =
        Rule { days: DayOfWeek::VARIANTS.iter().copied().collect(), upload_kibps: Some(ruled), ..Rule::new("always") };
    engine.update_schedule(Schedule { rules: vec![rule] }).await.unwrap();
    assert!(engine.active_rule().await.is_some());
    engine
}

async fn then_the_port_becomes(engine: &Engine, port: u16) {
    let synced = async {
        while engine.preferences().tcp_port != port {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), synced).await.expect("the port synced");
}
