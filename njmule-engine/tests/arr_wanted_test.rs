// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! What is read from Sonarr and Radarr, here stand-ins on this computer, to suggest searches for what they miss.

use std::fs;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use njmule_engine::api::nj_mule_engine::NjMuleEngine;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::Preferences;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::remote::arr_compat::{parse_radarr_movies, parse_sonarr_missing};
use njmule_engine::remote::arr_wanted::{Wanted, WantedLists};
use njmule_engine::remote::remote_api::{self, Caller};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::watch;
use tower::ServiceExt;

const KEY: &str = "0123456789abcdef";

#[derive(Clone)]
enum Answer {
    Json(Value),
    Text(&'static str),
    Redirect(String),
}

/// A program that answers every request with one thing, to those who know its key.
struct Program {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

type Served = (Answer, Arc<Mutex<Vec<String>>>);

async fn serve(State((answer, asked)): State<Served>, request: Request) -> Response {
    asked.lock().unwrap().push(request.uri().to_string());
    if request.headers().get("x-api-key").is_none_or(|key| key != KEY) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match answer {
        Answer::Json(value) => axum::Json(value).into_response(),
        Answer::Text(text) => text.into_response(),
        Answer::Redirect(to) => Redirect::temporary(&to).into_response(),
    }
}

impl Program {
    async fn start(answer: Answer) -> Self {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new().fallback(serve).with_state((answer, asked.clone()));
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { address, asked }
    }
}

fn missing_episodes() -> Answer {
    let episode = |title: &str, season: u32, episode: u32| json!({ "series": { "title": title }, "seasonNumber": season, "episodeNumber": episode });
    Answer::Json(json!({ "records": [episode("Northern Lights", 2, 7), episode("Northern Lights", 2, 7)] }))
}

fn library() -> Answer {
    Answer::Json(json!([
        { "title": "The Quiet Harbour", "year": 2024, "monitored": true, "hasFile": false, "isAvailable": true },
        { "title": "Seen Already", "year": 2020, "monitored": true, "hasFile": true, "isAvailable": true },
    ]))
}

#[derive(Default)]
struct WantedTest {
    preferences: Preferences,
    wanted: Wanted,
}

impl WantedTest {
    fn given_sonarr_at(&mut self, program: &Program, key: &str) {
        // Under a path, as behind a reverse proxy.
        self.preferences.arr_sonarr_url = format!("{}/sonarr/", program.address);
        key.clone_into(&mut self.preferences.arr_sonarr_api_key);
    }

    fn given_radarr_at(&mut self, program: &Program, key: &str) {
        program.address.clone_into(&mut self.preferences.arr_radarr_url);
        key.clone_into(&mut self.preferences.arr_radarr_api_key);
    }

    async fn when_they_are_read(&mut self) {
        self.wanted = WantedLists::default().refresh(&self.preferences).await;
    }

    fn then_these_are_wanted(&self, queries: &[&str]) {
        let read: Vec<&str> = self.wanted.terms.iter().map(|term| term.query.as_str()).collect();
        assert_eq!(read, queries);
        assert!(self.wanted.configured && self.wanted.read.is_some());
    }

    fn then_the_problems_are(&self, problems: &[(&'static str, &str)]) {
        let told: Vec<(&str, &str)> = self.wanted.problems.iter().map(|(of, why)| (*of, why.as_str())).collect();
        assert_eq!(told, problems);
    }
}

#[tokio::test]
async fn should_read_missing_episodes_and_films_as_searches() {
    let (sonarr, radarr) = (Program::start(missing_episodes()).await, Program::start(library()).await);
    let mut test = WantedTest::default();
    test.given_sonarr_at(&sonarr, KEY);
    test.given_radarr_at(&radarr, KEY);

    test.when_they_are_read().await;

    test.then_these_are_wanted(&["Northern Lights S02E07", "The Quiet Harbour 2024"]);
    test.then_the_problems_are(&[]);
    assert!(sonarr.asked.lock().unwrap()[0].starts_with("/sonarr/api/v3/wanted/missing?"));
}

#[tokio::test]
async fn should_read_one_when_the_other_refuses_its_key() {
    let (sonarr, radarr) = (Program::start(missing_episodes()).await, Program::start(library()).await);
    let mut test = WantedTest::default();
    test.given_sonarr_at(&sonarr, "another");
    test.given_radarr_at(&radarr, KEY);

    test.when_they_are_read().await;

    test.then_these_are_wanted(&["The Quiet Harbour 2024"]);
    test.then_the_problems_are(&[("sonarr", "it refuses the API key")]);
}

#[tokio::test]
async fn should_not_take_the_key_where_an_answer_sends_it() {
    let elsewhere = Program::start(library()).await;
    let radarr = Program::start(Answer::Redirect(elsewhere.address.clone())).await;
    let mut test = WantedTest::default();
    test.given_radarr_at(&radarr, KEY);

    test.when_they_are_read().await;

    test.then_the_problems_are(&[("radarr", "it answers HTTP 307")]);
    assert!(elsewhere.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn should_tell_an_answer_that_is_no_list() {
    let radarr = Program::start(Answer::Text("<html>")).await;
    let mut test = WantedTest::default();
    test.given_radarr_at(&radarr, KEY);

    test.when_they_are_read().await;

    test.then_the_problems_are(&[("radarr", "its answer is not that of its API")]);
}

#[test]
fn should_make_words_a_search_takes_of_a_title() {
    for (title, query) in [
        ("Bob's Café: The Movie", "Bobs Café The Movie"),
        ("This OR That (Redux)", "This or That Redux"),
        ("A.B. and the 7 \"Seas\"", "and the 7 Seas"),
        ("One two three four five six seven eight nine ten", "One two three four five six seven eight"),
        ("?!", ""),
    ] {
        let film = json!([{ "title": title, "monitored": true, "hasFile": false }]);
        let read = parse_radarr_movies(&film, "radarr", 10);
        assert_eq!(read.first().map_or("", |term| term.query.as_str()), query, "{title}");
    }
    let episode = json!({ "records": [{ "series": { "title": "?" }, "seasonNumber": 1, "episodeNumber": 1 }] });
    assert!(parse_sonarr_missing(&episode, "sonarr").is_empty());
}

#[test]
fn should_take_web_addresses_without_a_password_only() {
    for (address, taken) in [
        ("http://192.0.2.7:8989", true),
        (" https://nas.example.org/radarr ", true),
        ("", true),
        ("ftp://192.0.2.7", false),
        ("nas:7878", false),
        ("http://me:secret@192.0.2.7", false),
    ] {
        let preferences = Preferences { arr_radarr_url: address.to_owned(), ..Preferences::default() };
        assert_eq!(preferences.validated().is_ok(), taken, "{address}");
    }
}

#[tokio::test]
async fn should_serve_what_is_missing_to_the_owner_without_the_keys() {
    let radarr = Program::start(library()).await;
    let profile = TempDir::new().unwrap();
    let dirs = AppDirectories::under_root(profile.path()).unwrap();
    dirs.create_all().unwrap();
    let options = format!(
        "net.ed2k.enabled=false\nnet.kad.enabled=false\narr.radarrUrl={}\narr.radarrApiKey={KEY}\n",
        radarr.address
    );
    fs::write(dirs.config.join("njmule.properties"), options).unwrap();
    let engine = Engine::start_with(dirs, Switches::QUIET).await.unwrap();
    let deadline = Instant::now().checked_add(Duration::from_secs(20)).unwrap();
    while engine.arr_wanted().terms.is_empty() {
        assert!(Instant::now() < deadline, "Radarr was not read by itself");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (_stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);
    let asked = async |path: &str, caller: Caller| {
        let mut request = Request::builder().uri(path).body(Body::empty()).unwrap();
        request.extensions_mut().insert(caller);
        let answer = app.clone().oneshot(request).await.unwrap();
        let status = answer.status();
        let body = axum::body::to_bytes(answer.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    };

    let (status, wanted) = asked("/arr/wanted", Caller::Admin).await;
    let (refused, _) = asked("/arr/wanted", Caller::Guest).await;
    let (_, preferences) = asked("/preferences", Caller::Admin).await;

    assert_eq!((status, refused), (StatusCode::OK, StatusCode::FORBIDDEN));
    let wanted: Value = serde_json::from_str(&wanted).unwrap();
    assert_eq!(wanted["wanted"], json!([{ "query": "The Quiet Harbour 2024", "source": "radarr" }]));
    assert!(preferences.contains("arr.radarrUrl") && !preferences.contains(KEY), "{preferences}");
    engine.stop().await;
}
