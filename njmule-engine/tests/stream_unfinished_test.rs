// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The preview of a download under way, whose bytes reach a player as they reach the disk.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, BodyDataStream, Bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use futures_util::StreamExt;
use njmule_engine::api::download_info::PreviewTarget;
use njmule_engine::remote::preview_stream::{Awaited, Unfinished};
use njmule_engine::remote::remote_api::{self, Caller};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::time;
use tower::ServiceExt;

use crate::fake_engine::{FakeEngine, HASH};

const SIZE: usize = 300_000;

struct Fixture {
    _dir: TempDir,
    stop: watch::Sender<bool>,
    engine: FakeEngine,
    app: Router,
    content: Vec<u8>,
    on_disk: Arc<AtomicU64>,
    status: StatusCode,
    headers: HeaderMap,
    body: Option<BodyDataStream>,
    received: Vec<u8>,
    cut_short: bool,
}

// A download whose first `here` bytes came already.
fn given_a_download(here: u64, seeking: bool) -> Fixture {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("001.part");
    let content: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, &content).unwrap();
    let on_disk = Arc::new(AtomicU64::new(here));
    let engine = FakeEngine::new(dir.path());
    engine.with(|fake| {
        fake.preferences.download_seeking = seeking;
        fake.preview_target =
            Some(PreviewTarget { path, name: "film.mkv".to_owned(), size: SIZE as u64, complete: false });
        fake.on_disk = Some(Arc::clone(&on_disk));
    });
    let (stop, closing) = watch::channel(false);
    let app = remote_api::router(engine.clone(), None, closing, None, None);
    Fixture {
        _dir: dir,
        stop,
        engine,
        app,
        content,
        on_disk,
        status: StatusCode::OK,
        headers: HeaderMap::new(),
        body: None,
        received: Vec::new(),
        cut_short: false,
    }
}

async fn when_a_player_asks_for(f: &mut Fixture, range: Option<&str>) {
    let mut request = Request::builder().uri(format!("/downloads/{HASH}/preview"));
    if let Some(range) = range {
        request = request.header(header::RANGE, range);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(Caller::Admin);
    let answer = f.app.clone().oneshot(request).await.unwrap();
    f.status = answer.status();
    f.headers = answer.headers().clone();
    f.body = Some(answer.into_body().into_data_stream());
}

async fn given_a_player_that_asked_for(f: &mut Fixture, range: Option<&str>) {
    when_a_player_asks_for(f, range).await;
}

// Reads what comes until `bytes` are there.
async fn given_the_player_received(f: &mut Fixture, bytes: usize) {
    while f.received.len() < bytes {
        let chunk = next_chunk(f).await.unwrap().unwrap();
        f.received.extend_from_slice(&chunk);
    }
    assert_eq!(f.received.len(), bytes);
}

async fn next_chunk(f: &mut Fixture) -> Option<Result<Bytes, axum::Error>> {
    f.body.as_mut().unwrap().next().await
}

fn when_all_of_it_arrives(f: &Fixture) {
    f.on_disk.store(SIZE as u64, Ordering::SeqCst);
}

fn when_the_download_finishes(f: &Fixture) {
    f.engine.with(|fake| {
        fake.on_disk = None;
        fake.preview_target.as_mut().unwrap().complete = true;
    });
}

fn when_the_download_is_cancelled(f: &Fixture) {
    f.engine.with(|fake| {
        fake.on_disk = None;
        fake.preview_target = None;
    });
}

fn when_nj_mule_closes(f: &Fixture) {
    f.stop.send(true).unwrap();
}

async fn when_bytes_are_waited_for(f: &Fixture, start: u64, patience: Duration) -> Awaited {
    let hash = [0x11; 16];
    let mut download = Unfinished { engine: f.engine.clone(), hash, closing: f.stop.subscribe() };
    download.wait_for(start, SIZE as u64 - 1, patience).await
}

async fn then_the_player_receives_the_rest(f: &mut Fixture, from: usize, to: usize) {
    read_to_the_end(f).await;
    assert!(!f.cut_short);
    assert!(f.received == f.content[from..to], "{} bytes of {}", f.received.len(), to - from);
}

async fn then_the_stream_is_cut_short(f: &mut Fixture, received: usize) {
    read_to_the_end(f).await;
    assert!(f.cut_short);
    assert_eq!(f.received.len(), received);
}

async fn read_to_the_end(f: &mut Fixture) {
    while let Some(chunk) = next_chunk(f).await {
        match chunk {
            Ok(chunk) => f.received.extend_from_slice(&chunk),
            Err(_) => f.cut_short = true,
        }
    }
}

fn then_the_answer_promises(f: &Fixture, status: StatusCode, range: Option<&str>, length: usize) {
    assert_eq!(f.status, status);
    assert_eq!(f.headers.get(header::CONTENT_RANGE).map(|range| range.to_str().unwrap()), range);
    assert_eq!(f.headers[header::CONTENT_LENGTH], length.to_string());
}

fn then_the_bytes_from_come_first(f: &Fixture, start: usize) {
    let asked = format!("seek:{start}-{}", SIZE - 1);
    f.engine.with(|fake| assert!(fake.calls.contains(&asked), "{:?}", fake.calls));
}

#[tokio::test]
async fn should_answer_an_open_range_at_once_when_only_its_first_bytes_arrived() {
    let mut f = given_a_download(100_000, true);

    when_a_player_asks_for(&mut f, Some("bytes=0-")).await;

    then_the_answer_promises(&f, StatusCode::PARTIAL_CONTENT, Some("bytes 0-299999/300000"), SIZE);
}

#[tokio::test]
async fn should_send_the_missing_bytes_once_they_arrive() {
    let mut f = given_a_download(100_000, true);
    given_a_player_that_asked_for(&mut f, Some("bytes=0-")).await;
    given_the_player_received(&mut f, 100_000).await;

    when_all_of_it_arrives(&f);

    then_the_player_receives_the_rest(&mut f, 0, SIZE).await;
    then_the_bytes_from_come_first(&f, 100_000);
}

#[tokio::test]
async fn should_wait_for_the_first_bytes_of_a_range_when_seeking_is_on() {
    let mut f = given_a_download(0, true);
    let on_disk = Arc::clone(&f.on_disk);
    tokio::spawn(async move {
        time::sleep(Duration::from_millis(300)).await;
        on_disk.store(150, Ordering::SeqCst);
    });

    when_a_player_asks_for(&mut f, Some("bytes=100-149")).await;

    then_the_answer_promises(&f, StatusCode::PARTIAL_CONTENT, Some("bytes 100-149/300000"), 50);
    then_the_player_receives_the_rest(&mut f, 100, 150).await;
}

#[tokio::test]
async fn should_end_a_range_at_the_first_gap_when_seeking_is_off() {
    let mut f = given_a_download(100_000, false);

    when_a_player_asks_for(&mut f, Some("bytes=40000-")).await;

    then_the_answer_promises(&f, StatusCode::PARTIAL_CONTENT, Some("bytes 40000-99999/300000"), 60_000);
    then_the_player_receives_the_rest(&mut f, 40_000, 100_000).await;
}

#[tokio::test]
async fn should_send_a_whole_download_as_it_arrives_when_no_range_is_asked() {
    let mut f = given_a_download(100_000, false);
    given_a_player_that_asked_for(&mut f, None).await;
    given_the_player_received(&mut f, 100_000).await;

    when_all_of_it_arrives(&f);

    then_the_answer_promises(&f, StatusCode::OK, None, SIZE);
    then_the_player_receives_the_rest(&mut f, 0, SIZE).await;
}

#[tokio::test]
async fn should_send_the_rest_of_a_download_that_finishes_meanwhile() {
    let mut f = given_a_download(100_000, true);
    given_a_player_that_asked_for(&mut f, Some("bytes=0-")).await;
    given_the_player_received(&mut f, 100_000).await;

    when_the_download_finishes(&f);

    then_the_player_receives_the_rest(&mut f, 0, SIZE).await;
}

#[tokio::test]
async fn should_cut_the_stream_short_when_the_download_is_cancelled() {
    let mut f = given_a_download(100_000, true);
    given_a_player_that_asked_for(&mut f, Some("bytes=0-")).await;
    given_the_player_received(&mut f, 100_000).await;

    when_the_download_is_cancelled(&f);

    then_the_stream_is_cut_short(&mut f, 100_000).await;
}

#[tokio::test]
async fn should_cut_the_stream_short_when_nj_mule_closes() {
    let mut f = given_a_download(100_000, true);
    given_a_player_that_asked_for(&mut f, Some("bytes=0-")).await;
    given_the_player_received(&mut f, 100_000).await;

    when_nj_mule_closes(&f);

    then_the_stream_is_cut_short(&mut f, 100_000).await;
}

#[tokio::test]
async fn should_give_up_when_the_next_bytes_never_come() {
    let f = given_a_download(100_000, true);

    let awaited = when_bytes_are_waited_for(&f, 100_000, Duration::from_millis(300)).await;

    assert_eq!(awaited, Awaited::Late);
}
