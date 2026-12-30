// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! The `ed3k` node through the remote-control API: off by default, turned on and off by the preferences, and what a
//! guest may see.

use std::time::{Duration, Instant};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::ed3k::identity::{NODE_KEY_FILE, NodeKey, parse_ed2k_user_hash_hint};
use njmule_engine::ed3k::session::ED3K_SUBDIR;
use njmule_engine::engine::Engine;
use njmule_engine::persist::user_hash_store;
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

const WAIT: Duration = Duration::from_secs(20);

struct Ed3kApiTest {
    dirs: AppDirectories,
    engine: Engine,
    api: Router,
    answer: (StatusCode, Value),
    _profile: TempDir,
    _closing: watch::Sender<bool>,
}

impl Ed3kApiTest {
    async fn given_an_engine() -> Self {
        let profile = TempDir::new().unwrap();
        let dirs = AppDirectories::under_root(profile.path()).unwrap();
        let engine = Engine::start(dirs.clone()).await.unwrap();
        let (closing, closes) = watch::channel(false);
        let api = remote_api::router(engine.clone(), None, closes, None, None);
        Self { dirs, engine, api, answer: (StatusCode::OK, Value::Null), _profile: profile, _closing: closing }
    }

    async fn given_ed3k_runs(&mut self) {
        self.when_the_preference_is("true").await;
        self.then_it_comes_to_run(true).await;
    }

    async fn ask(&self, caller: Caller, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path).header("content-type", "application/json");
        request.extensions_mut().unwrap().insert(caller);
        let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
        let response = self.api.clone().oneshot(request.body(body).unwrap()).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn when_asked(&mut self, caller: Caller, method: &str, path: &str, body: Option<Value>) {
        self.answer = self.ask(caller, method, path, body).await;
    }

    async fn when_the_preference_is(&mut self, enabled: &str) {
        let change = json!({ "ed3k.enabled": enabled, "ed3k.udpPort": "0" });
        self.when_asked(Caller::Admin, "PATCH", "/preferences", Some(change)).await;
        self.then_answered(StatusCode::OK);
    }

    fn then_answered(&self, status: StatusCode) {
        assert_eq!(self.answer.0, status, "{}", self.answer.1);
    }

    async fn then_it_comes_to_run(&self, runs: bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            let (_, status) = self.ask(Caller::Admin, "GET", "/ed3k", None).await;
            if status["running"] == runs {
                assert_eq!(status["nodeId"].as_str().unwrap().len(), if runs { 32 } else { 0 });
                assert_eq!(status["udpPort"].as_u64().unwrap() > 0, runs);
                return;
            }
            assert!(Instant::now() < deadline, "{status}");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn then_its_files_are_there(&self, there: bool) {
        assert_eq!(self.dirs.config.join(ED3K_SUBDIR).join(NODE_KEY_FILE).exists(), there);
    }

    fn then_our_user_hash_tells_of_ed3k(&self) {
        let kept = user_hash_store::load_or_create(&self.dirs.config, &mut rand::rng()).unwrap();
        assert!(parse_ed2k_user_hash_hint(&kept).is_some());
        assert_eq!(hex::encode(kept), self.answer.1["userHash"].as_str().unwrap());
        assert_eq!(self.answer.1["restartRequired"], true);
    }
}

#[tokio::test]
async fn should_run_no_node_by_default() {
    let mut test = Ed3kApiTest::given_an_engine().await;

    test.when_asked(Caller::Guest, "GET", "/ed3k", None).await;

    test.then_answered(StatusCode::OK);
    assert_eq!((&test.answer.1["enabled"], &test.answer.1["running"]), (&json!(false), &json!(false)));
    test.then_its_files_are_there(false);
    test.engine.stop().await;
}

#[tokio::test]
async fn should_start_and_stop_the_node_as_the_preference_says() {
    let mut test = Ed3kApiTest::given_an_engine().await;

    test.when_the_preference_is("true").await;
    test.then_it_comes_to_run(true).await;
    test.then_its_files_are_there(true);
    test.when_the_preference_is("false").await;

    test.then_it_comes_to_run(false).await;
    test.engine.stop().await;
}

#[tokio::test]
async fn should_keep_guests_from_changing_the_node() {
    let mut test = Ed3kApiTest::given_an_engine().await;

    for path in ["/ed3k/nodes", "/ed3k/migrate-hash"] {
        test.when_asked(Caller::Guest, "POST", path, Some(json!({ "link": "x" }))).await;

        test.then_answered(StatusCode::FORBIDDEN);
    }
    test.engine.stop().await;
}

#[tokio::test]
async fn should_say_that_nothing_can_be_asked_while_the_node_is_off() {
    let mut test = Ed3kApiTest::given_an_engine().await;
    let link = "ed3k:file?b3=v4jutopv7gq2nicajxvdnxgjjgn4wjojvxarfn6mtkj4vza7gjra&sz=7";

    for (path, body, status) in [
        ("/ed3k/nodes", json!({ "link": "x" }), StatusCode::BAD_REQUEST),
        ("/ed3k/migrate-hash", json!({}), StatusCode::CONFLICT),
        ("/downloads", json!({ "links": [link] }), StatusCode::CONFLICT),
    ] {
        test.when_asked(Caller::Admin, "POST", path, Some(body)).await;

        test.then_answered(status);
    }
    test.engine.stop().await;
}

#[tokio::test]
async fn should_take_nodes_of_the_public_network_only() {
    let mut test = Ed3kApiTest::given_an_engine().await;
    test.given_ed3k_runs().await;
    let id = NodeKey::generate().node_id();

    for (link, status) in [
        (format!("{id}@192.168.1.7:4662"), StatusCode::BAD_REQUEST),
        (format!("{id}@127.0.0.1:4662"), StatusCode::BAD_REQUEST),
        ("no node".to_owned(), StatusCode::BAD_REQUEST),
        (format!("ed3k:node?id={id}&ep=192.0.2.1:4662"), StatusCode::BAD_REQUEST),
    ] {
        test.when_asked(Caller::Admin, "POST", "/ed3k/nodes", Some(json!({ "link": link }))).await;

        test.then_answered(status);
    }
    test.engine.stop().await;
}

#[tokio::test]
async fn should_derive_our_ed2k_user_hash_from_the_node_when_asked() {
    let mut test = Ed3kApiTest::given_an_engine().await;
    test.given_ed3k_runs().await;

    test.when_asked(Caller::Admin, "POST", "/ed3k/migrate-hash", Some(json!({}))).await;

    test.then_answered(StatusCode::OK);
    test.then_our_user_hash_tells_of_ed3k();
    test.engine.stop().await;
}
