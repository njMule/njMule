// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Streamable HTTP MCP server (`POST /mcp`) and stdio bridge (`njmule --mcp-bridge`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::io::Cursor;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use njmule_engine::api::download_info::{DownloadInfo, DownloadPriority, DownloadStatus};
use njmule_engine::api::engine_event::EngineEvent;
use njmule_engine::api::search_result::{Media, Origin, SearchResult};
use njmule_engine::app::launch_options::{Action, LaunchOptions};
use njmule_engine::app::mcp_bridge;
use njmule_engine::files::part_file::PartMap;
use njmule_engine::remote::api_token;
use njmule_engine::remote::mcp_server::{McpServer, origin_allowed, tool_definitions};
use njmule_engine::remote::passwords;
use njmule_engine::remote::remote_api::Guard;
use njmule_engine::remote::web_app::WebApp;
use njmule_engine::remote::web_ui::WebUi;
use njmule_engine::remote::web_ui_settings::WebUiSettings;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::fake_engine::FakeEngine;

fn allow_all() -> Guard {
    Arc::new(|_| true)
}

fn sample_download(byte: u8, name: &str) -> DownloadInfo {
    DownloadInfo {
        hash: [byte; 16],
        name: name.to_owned(),
        size: 1024,
        completed: 512,
        status: DownloadStatus::Downloading,
        priority: DownloadPriority::Normal,
        category: 0,
        sources: 3,
        transferring: 1,
        bytes_per_second: 128,
        preview_first: false,
        auto_swap: false,
        parts: PartMap { size: 1024, missing: Vec::new(), requested: Vec::new(), sources: Vec::new() },
    }
}

async fn send_mcp(
    router: &axum::Router,
    method: Method,
    token: Option<&str>,
    use_api_key_header: bool,
    origin: Option<&str>,
    host: Option<&str>,
    body: &str,
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri("/mcp");
    if let Some(tok) = token {
        if use_api_key_header {
            builder = builder.header("x-api-key", tok);
        } else {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
        }
    }
    if let Some(o) = origin {
        builder = builder.header(header::ORIGIN, o);
    }
    if let Some(h) = host {
        builder = builder.header(header::HOST, h);
    }
    let req = builder.body(Body::from(body.to_owned())).unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    let json_val = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json_val)
}

#[tokio::test]
async fn should_enforce_opt_in_method_origin_and_token_auth() {
    let dir = tempfile::tempdir().unwrap();
    let engine = FakeEngine::new(dir.path());
    let config = engine.dirs.config.clone();
    std::fs::create_dir_all(&config).unwrap();
    let token = api_token::load_or_create(&config).unwrap();
    let router = McpServer::new(engine.clone(), config, allow_all()).router();

    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();

    // Disabled by default -> 404.
    let (status, _, _) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &ping).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Enable MCP.
    engine.fake.lock().unwrap().preferences.mcp_enabled = true;

    // GET -> 405 with Allow: POST.
    let (status, headers, _) = send_mcp(&router, Method::GET, Some(&token), false, None, None, "").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(headers.get(header::ALLOW).and_then(|v| v.to_str().ok()), Some("POST"));

    // Cross-site Origin -> 403.
    let (status, _, _) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        Some("https://evil.example"),
        Some("localhost:4711"),
        &ping,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Missing or wrong token -> 401 + WWW-Authenticate: Bearer.
    let (status, headers, _) = send_mcp(&router, Method::POST, None, false, None, None, &ping).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(headers.get(header::WWW_AUTHENTICATE).and_then(|v| v.to_str().ok()), Some("Bearer"));

    let (status, _, _) = send_mcp(&router, Method::POST, Some("wrong-token"), false, None, None, &ping).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Valid X-API-Key and matching Origin -> 200.
    let (status, _, body) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        true,
        Some("http://localhost:4711"),
        Some("localhost:4711"),
        &ping,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["id"], 1);
    assert_eq!(body["result"], json!({}));
}

#[tokio::test]
async fn should_handle_json_rpc_lifecycle_and_protocol_errors() {
    let dir = tempfile::tempdir().unwrap();
    let engine = FakeEngine::new(dir.path());
    engine.fake.lock().unwrap().preferences.mcp_enabled = true;
    engine.fake.lock().unwrap().preferences.mcp_read_only = false;
    let config = engine.dirs.config.clone();
    std::fs::create_dir_all(&config).unwrap();
    let token = api_token::load_or_create(&config).unwrap();
    let router = McpServer::new(engine, config, allow_all()).router();

    // Parse error.
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, "{bad").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], -32700);

    // Non-object payload.
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, "[]").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], -32600);

    // Client response object -> 202 Accepted.
    let (status, _, _) =
        send_mcp(&router, Method::POST, Some(&token), false, None, None, r#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Invalid request (missing method).
    let (status, _, body) =
        send_mcp(&router, Method::POST, Some(&token), false, None, None, r#"{"jsonrpc":"2.0","id":2}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], -32600);

    // Notification (no id) -> 202 Accepted.
    let notif = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    let (status, _, _) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &notif).await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // initialize with known and unknown protocolVersion.
    let init_known =
        json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "2024-11-05"}})
            .to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &init_known).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(body["result"]["serverInfo"]["name"], "njmule");

    let init_fallback =
        json!({"jsonrpc": "2.0", "id": "b", "method": "initialize", "params": {"protocolVersion": "1999-01-01"}})
            .to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &init_fallback).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["protocolVersion"], "2025-03-26");

    // server/discover.
    let discover = json!({"jsonrpc": "2.0", "id": 3, "method": "server/discover"}).to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &discover).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["result"]["supportedVersions"].as_array().unwrap().contains(&json!("2025-03-26")));

    // tools/list.
    let list = json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}).to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &list).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["tools"].as_array().unwrap().len(), tool_definitions(false).len());

    // Unknown method -> 404 + -32601.
    let unknown = json!({"jsonrpc": "2.0", "id": 5, "method": "no/such"}).to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &unknown).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], -32601);

    // tools/call missing tool name -> -32602.
    let missing_name = json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {}}).to_string();
    let (status, _, body) = send_mcp(&router, Method::POST, Some(&token), false, None, None, &missing_name).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["error"]["code"], -32602);
}

#[tokio::test]
async fn should_execute_mcp_tools_with_pagination_search_and_confirm_guards() {
    let dir = tempfile::tempdir().unwrap();
    let engine = FakeEngine::new(dir.path());
    {
        let mut fake = engine.fake.lock().unwrap();
        fake.preferences.mcp_enabled = true;
        fake.preferences.mcp_read_only = false;
        fake.downloads = vec![
            sample_download(0x11, "alpha.mkv"),
            sample_download(0x22, "beta.mkv"),
            sample_download(0x33, "gamma.mkv"),
        ];
        fake.pausing = Some([0x11; 16]);
        fake.adding = true;
        fake.shared_hashes.insert([0x44; 16]);
        fake.searching_as = Some(7);
        fake.changing = vec!["stop_download"];
        fake.connected = Some(true);
    }
    let config = engine.dirs.config.clone();
    std::fs::create_dir_all(&config).unwrap();
    let token = api_token::load_or_create(&config).unwrap();
    let router = McpServer::new(engine.clone(), config, allow_all()).router();

    let call = |id: u64, name: &str, args: Value| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": args}})
            .to_string()
    };

    // get_status & paginated list_downloads / list_uploads / list_shared_files / list_servers.
    let (status, _, body) =
        send_mcp(&router, Method::POST, Some(&token), false, None, None, &call(1, "get_status", json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], false);

    let (_, _, body) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(2, "list_downloads", json!({"limit": 2, "offset": 1})),
    )
    .await;
    assert_eq!(body["result"]["structuredContent"]["total"], 3);
    assert_eq!(body["result"]["structuredContent"]["offset"], 1);
    assert_eq!(body["result"]["structuredContent"]["items"].as_array().unwrap().len(), 2);

    for tool_name in ["list_uploads", "list_shared_files", "list_servers"] {
        let (_, _, resp) =
            send_mcp(&router, Method::POST, Some(&token), false, None, None, &call(3, tool_name, json!({}))).await;
        assert_eq!(resp["result"]["isError"], false);
    }

    // Network connect/disconnect tools.
    for (tool_name, args, expect_err) in [
        ("connect_server", json!({"address": "198.51.100.10:4661"}), true),
        ("connect_server", json!({}), true),
        ("disconnect_server", json!({}), false),
        ("connect_kad", json!({}), false),
        ("disconnect_kad", json!({}), false),
    ] {
        let (_, _, resp) =
            send_mcp(&router, Method::POST, Some(&token), false, None, None, &call(4, tool_name, args)).await;
        assert_eq!(resp["result"]["isError"], expect_err);
    }
    let (_, _, bad_addr) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(5, "connect_server", json!({"address": "not-an-address"})),
    )
    .await;
    assert_eq!(bad_addr["result"]["isError"], true);

    // Search lifecycle: start -> inject event results & ended -> poll search_results.
    let (_, _, started) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(6, "search_start", json!({"query": "ubuntu iso", "scope": "kad"})),
    )
    .await;
    assert_eq!(started["result"]["structuredContent"]["searchId"], 7);

    let sample_result = SearchResult {
        hash: [0xaa; 16],
        name: "ubuntu-24.04.iso".to_owned(),
        size: 4096,
        sources: 12,
        complete_sources: Some(9),
        file_type: Some("Pro".to_owned()),
        aich_hash: None,
        aich_disputed: false,
        media: Media::default(),
        names: Vec::new(),
        spam_rating: 0,
        origin: Origin::default(),
    };
    let _ = engine.events.send(EngineEvent::SearchResults { search: 7, results: vec![sample_result] });
    let _ = engine.events.send(EngineEvent::SearchEnded { search: 7, results: 1 });
    tokio::task::yield_now().await;
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;

    let (_, _, polled) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(7, "search_results", json!({"searchId": 7})),
    )
    .await;
    assert_eq!(polled["result"]["isError"], false);
    assert_eq!(polled["result"]["structuredContent"]["done"], true);
    assert_eq!(polled["result"]["structuredContent"]["total"], 1);
    assert!(polled["result"]["structuredContent"]["items"][0]["link"].as_str().unwrap().starts_with("ed2k://|file|"));

    // Invalid search args & unknown searchId.
    let (_, _, bad_q) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(8, "search_start", json!({"query": "  "})),
    )
    .await;
    assert_eq!(bad_q["result"]["isError"], true);
    let (_, _, bad_scope) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(9, "search_start", json!({"query": "ok", "scope": "bogus"})),
    )
    .await;
    assert_eq!(bad_scope["result"]["isError"], true);
    let (_, _, bad_sid) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(10, "search_results", json!({"searchId": 999})),
    )
    .await;
    assert_eq!(bad_sid["result"]["isError"], true);

    // Download actions: add, pause, resume, stop, cancel (with/without confirm), clear_completed (with/without confirm).
    let link = format!("ed2k://|file|movie.mkv|4096|{}|/", "11".repeat(16));
    let (_, _, added) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(11, "add_download", json!({"link": link, "category": 1, "paused": true})),
    )
    .await;
    assert_eq!(added["result"]["isError"], false);

    let (_, _, bad_link) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(12, "add_download", json!({"link": "http://bad"})),
    )
    .await;
    assert_eq!(bad_link["result"]["isError"], true);

    let shared_link = format!("ed2k://|file|owned.mkv|4096|{}|/", "44".repeat(16));
    let (_, _, shared_err) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(120, "add_download", json!({"link": shared_link})),
    )
    .await;
    assert_eq!(shared_err["result"]["isError"], true);

    let hash_hex = "11".repeat(16);
    let (_, _, paused) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(13, "pause_download", json!({"hash": hash_hex})),
    )
    .await;
    assert_eq!(paused["result"]["isError"], false);

    let (_, _, resumed) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(14, "resume_download", json!({"hash": hash_hex})),
    )
    .await;
    assert_eq!(resumed["result"]["isError"], true);

    let (_, _, stopped) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(15, "stop_download", json!({"hash": hash_hex})),
    )
    .await;
    assert_eq!(stopped["result"]["isError"], false);

    // Destructive guards.
    let (_, _, cancel_no_confirm) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(16, "cancel_download", json!({"hash": hash_hex})),
    )
    .await;
    assert_eq!(cancel_no_confirm["result"]["isError"], true);

    let (_, _, cancel_confirmed) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(17, "cancel_download", json!({"hash": hash_hex, "confirm": true})),
    )
    .await;
    assert_eq!(cancel_confirmed["result"]["isError"], true); // FakeEngine returns false

    let (_, _, clear_no_confirm) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(18, "clear_completed_downloads", json!({})),
    )
    .await;
    assert_eq!(clear_no_confirm["result"]["isError"], true);

    let (_, _, clear_confirmed) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(19, "clear_completed_downloads", json!({"confirm": true})),
    )
    .await;
    assert_eq!(clear_confirmed["result"]["isError"], false);
    assert_eq!(clear_confirmed["result"]["structuredContent"]["cleared"], 0);

    // Invalid hash & unknown tool.
    let (_, _, bad_hash) = send_mcp(
        &router,
        Method::POST,
        Some(&token),
        false,
        None,
        None,
        &call(20, "pause_download", json!({"hash": "zz"})),
    )
    .await;
    assert_eq!(bad_hash["result"]["isError"], true);
    let (_, _, unknown_tool) =
        send_mcp(&router, Method::POST, Some(&token), false, None, None, &call(21, "no_such_tool", json!({}))).await;
    assert_eq!(unknown_tool["result"]["isError"], true);
}

#[tokio::test]
async fn should_serve_mcp_over_web_ui_and_stdio_bridge() {
    let dir = tempfile::tempdir().unwrap();
    let engine = FakeEngine::new(dir.path());
    engine.fake.lock().unwrap().preferences.mcp_enabled = true;
    std::fs::create_dir_all(&engine.dirs.config).unwrap();

    let settings = WebUiSettings {
        enabled: true,
        port: 0,
        password_hash: passwords::hash("secret-pass"),
        ..WebUiSettings::default()
    };
    let web = WebUi::start_with(engine.clone(), settings, None, 2, WebApp::shipped()).await.unwrap();
    let token = api_token::load(&engine.dirs.config).unwrap().unwrap();
    let mcp_url = mcp_bridge::resolve_mcp_url(None, web.port());

    // URL resolution variants.
    assert_eq!(mcp_bridge::resolve_mcp_url(Some("http://nas:4711/api/v1"), 4711), "http://nas:4711/mcp");
    assert_eq!(mcp_bridge::resolve_mcp_url(Some("http://nas:4711/mcp/"), 4711), "http://nas:4711/mcp");
    assert_eq!(mcp_bridge::resolve_mcp_url(Some("http://nas:4711"), 4711), "http://nas:4711/mcp");

    // Origin check edge cases.
    let mut headers = HeaderMap::new();
    assert!(origin_allowed(&headers));
    headers.insert(header::ORIGIN, HeaderValue::from_static("not-a-url"));
    assert!(!origin_allowed(&headers));
    headers.insert(header::ORIGIN, HeaderValue::from_static("http://127.0.0.1:4711"));
    assert!(!origin_allowed(&headers)); // missing Host
    headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:4711"));
    assert!(origin_allowed(&headers));

    // Feed NDJSON lines through run_bridge against the live WebUi /mcp endpoint.
    let input = concat!(
        "\n",
        "not json\n",
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        "\n",
    );
    let mut out = Vec::new();
    mcp_bridge::run_bridge(Cursor::new(input.as_bytes()), &mut out, &mcp_url, &token).await.unwrap();

    let text = String::from_utf8(out).unwrap();
    let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3); // parse error + initialize + ping (notification 202 produces no output)
    assert_eq!(lines[0]["error"]["code"], -32700);
    assert_eq!(lines[1]["id"], 1);
    assert_eq!(lines[1]["result"]["serverInfo"]["name"], "njmule");
    assert_eq!(lines[2]["id"], 2);
    assert_eq!(lines[2]["result"], json!({}));

    web.stop().await;

    // Unreachable endpoint returns a JSON-RPC -32000 error for requests with id.
    let mut err_out = Vec::new();
    mcp_bridge::run_bridge(
        Cursor::new(br#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#.as_slice()),
        &mut err_out,
        &mcp_url,
        &token,
    )
    .await
    .unwrap();
    let err_line: Value = serde_json::from_slice(&err_out).unwrap();
    assert_eq!(err_line["id"], 9);
    assert_eq!(err_line["error"]["code"], -32000);
}

#[test]
fn should_parse_mcp_bridge_cli_options() {
    let local = LaunchOptions::parse(["--mcp-bridge"]).unwrap();
    assert_eq!(local.action, Action::McpBridge);
    assert!(local.remote.is_none());

    let remote = LaunchOptions::parse(["--mcp-bridge", "--remote-url", "http://nas:4711/api/v1"]).unwrap();
    assert_eq!(remote.action, Action::McpBridge);
    assert_eq!(remote.remote.as_ref().and_then(|r| r.url.as_deref()), Some("http://nas:4711/api/v1"));

    let conflict = LaunchOptions::parse(["--mcp-bridge", "--search", "ubuntu"]).unwrap_err();
    assert!(conflict.0.contains("cannot be combined"));

    let with_link =
        LaunchOptions::parse(["--mcp-bridge", &format!("ed2k://|file|a.iso|10|{}|/", "ab".repeat(16))]).unwrap_err();
    assert!(with_link.0.contains("cannot be combined"));
}
