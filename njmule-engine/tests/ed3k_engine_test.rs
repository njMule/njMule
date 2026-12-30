// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! Whole engines on an `ed3k` network of their own on this computer, without a server, Kad or any eD2K source: what
//! one shares the others find and download.

use std::fs;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use njmule_engine::api::download_info::DownloadStatus;
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::api::engine_event::EngineEvent;
use njmule_engine::api::search_result::SearchResult;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::ed3k::host::{Host, HostRequest};
use njmule_engine::ed3k::links::Ed3kFileLink;
use njmule_engine::ed3k::merkle::BlockTree;
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::session::{Ed3kSession, Ed3kStatus, Limits, Start};
use njmule_engine::ed3k::shares::SharedEntry;
use njmule_engine::engine::Engine;
use njmule_engine::engine::switches::Switches;
use njmule_engine::files::hash::file_hasher;
use tempfile::TempDir;

const NETWORK: &str = "njmule engine test";
const NAME: &str = "Alpine Glaciers Survey (2026).mkv";
const WAIT: Duration = Duration::from_secs(60);

struct Running {
    engine: Engine,
    profile: TempDir,
}

impl Running {
    fn directories(&self) -> AppDirectories {
        AppDirectories::under_root(self.profile.path()).unwrap()
    }

    fn incoming(&self, name: &str) -> PathBuf {
        self.directories().downloads.join(name)
    }

    async fn ed3k(&self) -> Ed3kStatus {
        self.engine.ed3k_status().await
    }
}

/// A node that is no engine: it shares a file under the eD2K hash it says it has.
struct Sharing {
    session: Ed3kSession,
    directory: TempDir,
}

/// The first engine shares a file, the last one wants it, the others make the network.
#[derive(Default)]
struct Ed3kEngineTest {
    engines: Vec<Running>,
    others: Vec<Sharing>,
    data: Vec<u8>,
    found: Vec<SearchResult>,
}

async fn until<F: Future<Output = bool>>(what: &str, mut is: impl FnMut() -> F) {
    let deadline = Instant::now() + WAIT;
    while !is().await {
        assert!(Instant::now() < deadline, "waited too long: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// Bytes no compression or repetition makes easy, the same at each run.
fn bytes(length: usize) -> Vec<u8> {
    let mut data = vec![0; length];
    blake3::Hasher::new().update(b"njmule").finalize_xof().fill(&mut data);
    data
}

impl Ed3kEngineTest {
    async fn given_engines_of_which_the_first_shares_a_file(&mut self, count: usize, length: usize) {
        self.data = bytes(length);
        for at in 0..count {
            let profile = TempDir::new().unwrap();
            let dirs = AppDirectories::under_root(profile.path()).unwrap();
            dirs.create_all().unwrap();
            fs::create_dir_all(&dirs.downloads).unwrap();
            if at == 0 {
                fs::write(dirs.downloads.join(NAME), &self.data).unwrap();
            }
            fs::write(
                dirs.config.join("njmule.properties"),
                "ed3k.enabled=true\nnet.tcpPort=0\nnet.udpPort=0\nnet.kad.enabled=false\nnet.ed2k.enabled=false\n",
            )
            .unwrap();
            let switches = Switches { ed3k_network: Some(NETWORK), ..Switches::QUIET };
            let engine = Engine::start_with(dirs, switches).await.unwrap();
            self.engines.push(Running { engine, profile });
        }
        for at in 0..count {
            until("the ed3k nodes run", || async { self.engines[at].ed3k().await.running }).await;
        }
    }

    // Shares `data` as the file of `ed2k`; what it then sends may be changed behind its back.
    fn given_another_node_shares(&mut self, data: &[u8], ed2k: [u8; 16]) -> PathBuf {
        let directory = TempDir::new().unwrap();
        let file = directory.path().join("shared.bin");
        fs::write(&file, data).unwrap();
        let (size, path) = (data.len() as u64, file.clone());
        let entry = SharedEntry { ed2k, size, name: NAME.to_owned(), path, mtime: 1 };
        let host = Host::new(move |request| {
            if let HostRequest::Shares(answer) = request {
                let _ = answer.send(vec![entry.clone()]);
            }
        });
        let start = Start {
            binds: vec!["127.0.0.1:0".parse().unwrap()],
            net: NetworkId::from_name(NETWORK.as_bytes()).unwrap(),
            router: true,
            declared_open: true,
            enough_contacts: 1,
            ..Start::public(directory.path(), vec![], host, Arc::new(|_| false), None)
        };
        let session = Ed3kSession::start(start, Limits::default(), 100).unwrap();
        self.others.push(Sharing { session, directory });
        file
    }

    async fn given_it_is_published(&self) {
        let other = self.others.last().unwrap();
        until("the other node published its file", || async {
            let status = other.session.status(&[0; 16]);
            status.published_items >= 6 && status.items_to_publish == 0
        })
        .await;
        assert!(other.directory.path().exists());
    }

    async fn given_they_know_each_other(&self) {
        let mut nodes = Vec::new();
        for running in &self.engines {
            let status = running.ed3k().await;
            nodes.push(format!("{}@127.0.0.1:{}", status.node_id, status.udp_port));
        }
        for other in &self.others {
            nodes.push(format!("{}@{}", other.session.node_id(), other.session.local_addr().unwrap()));
        }
        let but = |at: usize| {
            let others = nodes.iter().enumerate().filter(move |(other, _)| *other != at);
            others.map(|(_, node)| node.as_str()).collect::<Vec<&str>>().join("\n")
        };
        for (at, running) in self.engines.iter().enumerate() {
            running.engine.ed3k_import_nodes(but(at)).await.unwrap();
        }
        for (at, other) in self.others.iter().enumerate() {
            other.session.import_nodes(&but(self.engines.len() + at)).unwrap();
        }
        for running in &self.engines {
            until("every node is a contact", || async { running.ed3k().await.contacts == nodes.len() - 1 }).await;
        }
    }

    async fn given_the_file_is_shared_on_ed3k(&self) {
        until("the file is hashed", || async { self.engines[0].ed3k().await.shared_files == 1 }).await;
        // The source, the alias of its eD2K hash and its four keywords.
        until("the file is published", || async {
            let status = self.engines[0].ed3k().await;
            status.published_items >= 6 && status.items_to_publish == 0
        })
        .await;
    }

    fn link(&self, with_part_hashes: bool) -> FileLink {
        let file = self.engines[0].incoming(NAME);
        let hashes = file_hasher::hash_file(&file).unwrap().ed2k;
        let parts = if with_part_hashes { hashes.part_hashes().to_vec() } else { Vec::new() };
        let size = self.data.len() as u64;
        FileLink::new(NAME.to_owned(), size, hashes.file_hash(), None, parts, Vec::new(), Vec::new()).unwrap()
    }

    async fn when_the_last_downloads_its_ed2k_link(&self, with_part_hashes: bool) {
        let link = self.link(with_part_hashes);
        self.engines.last().unwrap().engine.add_download(link, Some(false)).await.unwrap();
    }

    async fn when_the_last_downloads_its_ed3k_link(&self) {
        let root = BlockTree::from_bytes(&self.data).root;
        let link = Ed3kFileLink { root, size: self.data.len() as u64, name: None, ed2k: None };
        let wanting = &self.engines.last().unwrap().engine;
        let link = wanting.ed3k_resolve(link).await.unwrap();
        wanting.add_download(link, Some(false)).await.unwrap();
    }

    async fn when_the_last_searches(&mut self, words: &str) {
        let engine = &self.engines.last().unwrap().engine;
        let mut events = engine.subscribe();
        engine.start_search(words.to_owned(), None).await.unwrap();
        let found = &mut self.found;
        let listening = async {
            while let Ok(event) = events.live.recv().await {
                match event {
                    EngineEvent::SearchResults { results, .. } => found.extend(results),
                    EngineEvent::SearchEnded { .. } => return,
                    _ => {}
                }
            }
        };
        tokio::time::timeout(WAIT, listening).await.unwrap();
    }

    async fn when_every_other_engine_downloads_it(&self) {
        for running in &self.engines[1..] {
            running.engine.add_download(self.link(true), Some(false)).await.unwrap();
        }
    }

    fn then_it_found_the_file(&self) {
        assert_eq!(self.found.len(), 1, "{:?}", self.found);
        let found = &self.found[0];
        assert_eq!((found.name.as_str(), found.size), (NAME, self.data.len() as u64));
        assert_eq!((found.hash, found.sources), (self.link(false).hash, 1));
        assert_eq!(found.file_type.as_deref(), Some("Video"));
    }

    fn then_it_found_nothing(&self) {
        assert!(self.found.is_empty(), "{:?}", self.found);
    }

    async fn then_every_other_engine_has_the_file(&self) {
        for running in &self.engines[1..] {
            until("each download is complete", || async {
                let downloads = running.engine.downloads().await;
                downloads.first().is_some_and(|download| download.status == DownloadStatus::Complete)
            })
            .await;
            assert!(fs::read(running.incoming(NAME)).unwrap() == self.data, "the file is the one shared");
        }
    }

    async fn then_the_last_has_the_file(&self) {
        let wanting = self.engines.last().unwrap();
        until("the download is complete", || async {
            let downloads = wanting.engine.downloads().await;
            downloads.first().is_some_and(|download| download.status == DownloadStatus::Complete)
        })
        .await;
        assert!(fs::read(wanting.incoming(NAME)).unwrap() == self.data, "the file is the one shared");
        let status = wanting.ed3k().await;
        assert!(status.downloaded >= self.data.len() as u64, "it came over ed3k: {status:?}");
        assert!(self.engines[0].ed3k().await.uploaded >= self.data.len() as u64);
    }

    async fn stop(self) {
        for running in self.engines {
            running.engine.stop().await;
        }
        for other in self.others {
            other.session.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_an_ed2k_file_whose_only_source_is_on_ed3k() {
    // Two eD2K parts and a bit, in blocks that do not end with them.
    for with_part_hashes in [true, false] {
        let mut test = Ed3kEngineTest::default();
        test.given_engines_of_which_the_first_shares_a_file(4, 20_000_003).await;
        test.given_they_know_each_other().await;
        test.given_the_file_is_shared_on_ed3k().await;

        test.when_the_last_downloads_its_ed2k_link(with_part_hashes).await;

        test.then_the_last_has_the_file().await;
        test.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_download_a_file_known_by_its_blake3_root_alone() {
    let mut test = Ed3kEngineTest::default();
    test.given_engines_of_which_the_first_shares_a_file(4, 300_000).await;
    test.given_they_know_each_other().await;
    test.given_the_file_is_shared_on_ed3k().await;

    test.when_the_last_downloads_its_ed3k_link().await;

    test.then_the_last_has_the_file().await;
    test.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_find_files_on_ed3k_by_the_words_of_their_names() {
    for (words, is_found) in [("glaciers alpine", true), ("glaciers NOT alpine", false), ("glaciers 2025", false)] {
        let mut test = Ed3kEngineTest::default();
        test.given_engines_of_which_the_first_shares_a_file(4, 1_000).await;
        test.given_they_know_each_other().await;
        test.given_the_file_is_shared_on_ed3k().await;

        test.when_the_last_searches(words).await;

        if is_found {
            test.then_it_found_the_file()
        } else {
            test.then_it_found_nothing()
        }
        test.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_give_up_a_root_that_is_another_files() {
    // With part hashes one part shows it, without them the whole data does.
    for with_part_hashes in [true, false] {
        let mut test = Ed3kEngineTest::default();
        test.given_engines_of_which_the_first_shares_a_file(4, 12_000_000).await;
        let hash = test.link(false).hash;
        let mut other_file = bytes(12_000_000);
        other_file.reverse();
        test.given_another_node_shares(&other_file, hash);
        test.given_they_know_each_other().await;
        test.given_the_file_is_shared_on_ed3k().await;
        test.given_it_is_published().await;

        test.when_the_last_downloads_its_ed2k_link(with_part_hashes).await;

        test.then_the_last_has_the_file().await;
        test.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_drop_bad_blocks_and_go_on_with_another_source() {
    let mut test = Ed3kEngineTest::default();
    test.given_engines_of_which_the_first_shares_a_file(4, 12_000_000).await;
    let data = test.data.clone();
    let copy = test.given_another_node_shares(&data, test.link(false).hash);
    test.given_they_know_each_other().await;
    test.given_the_file_is_shared_on_ed3k().await;
    test.given_it_is_published().await;
    // Its disk goes bad after it was hashed.
    fs::write(copy, vec![0; data.len()]).unwrap();

    test.when_the_last_downloads_its_ed2k_link(true).await;

    test.then_the_last_has_the_file().await;
    test.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn should_serve_more_downloaders_than_it_has_slots() {
    let mut test = Ed3kEngineTest::default();
    test.given_engines_of_which_the_first_shares_a_file(7, 3_000_000).await;
    test.given_they_know_each_other().await;
    test.given_the_file_is_shared_on_ed3k().await;

    test.when_every_other_engine_downloads_it().await;

    test.then_every_other_engine_has_the_file().await;
    test.stop().await;
}
