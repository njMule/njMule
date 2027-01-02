// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an MCP client may do: with read-only access it sees the tools that change nothing, and no others work.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use njmule_engine::api::category::Category;
use njmule_engine::api::download_info::DownloadPriority;
use njmule_engine::api::engine_event::EngineEvent;
use njmule_engine::api::log_line::{Level, LogLine};
use njmule_engine::app::mcp_bridge;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::remote::api_token;
use njmule_engine::remote::mcp_server::McpServer;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::fake_engine::{FakeEngine, HASH};

const CHANGING: [&str; 13] = [
    "connect_server",
    "disconnect_server",
    "connect_kad",
    "disconnect_kad",
    "search_start",
    "add_download",
    "pause_download",
    "resume_download",
    "stop_download",
    "cancel_download",
    "clear_completed_downloads",
    "set_limits",
    "set_download_category",
];

struct Fixture {
    _dir: TempDir,
    engine: FakeEngine,
    router: Router,
    token: String,
    answer: Value,
}

fn given_an_mcp_server(read_only: bool) -> Fixture {
    let dir = TempDir::new().unwrap();
    let engine = FakeEngine::new(dir.path());
    let config = engine.dirs.config.clone();
    std::fs::create_dir_all(&config).unwrap();
    engine.with(|fake| {
        fake.preferences.mcp_enabled = true;
        fake.preferences.mcp_read_only = read_only;
        fake.changing = vec!["set_download_category", "stop_download"];
    });
    let token = api_token::load_or_create(&config).unwrap();
    let router = McpServer::new(engine.clone(), config, Arc::new(|_| true)).router();
    Fixture { _dir: dir, engine, router, token, answer: Value::Null }
}

fn given_a_category(f: &Fixture, id: u32, name: &str) {
    let category = Category {
        id,
        name: name.to_owned(),
        incoming: None,
        comment: String::new(),
        color: 0,
        priority: DownloadPriority::Auto,
        patterns: String::new(),
        regex: false,
    };
    f.engine.with(|fake| fake.categories = vec![category]);
}

async fn given_log_lines(f: &Fixture, lines: &[&str]) {
    for line in lines {
        f.engine.events.send(EngineEvent::Log(LogLine::now(Level::Info, *line))).unwrap();
    }
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

async fn when_the_tools_are_listed(f: &mut Fixture) {
    f.answer = ask(f, "tools/list", json!({})).await;
}

async fn when_a_tool_is_called(f: &mut Fixture, name: &str, arguments: Value) {
    f.answer = ask(f, "tools/call", json!({"name": name, "arguments": arguments})).await;
}

async fn ask(f: &Fixture, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let request = Request::post("/mcp").header(header::AUTHORIZATION, format!("Bearer {}", f.token));
    let answer = f.router.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
    let bytes = axum::body::to_bytes(answer.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice::<Value>(&bytes).unwrap()["result"].clone()
}

fn offered(f: &Fixture) -> Vec<&str> {
    f.answer["tools"].as_array().unwrap().iter().map(|tool| tool["name"].as_str().unwrap()).collect()
}

fn then_no_offered_tool_changes_anything(f: &Fixture) {
    assert!(offered(f).contains(&"get_status"));
    assert!(offered(f).iter().all(|name| !CHANGING.contains(name)), "{:?}", offered(f));
    assert!(f.answer["tools"].as_array().unwrap().iter().all(|tool| tool["annotations"]["readOnlyHint"] == true));
}

fn then_the_changing_tools_are_offered_as_such(f: &Fixture) {
    for name in CHANGING {
        let tools = f.answer["tools"].as_array().unwrap();
        let tool = tools.iter().find(|tool| tool["name"] == name).unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], false, "{name}");
    }
}

fn then_it_is_refused(f: &Fixture) {
    assert_eq!(f.answer["isError"], true);
    assert!(f.answer["content"][0]["text"].as_str().unwrap().contains("read-only"), "{}", f.answer);
}

fn then_nothing_changed(f: &Fixture) {
    f.engine.with(|fake| assert!(fake.calls.is_empty(), "{:?}", fake.calls));
}

fn then_it_answers(f: &Fixture, expected: &Value) {
    assert_eq!(f.answer["isError"], false, "{}", f.answer);
    assert_eq!(&f.answer["structuredContent"], expected);
}

#[tokio::test]
async fn should_offer_only_the_tools_that_change_nothing_when_access_is_read_only() {
    let mut f = given_an_mcp_server(true);

    when_the_tools_are_listed(&mut f).await;

    then_no_offered_tool_changes_anything(&f);
}

#[tokio::test]
async fn should_offer_every_tool_when_changes_are_allowed() {
    let mut f = given_an_mcp_server(false);

    when_the_tools_are_listed(&mut f).await;

    then_the_changing_tools_are_offered_as_such(&f);
}

#[tokio::test]
async fn should_refuse_a_changing_tool_when_access_is_read_only() {
    for name in CHANGING {
        let mut f = given_an_mcp_server(true);

        when_a_tool_is_called(&mut f, name, json!({"hash": HASH, "category": 1, "confirm": true, "query": "a"})).await;

        then_it_is_refused(&f);
        then_nothing_changed(&f);
    }
}

#[tokio::test]
async fn should_list_the_categories() {
    let mut f = given_an_mcp_server(true);
    given_a_category(&f, 3, "Films");

    when_a_tool_is_called(&mut f, "list_categories", json!({})).await;

    assert_eq!(f.answer["structuredContent"]["items"][0]["name"], "Films");
}

#[tokio::test]
async fn should_change_only_the_limit_given() {
    let mut f = given_an_mcp_server(false);

    when_a_tool_is_called(&mut f, "set_limits", json!({"uploadKiBps": 250})).await;

    then_it_answers(&f, &json!({"uploadKiBps": 250, "downloadKiBps": 0}));
}

#[tokio::test]
async fn should_tell_the_limits() {
    let mut f = given_an_mcp_server(true);

    when_a_tool_is_called(&mut f, "get_limits", json!({})).await;

    then_it_answers(&f, &json!({"uploadKiBps": 0, "downloadKiBps": 0}));
}

#[tokio::test]
async fn should_move_a_download_to_a_category() {
    let mut f = given_an_mcp_server(false);

    when_a_tool_is_called(&mut f, "set_download_category", json!({"hash": HASH, "category": 3})).await;

    then_it_answers(&f, &json!({"ok": true}));
}

#[tokio::test]
async fn should_tell_that_kad_is_off() {
    let mut f = given_an_mcp_server(true);

    when_a_tool_is_called(&mut f, "get_kad", json!({})).await;

    then_it_answers(&f, &json!({"kad": null}));
}

#[tokio::test]
async fn should_give_the_latest_log_lines_oldest_first() {
    let mut f = given_an_mcp_server(true);
    given_log_lines(&f, &["one", "two", "three"]).await;

    when_a_tool_is_called(&mut f, "get_log", json!({"limit": 2})).await;

    let lines = f.answer["structuredContent"]["lines"].as_array().unwrap();
    assert_eq!(lines.iter().map(|line| line["message"].as_str().unwrap()).collect::<Vec<_>>(), ["two", "three"]);
}

#[test]
fn should_name_the_profile_in_the_command_only_when_it_is_not_found_alone() {
    let here = AppDirectories::under_root(Path::new("here")).unwrap();
    let elsewhere = AppDirectories::under_root(Path::new("elsewhere")).unwrap();
    let root = here.config.parent().unwrap().display().to_string();
    for (found, arguments) in [
        (Some(&here), vec!["--mcp-bridge".to_owned()]),
        (Some(&elsewhere), vec!["--mcp-bridge".to_owned(), "--config-dir".to_owned(), root.clone()]),
        (None, vec!["--mcp-bridge".to_owned(), "--config-dir".to_owned(), root.clone()]),
    ] {
        let command = mcp_bridge::local_command(Path::new("njmule"), &here, found);

        assert_eq!(command, ("njmule".to_owned(), arguments));
    }
}
