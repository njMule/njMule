// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! Our `ed3k` node with those of other programs on the public network, which these tests join for a minute: run them by
//! hand with `cargo test --test suite -- --ignored ed3k_interop_test::`. Nothing is shared and no file data is fetched;
//! `NJMULE_INTEROP_ED3K_LINK` names, by an `ed3k:file` link, a file to ask its sources about.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use njmule_engine::ed3k::host::{Host, HostRequest, News, Wanted};
use njmule_engine::ed3k::links::Ed3kFileLink;
use njmule_engine::ed3k::session::{Ed3kSession, Fetch, Limits, Start};
use njmule_engine::net::routes::Routes;
use njmule_engine::net::web_lists::WebLists;
use njmule_engine::search::search_parser;
use tempfile::TempDir;
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(60);
const HASHES_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Asked {
    wanted: Mutex<Vec<Wanted>>,
    // Times an uploader that gave us a slot had us look for a block to ask it for.
    for_blocks: AtomicUsize,
}

struct InteropTest {
    session: Ed3kSession,
    found: mpsc::UnboundedReceiver<usize>,
    results: usize,
    asked: Arc<Asked>,
    _profile: TempDir,
}

impl InteropTest {
    fn given_our_node_on_the_public_network() -> Self {
        let profile = TempDir::new().unwrap();
        let (found_in, found) = mpsc::unbounded_channel();
        let asked = Arc::new(Asked::default());
        let host_asked = asked.clone();
        let host = Host::new(move |request| match request {
            HostRequest::Shares(answer) => drop(answer.send(Vec::new())),
            HostRequest::Wanted(answer) => drop(answer.send(host_asked.wanted.lock().unwrap().clone())),
            // No block is ever wanted: the stream goes as far as the hashes and the slot.
            HostRequest::Reserve { answer, .. } => {
                host_asked.for_blocks.fetch_add(1, Ordering::Relaxed);
                drop(answer.send(Vec::new()));
            }
            HostRequest::Found { results, .. } => drop(found_in.send(results.len())),
            _ => {}
        });
        let fetch: Fetch =
            Arc::new(|address| Box::pin(async move { WebLists::create(Routes::direct()).fetch(&address).await }));
        let binds = vec!["0.0.0.0:0".parse().unwrap()];
        let start = Start::public(profile.path(), binds, host, Arc::new(|_| false), Some(fetch));
        let session = Ed3kSession::start(start, Limits::default(), 100).unwrap();
        Self { session, found, results: 0, asked, _profile: profile }
    }

    async fn when_it_joins(&self) {
        let deadline = Instant::now() + WAIT;
        while self.session.status(&[0; 16]).contacts < 5 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn when_it_searches(&mut self, words: &str) {
        self.session.tell(News::Search { search: 1, expression: search_parser::parse(words).unwrap() });
        self.results = tokio::time::timeout(WAIT, self.found.recv()).await.unwrap().unwrap();
    }

    async fn when_it_wants_the_file_of(&self, link: &str) {
        let link = Ed3kFileLink { ed2k: None, ..Ed3kFileLink::parse(link).unwrap() };
        let known = self.session.resolve(&link).await.unwrap();
        println!("a source says: {} {} {}", known.name, known.size, hex::encode(known.hash));
        let wanted = Wanted { ed2k: known.hash, size: known.size, name: known.name, ..Wanted::default() };
        self.asked.wanted.lock().unwrap().push(wanted);
    }

    // Hashes that do not lead to the root end the stream for hours: a slot still held a while after it was given is that
    // of a source whose hashes passed.
    async fn then_a_source_gives_its_hashes_and_a_slot(&self) {
        let deadline = Instant::now() + WAIT;
        while self.asked.for_blocks.load(Ordering::Relaxed) == 0 {
            assert!(Instant::now() < deadline, "{:#?}", self.session.status(&[0; 16]));
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        tokio::time::sleep(HASHES_WAIT).await;
        let status = self.session.status(&[0; 16]);
        println!("{status:#?}");
        assert!(status.receiving_from > 0, "{status:?}");
    }

    fn then_it_knows_routers_of_the_network(&self) {
        let status = self.session.status(&[0; 16]);
        println!("{status:#?}");
        assert!(status.contacts >= 1, "{status:?}");
    }

    fn then_it_found_files(&self) {
        println!("{} files found", self.results);
        assert!(self.results > 0);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "interop: joins the public ed3k network"]
async fn should_join_the_public_network_and_find_files() {
    let mut test = InteropTest::given_our_node_on_the_public_network();

    test.when_it_joins().await;
    test.then_it_knows_routers_of_the_network();
    test.when_it_searches("linux").await;

    test.then_it_found_files();
    test.session.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "interop: asks a source on the public ed3k network"]
async fn should_get_the_hashes_and_a_slot_of_a_public_source() {
    let Ok(link) = std::env::var("NJMULE_INTEROP_ED3K_LINK") else {
        return;
    };
    let test = InteropTest::given_our_node_on_the_public_network();
    test.when_it_joins().await;

    test.when_it_wants_the_file_of(&link).await;

    test.then_a_source_gives_its_hashes_and_a_slot().await;
    test.session.shutdown().await;
}
