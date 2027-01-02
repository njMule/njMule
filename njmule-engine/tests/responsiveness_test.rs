// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Engine responsiveness under heavy sharing, hashing, browsing and periodic persistence.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use crate::kad_lab::{self, KadLab, PORT, ip};

use std::cell::Cell;
use std::fs;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use njmule_engine::api::ed2k_link::FileLink;
use njmule_engine::api::file_comment::FileComment;
use njmule_engine::api::search_result::Media;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::files::file_comments::{self, FileComments};
use njmule_engine::files::shared_files::{self, SharedFile, SharedFiles};
use njmule_engine::kad::kad_node::{self, KadNode};
use njmule_engine::kad::kad_publisher::{self, KadPublisher, Node, Shared, SharedCache};
use njmule_engine::kad::uint128::UInt128;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection};
use njmule_engine::peer::peer_link;
use njmule_engine::persist::format::known2_met;
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::ed2k::server_messages::IdChange;
use njmule_engine::protocol::kad::kad_messages::{Entry, Hello as KadHello, Sender};
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol};
use njmule_engine::server::file_publisher::FilePublisher;
use njmule_engine::upload::credits::Credits;
use njmule_engine::upload::upload_manager::{Settings, UploadManager};
use njmule_engine::upload::upload_session::{self, MAX_SHARED_LIST, SharedFilesView};
use tokio::sync::mpsc;

const WAIT: Duration = Duration::from_secs(30);

#[test]
fn should_stream_known2_entries_identically_to_buffered_write() {
    let mut test = Known2Streaming::new();
    test.given_aich_entries(12);

    test.when_written_both_ways();

    test.then_both_outputs_match_byte_for_byte();
}

#[test]
fn should_snapshot_known_files_and_restore_dirty_flags_on_failure() {
    let mut test = KnownSnapshotFlow::new();
    test.given_a_shared_file_hashed();

    test.when_a_snapshot_is_taken_and_written();

    test.then_the_saved_files_reload_with_the_aich_tree();
    test.then_restoring_unsaved_marks_known_files_dirty_again();
}

#[tokio::test]
async fn should_defer_credits_save_until_taken_and_not_save_on_bad_packet() {
    let mut test = DeferredCredits::new();
    test.given_an_upload_manager_with_deferred_credits_save();
    test.given_a_client_with_unsaved_credits();

    test.when_a_malformed_packet_arrives();

    test.then_clients_met_is_not_written_yet();

    test.when_the_credits_save_interval_elapses();

    test.then_clients_met_is_not_written_yet();
    test.then_taking_and_writing_the_snapshot_persists_clients_met();
}

#[test]
fn should_defer_kad_periodic_save_until_snapshot_is_written() {
    let mut test = DeferredKadSave::new();
    test.given_a_kad_node_with_deferred_periodic_saves_and_a_contact();

    test.when_the_save_interval_elapses();

    test.then_nodes_dat_is_not_written_yet();
    test.then_taking_and_writing_the_snapshot_persists_nodes_dat();
}

#[tokio::test]
async fn should_answer_shared_dirs_without_visiting_files_and_stop_listing_at_limit() {
    let mut test = LazySharedBrowsing::new();
    test.given_many_shared_files(20_000);

    test.when_a_peer_asks_for_shared_directories().await;

    test.then_no_shared_file_was_visited();

    test.when_a_peer_asks_for_shared_files().await;

    test.then_visiting_stopped_well_before_the_end();
}

#[test]
fn should_reuse_cached_keywords_and_publish_identical_results_with_tick_snapshot() {
    let mut test = CachedKadPublishing::new();
    test.given_shared_files(&[
        ([1; 16], "Great Movie.avi", 700_000_000, true),
        ([2; 16], "Great Song.mp3", 5_000_000, true),
        ([3; 16], "Half Done.iso", 9_000_000, false),
    ]);

    test.when_publishing_runs_with_a_shared_snapshot(20);

    test.then_keywords_and_sources_are_published(&["great", "movie", "song"], &[[1; 16], [2; 16], [3; 16]]);

    test.when_more_ticks_run_before_republish_interval(10);

    test.then_no_duplicate_publish_occurs();

    test.when_time_advances_past_source_interval_and_ticks(20);

    test.then_only_sources_are_republished(&[[1; 16], [2; 16], [3; 16]]);
}

#[test]
fn should_report_file_publisher_due_only_when_connected_and_needed() {
    let mut test = PublisherDue::new();
    test.given_a_connected_publisher();

    test.when_checked_with_and_without_a_session();

    test.then_it_is_due_only_with_a_session();
}

#[test]
fn should_snapshot_file_comments_and_report_emptiness() {
    let mut test = CommentsSnapshot::new();
    test.given_an_empty_comments_store();

    test.when_a_comment_is_added();

    test.then_the_snapshot_contains_that_comment();
}

#[test]
fn should_reuse_kad_shared_cache_until_invalidated_or_partials_change() {
    let mut test = KadSharedCaching::new();
    test.given_a_shared_cache();

    test.when_queried_repeatedly_with_unchanged_inputs();

    test.then_the_same_snapshot_allocation_is_reused();

    test.when_invalidated_or_partials_change();

    test.then_a_fresh_snapshot_is_built();
}

#[test]
fn should_cover_kad_publisher_notes_buddy_change_and_unready_node() {
    let mut test = KadSnapshotEdgeCases::new();
    test.given_a_node_and_publisher();

    test.when_unready_buddy_changes_and_notes_toggle();

    test.then_notes_and_buddy_republishes_behave_as_expected();
}

#[test]
fn should_visit_shared_files_views_and_respect_denial_and_early_stop() {
    let mut test = SharedViews::new();
    test.given_a_shared_files_store_with_two_files();

    test.when_views_are_exercised();

    test.then_denied_views_are_disallowed_and_allowed_views_stop_on_break();
}

#[tokio::test]
async fn should_keep_engine_responsive_and_persist_hashes_while_hashing_many_files() {
    let mut test = HeavyHashing::new();
    test.given_a_running_engine().await;
    test.given_a_folder_with_many_files(200);

    test.when_the_folder_is_shared_and_api_calls_run_during_hashing().await;

    test.then_every_api_call_answered_promptly();
    test.then_the_download_link_was_added_during_hashing().await;
    test.then_restarting_reuses_all_persisted_hashes_without_rehashing().await;
}

struct Known2Streaming {
    entries: Vec<known2_met::Entry>,
    buffered: Vec<u8>,
    streamed: Vec<u8>,
}

impl Known2Streaming {
    fn new() -> Self {
        Self { entries: Vec::new(), buffered: Vec::new(), streamed: Vec::new() }
    }

    fn given_aich_entries(&mut self, count: usize) {
        for i in 0..count {
            let mut master_hash = [0u8; 20];
            master_hash[..8].copy_from_slice(&(i as u64).to_le_bytes());
            let block_hashes = (0..(i % 5 + 1))
                .map(|b| {
                    let mut leaf = [0u8; 20];
                    leaf[0] = i as u8;
                    leaf[1] = b as u8;
                    leaf
                })
                .collect();
            self.entries.push(known2_met::Entry { master_hash, block_hashes });
        }
    }

    fn when_written_both_ways(&mut self) {
        self.buffered = known2_met::write(&self.entries).unwrap();
        known2_met::write_to(&mut self.streamed, &self.entries).unwrap();
    }

    fn then_both_outputs_match_byte_for_byte(&self) {
        assert_eq!(self.streamed, self.buffered);
        assert_eq!(known2_met::read(&self.streamed).unwrap(), self.entries);
    }
}

struct KnownSnapshotFlow {
    root: tempfile::TempDir,
    config: PathBuf,
    incoming: PathBuf,
    shares: SharedFiles,
    file_hash: [u8; 16],
}

impl KnownSnapshotFlow {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let incoming = root.path().join("incoming");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&incoming).unwrap();
        let mut shares = SharedFiles::load(&config);
        shares.set_folders(vec![incoming.clone()], Vec::new());
        Self { root, config, incoming, shares, file_hash: [0; 16] }
    }

    fn given_a_shared_file_hashed(&mut self) {
        fs::write(self.incoming.join("sample.bin"), vec![0xAB; 4096]).unwrap();
        let listing = shared_files::list(&self.shares.places());
        let changes = self.shares.scanned(listing);
        assert_eq!(changes.to_hash.len(), 1);
        let found = changes.to_hash.into_iter().next().unwrap();
        let (hashes, after) = shared_files::hash_checked(&found);
        let done = self.shares.hashed_with(found, hashes, after);
        assert_eq!(done.sharing.len(), 1);
        self.file_hash = self.shares.files().next().unwrap().hash;
        assert!(self.shares.is_unsaved());
    }

    fn when_a_snapshot_is_taken_and_written(&mut self) {
        let snapshot = self.shares.take_save();
        assert!(snapshot.has_trees());
        assert!(!self.shares.is_unsaved());
        snapshot.write().unwrap();
    }

    fn then_the_saved_files_reload_with_the_aich_tree(&self) {
        let mut reloaded = SharedFiles::load(&self.config);
        reloaded.set_folders(vec![self.incoming.clone()], Vec::new());
        let listing = shared_files::list(&reloaded.places());
        let changes = reloaded.scanned(listing);
        assert!(changes.to_hash.is_empty(), "known file with AICH tree should not be rehashed");
        assert!(reloaded.aich_tree(&self.file_hash).is_some());
    }

    fn then_restoring_unsaved_marks_known_files_dirty_again(&mut self) {
        self.shares.restore_unsaved(true);
        assert!(self.shares.is_unsaved());
        let again = self.shares.take_save();
        assert!(again.has_trees());
        let _ = &self.root;
    }
}

struct DeferredCredits {
    dir: tempfile::TempDir,
    manager: UploadManager,
    now: Instant,
    ours: Hello,
}

impl DeferredCredits {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (reads, _) = mpsc::unbounded_channel();
        let credits = Credits::load(dir.path(), Box::new(|| 1_700_000_000));
        let settings = Settings {
            max_upload_kibps: 0,
            upload_capacity_kibps: 0,
            max_slots: 0,
            slot_speed_kibps: 0,
            queue_size: 100,
            save_wait_time: true,
            obfuscation: false,
            friend_slot: None,
        };
        let manager = UploadManager::new(reads, credits, settings);
        let ours = Hello::of(
            [1; 16],
            0,
            4662,
            &Ours { nick: "us", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        );
        Self { dir, manager, now: Instant::now(), ours }
    }

    fn given_an_upload_manager_with_deferred_credits_save(&mut self) {
        self.manager.defer_credits_save();
    }

    fn given_a_client_with_unsaved_credits(&mut self) {
        self.manager.credits_mut().uploaded([9; 16], 1024);
    }

    fn when_a_malformed_packet_arrives(&mut self) {
        let (duplex_a, _duplex_b) = tokio::io::duplex(256);
        let (reader, writer) = tokio::io::split(duplex_a);
        let conn = TcpConnection::new(
            FrameReader::new(reader, None),
            FrameWriter::new(writer, None),
            "127.0.0.1:4662".parse().unwrap(),
            None,
            false,
            frame_limits::client,
        );
        let (events, _) = mpsc::unbounded_channel();
        let handle = peer_link::start(1, conn, events);
        let peer = Hello::of(
            [9; 16],
            0,
            4662,
            &Ours { nick: "peer", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        );
        // Truncated REQUESTFILENAME payload triggers a DecodeError.
        let malformed = Packet::of(protocol::EDONKEY, client::REQUESTFILENAME, vec![1, 2, 3]);
        let visible: Option<Vec<SharedFile>> = None;
        let find = |_: &[u8; 16]| None;
        let sources = |_: &[u8; 16]| None;
        self.manager.received(&handle, &peer, true, &malformed, &self.ours, &find, &visible, &sources, self.now);
    }

    fn when_the_credits_save_interval_elapses(&mut self) {
        let settings = Settings {
            max_upload_kibps: 0,
            upload_capacity_kibps: 0,
            max_slots: 0,
            slot_speed_kibps: 0,
            queue_size: 100,
            save_wait_time: true,
            obfuscation: false,
            friend_slot: None,
        };
        let find = |_: &[u8; 16]| None;
        self.manager.tick(settings, &find, self.now);
        self.now += Duration::from_secs(14 * 60);
        self.manager.tick(settings, &find, self.now);
    }

    fn then_clients_met_is_not_written_yet(&self) {
        assert!(!self.dir.path().join(njmule_engine::upload::credits::FILE_NAME).exists());
    }

    fn then_taking_and_writing_the_snapshot_persists_clients_met(&mut self) {
        let snapshot = self.manager.take_credits_save().expect("a deferred credits snapshot");
        assert_eq!(snapshot.file(), self.dir.path().join(njmule_engine::upload::credits::FILE_NAME));
        snapshot.write().unwrap();
        assert!(self.dir.path().join(njmule_engine::upload::credits::FILE_NAME).exists());
        let reloaded = Credits::load(self.dir.path(), Box::new(|| 1_700_000_000));
        assert_eq!(reloaded.get(&[9; 16]).map(|c| c.uploaded), Some(1024));
        // Restoring dirty re-enables a subsequent save after a simulated write error.
        self.manager.restore_credits_dirty();
        assert!(self.manager.credits_mut().take_save().is_some());
    }
}

struct DeferredKadSave {
    lab: KadLab,
    node: KadNode,
}

impl DeferredKadSave {
    fn new() -> Self {
        let mut lab = KadLab::new();
        let node = lab.node(kad_lab::settings());
        Self { lab, node }
    }

    fn given_a_kad_node_with_deferred_periodic_saves_and_a_contact(&mut self) {
        self.node.defer_periodic_saves();
    }

    fn when_the_save_interval_elapses(&mut self) {
        self.lab.advance(kad_node::SAVE_EVERY - Duration::from_secs(1));
        self.node.tick();
        // A live contact heard from just before the periodic save tick is eligible for `nodes.dat`.
        let id = UInt128::random(&mut self.lab.random);
        let hello = KadHello { sender: Sender { id, tcp_port: 4662, version: 8 }, tags: Vec::new() };
        self.node.received(ip(80, 1, 1, 1), PORT, &hello.encode(false).unwrap(), 0, 0);
        self.lab.advance(Duration::from_secs(1));
        self.node.tick();
    }

    fn then_nodes_dat_is_not_written_yet(&self) {
        assert!(!self.lab.dir.path().join(kad_node::NODES_FILE).exists());
    }

    fn then_taking_and_writing_the_snapshot_persists_nodes_dat(&mut self) {
        let snapshot = self.node.take_deferred_save().expect("a deferred Kad snapshot");
        assert!(self.node.take_deferred_save().is_none());
        snapshot.write();
        assert!(self.lab.dir.path().join(kad_node::NODES_FILE).exists());
    }
}

struct CountingView {
    files: Vec<SharedFile>,
    visited: Cell<usize>,
}

impl SharedFilesView for CountingView {
    fn allowed(&self) -> bool {
        true
    }

    fn visit(&self, visitor: &mut dyn FnMut(&SharedFile) -> ControlFlow<()>) {
        for file in &self.files {
            self.visited.set(self.visited.get() + 1);
            if visitor(file).is_break() {
                break;
            }
        }
    }
}

struct LazySharedBrowsing {
    view: CountingView,
    ours: Hello,
    peer: Hello,
}

impl LazySharedBrowsing {
    fn new() -> Self {
        let ours = Hello::of(
            [1; 16],
            0,
            4662,
            &Ours { nick: "us", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        );
        let peer = Hello::of(
            [2; 16],
            0,
            4662,
            &Ours { nick: "peer", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        );
        Self { view: CountingView { files: Vec::new(), visited: Cell::new(0) }, ours, peer }
    }

    fn given_many_shared_files(&mut self, count: u32) {
        self.view.files = (0..count)
            .map(|i| {
                let mut hash = [0u8; 16];
                hash[..4].copy_from_slice(&i.to_le_bytes());
                SharedFile {
                    hash,
                    name: format!("file number {i} with a rather long name.bin"),
                    size: 1000,
                    path: PathBuf::from(format!("f{i}.bin")),
                    mtime: 0,
                    part_hashes: Vec::new(),
                    aich_hash: None,
                }
            })
            .collect();
    }

    async fn send_packet(&self, packet: Packet) {
        let (duplex_a, _duplex_b) = tokio::io::duplex(2 * 1024 * 1024);
        let (reader, writer) = tokio::io::split(duplex_a);
        let conn = TcpConnection::new(
            FrameReader::new(reader, None),
            FrameWriter::new(writer, None),
            "127.0.0.1:4662".parse().unwrap(),
            None,
            false,
            frame_limits::client,
        );
        let (events, _) = mpsc::unbounded_channel();
        let handle = peer_link::start(1, conn, events);
        let mut session = upload_session::UploadSession::new(handle, self.peer.clone());
        let find = |_: &[u8; 16]| None;
        session.received(&packet, &self.ours, &find, &self.view).unwrap();
    }

    async fn when_a_peer_asks_for_shared_directories(&mut self) {
        self.view.visited.set(0);
        self.send_packet(Packet::empty(protocol::EDONKEY, client::ASKSHAREDDIRS)).await;
    }

    fn then_no_shared_file_was_visited(&self) {
        assert_eq!(self.view.visited.get(), 0);
    }

    async fn when_a_peer_asks_for_shared_files(&mut self) {
        self.view.visited.set(0);
        self.send_packet(Packet::empty(protocol::EDONKEY, client::ASKSHAREDFILES)).await;
    }

    fn then_visiting_stopped_well_before_the_end(&self) {
        let visited = self.view.visited.get();
        assert!(visited > 0, "expected files to be visited up to {MAX_SHARED_LIST} bytes");
        assert!(
            visited < self.view.files.len(),
            "expected visitor to stop once MAX_SHARED_LIST was reached (visited {visited} of {})",
            self.view.files.len()
        );
    }
}

struct FakeKadNode {
    keywords: IndexMap<String, Vec<Entry>>,
    sources: Vec<[u8; 16]>,
}

impl Node for FakeKadNode {
    fn is_ready(&self) -> bool {
        true
    }

    fn is_connected(&self) -> bool {
        true
    }

    fn is_firewalled(&self) -> bool {
        false
    }

    fn running_keyword_publishes(&self) -> usize {
        0
    }

    fn running_source_publishes(&self) -> usize {
        0
    }

    fn running_note_publishes(&self) -> usize {
        0
    }

    fn publish_keyword(&mut self, word: &str, files: &[Entry]) -> usize {
        self.keywords.insert(word.to_owned(), files.to_vec());
        files.len()
    }

    fn publish_source(&mut self, hash: [u8; 16], _: u64) -> bool {
        self.sources.push(hash);
        true
    }

    fn publish_note(&mut self, _: [u8; 16], _: &str, _: u64) -> bool {
        false
    }
}

struct CachedKadPublishing {
    node: FakeKadNode,
    publisher: KadPublisher,
    snapshot: Arc<[Shared]>,
    now: Instant,
}

impl CachedKadPublishing {
    fn new() -> Self {
        Self {
            node: FakeKadNode { keywords: IndexMap::new(), sources: Vec::new() },
            publisher: KadPublisher::new(),
            snapshot: Arc::from(Vec::new()),
            now: Instant::now(),
        }
    }

    fn given_shared_files(&mut self, files: &[([u8; 16], &str, u64, bool)]) {
        let list: Vec<Shared> = files
            .iter()
            .map(|(hash, name, size, complete)| Shared {
                hash: *hash,
                name: (*name).to_owned(),
                size: *size,
                complete: *complete,
                media: Media::default(),
            })
            .collect();
        self.snapshot = Arc::from(list);
    }

    fn when_publishing_runs_with_a_shared_snapshot(&mut self, seconds: u32) {
        let no_comment = |_: &[u8; 16]| -> Option<FileComment> { None };
        for _ in 0..seconds {
            if self.publisher.is_due(&self.node, self.now) {
                self.publisher.tick_snapshot(&mut self.node, &self.snapshot, Some(&no_comment), self.now);
            }
            self.now += Duration::from_secs(1);
        }
    }

    fn then_keywords_and_sources_are_published(&self, words: &[&str], sources: &[[u8; 16]]) {
        let mut got: Vec<&str> = self.node.keywords.keys().map(String::as_str).collect();
        got.sort_unstable();
        assert_eq!(got, words);
        assert_eq!(self.node.sources, sources);
    }

    fn when_more_ticks_run_before_republish_interval(&mut self, seconds: u32) {
        self.node.keywords.clear();
        self.node.sources.clear();
        for _ in 0..seconds {
            self.publisher.tick_snapshot(&mut self.node, &self.snapshot, None, self.now);
            self.now += Duration::from_secs(1);
        }
    }

    fn then_no_duplicate_publish_occurs(&self) {
        assert!(self.node.keywords.is_empty());
        assert!(self.node.sources.is_empty());
    }

    fn when_time_advances_past_source_interval_and_ticks(&mut self, seconds: u32) {
        self.now += kad_publisher::SOURCE_EVERY;
        for _ in 0..seconds {
            self.publisher.tick_snapshot(&mut self.node, &self.snapshot, None, self.now);
            self.now += Duration::from_secs(1);
        }
    }

    fn then_only_sources_are_republished(&self, sources: &[[u8; 16]]) {
        assert!(self.node.keywords.is_empty());
        assert_eq!(self.node.sources, sources);
    }
}

struct PublisherDue {
    publisher: FilePublisher,
    now: Instant,
    with_session: bool,
    without_session: bool,
}

impl PublisherDue {
    fn new() -> Self {
        Self { publisher: FilePublisher::default(), now: Instant::now(), with_session: false, without_session: false }
    }

    fn given_a_connected_publisher(&mut self) {
        self.publisher.connected(self.now);
    }

    fn when_checked_with_and_without_a_session(&mut self) {
        let id = IdChange { client_id: 1, server_flags: 0, reported_ip: 0 };
        self.with_session = self.publisher.is_due(self.now, Some(id));
        self.without_session = self.publisher.is_due(self.now, None);
    }

    fn then_it_is_due_only_with_a_session(&self) {
        assert!(self.with_session);
        assert!(!self.without_session);
    }
}

struct HeavyHashing {
    root: tempfile::TempDir,
    dirs: AppDirectories,
    engine: Option<Engine>,
    file_count: usize,
    max_latency: Duration,
    added_hash: [u8; 16],
}

impl HeavyHashing {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirectories::under_root(&root.path().join("profile")).unwrap();
        Self { root, dirs, engine: None, file_count: 0, max_latency: Duration::ZERO, added_hash: [0x42; 16] }
    }

    async fn given_a_running_engine(&mut self) {
        let engine = tokio::time::timeout(WAIT, Engine::start(self.dirs.clone())).await.unwrap().unwrap();
        self.engine = Some(engine);
    }

    fn given_a_folder_with_many_files(&mut self, count: usize) {
        self.file_count = count;
        let folder = self.root.path().join("library");
        fs::create_dir_all(&folder).unwrap();
        // ~192 KiB each gives each file a real AICH block tree and exercises hashing across many files.
        let mut payload = vec![0u8; 192 * 1024];
        for i in 0..count {
            payload[..8].copy_from_slice(&(i as u64).to_le_bytes());
            fs::write(folder.join(format!("item_{i:04}.bin")), &payload).unwrap();
        }
    }

    async fn when_the_folder_is_shared_and_api_calls_run_during_hashing(&mut self) {
        let engine = self.engine.clone().unwrap();
        let folder = self.root.path().join("library");
        tokio::time::timeout(WAIT, engine.share_directory(folder, true)).await.unwrap().unwrap();
        let link = FileLink {
            name: "queued-during-hashing.bin".to_owned(),
            size: 1024 * 1024,
            hash: self.added_hash,
            aich_hash: None,
            part_hashes: Vec::new(),
            sources: Vec::new(),
            http_sources: Vec::new(),
        };
        let add_started = Instant::now();
        tokio::time::timeout(Duration::from_secs(2), engine.add_download(link, Some(true)))
            .await
            .expect("adding a download should not stall while hashing")
            .unwrap();
        self.max_latency = self.max_latency.max(add_started.elapsed());

        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let started = Instant::now();
            let status = tokio::time::timeout(Duration::from_secs(2), engine.status())
                .await
                .expect("status() should stay responsive during hashing")
                .unwrap();
            let _ = tokio::time::timeout(Duration::from_secs(2), engine.downloads())
                .await
                .expect("downloads() should stay responsive during hashing");
            self.max_latency = self.max_latency.max(started.elapsed());
            if status.shared_files == self.file_count && status.hashing.is_none() {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out hashing {} files (done={}, hashing={:?})",
                self.file_count,
                status.shared_files,
                status.hashing
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn then_every_api_call_answered_promptly(&self) {
        assert!(
            self.max_latency < Duration::from_secs(2),
            "expected prompt API responses while hashing, worst was {:?}",
            self.max_latency
        );
    }

    async fn then_the_download_link_was_added_during_hashing(&self) {
        let downloads = self.engine.as_ref().unwrap().downloads().await;
        assert!(downloads.iter().any(|d| d.hash == self.added_hash));
    }

    async fn then_restarting_reuses_all_persisted_hashes_without_rehashing(&mut self) {
        if let Some(engine) = self.engine.take() {
            tokio::time::timeout(WAIT, engine.stop()).await.unwrap();
        }
        let engine = tokio::time::timeout(WAIT, Engine::start(self.dirs.clone())).await.unwrap().unwrap();
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let status = engine.status().await.unwrap();
            if status.shared_files == self.file_count && status.hashing.is_none() {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "restarted engine should reload all {} known files without rehashing (got {}, hashing={:?})",
                self.file_count,
                status.shared_files,
                status.hashing
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        self.engine = Some(engine);
    }
}

impl Drop for HeavyHashing {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.take() {
            tokio::spawn(async move { engine.stop().await });
        }
    }
}

struct CommentsSnapshot {
    _dir: tempfile::TempDir,
    comments: FileComments,
    was_empty: bool,
}

impl CommentsSnapshot {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let comments = FileComments::empty(&dir.path().join(file_comments::FILE_NAME));
        Self { _dir: dir, comments, was_empty: false }
    }

    fn given_an_empty_comments_store(&mut self) {
        self.was_empty = self.comments.is_empty();
    }

    fn when_a_comment_is_added(&mut self) {
        self.comments.set(&[7; 16], FileComment::of("great", 5)).unwrap();
    }

    fn then_the_snapshot_contains_that_comment(&self) {
        assert!(self.was_empty);
        assert!(!self.comments.is_empty());
        let snapshot = self.comments.snapshot();
        assert_eq!(snapshot.get(&[7; 16]), Some(&FileComment::of("great", 5)));
    }
}

struct KadSharedCaching {
    cache: SharedCache,
    builds: usize,
    first: Option<Arc<[Shared]>>,
    second: Option<Arc<[Shared]>>,
    after_invalidate: Option<Arc<[Shared]>>,
    after_partial: Option<Arc<[Shared]>>,
}

impl KadSharedCaching {
    fn new() -> Self {
        Self {
            cache: SharedCache::new(),
            builds: 0,
            first: None,
            second: None,
            after_invalidate: None,
            after_partial: None,
        }
    }

    fn given_a_shared_cache(&mut self) {
        self.cache = SharedCache::new();
    }

    fn complete_list(&mut self) -> Vec<Shared> {
        self.builds += 1;
        vec![Shared { hash: [1; 16], name: "a.bin".to_owned(), size: 100, complete: true, media: Media::default() }]
    }

    fn when_queried_repeatedly_with_unchanged_inputs(&mut self) {
        let first = {
            let mut builds = 0usize;
            let s = self.cache.snapshot(
                || {
                    builds += 1;
                    vec![Shared {
                        hash: [1; 16],
                        name: "a.bin".to_owned(),
                        size: 100,
                        complete: true,
                        media: Media::default(),
                    }]
                },
                Vec::new(),
            );
            self.builds += builds;
            s
        };
        let second = {
            let mut builds = 0usize;
            let s = self.cache.snapshot(
                || {
                    builds += 1;
                    vec![Shared {
                        hash: [1; 16],
                        name: "a.bin".to_owned(),
                        size: 100,
                        complete: true,
                        media: Media::default(),
                    }]
                },
                Vec::new(),
            );
            self.builds += builds;
            s
        };
        self.first = Some(first);
        self.second = Some(second);
    }

    fn then_the_same_snapshot_allocation_is_reused(&self) {
        assert_eq!(self.builds, 1);
        assert!(Arc::ptr_eq(self.first.as_ref().unwrap(), self.second.as_ref().unwrap()));
    }

    fn when_invalidated_or_partials_change(&mut self) {
        self.cache.invalidate();
        let rebuilt = self.complete_list();
        self.after_invalidate = Some(self.cache.snapshot(|| rebuilt, Vec::new()));
        let with_partial = self.complete_list();
        self.after_partial = Some(self.cache.snapshot(
            || with_partial,
            vec![Shared {
                hash: [2; 16],
                name: "part.bin".to_owned(),
                size: 200,
                complete: false,
                media: Media::default(),
            }],
        ));
    }

    fn then_a_fresh_snapshot_is_built(&self) {
        assert!(!Arc::ptr_eq(self.first.as_ref().unwrap(), self.after_invalidate.as_ref().unwrap()));
        assert!(!Arc::ptr_eq(self.after_invalidate.as_ref().unwrap(), self.after_partial.as_ref().unwrap()));
        assert_eq!(self.after_partial.as_ref().unwrap().len(), 2);
    }
}

struct FlexibleKadNode {
    ready: bool,
    buddy: u32,
    sources: Vec<[u8; 16]>,
    notes: Vec<[u8; 16]>,
}

impl Node for FlexibleKadNode {
    fn is_ready(&self) -> bool {
        self.ready
    }

    fn is_connected(&self) -> bool {
        true
    }

    fn is_firewalled(&self) -> bool {
        false
    }

    fn buddy_ip(&self) -> u32 {
        self.buddy
    }

    fn running_keyword_publishes(&self) -> usize {
        0
    }

    fn running_source_publishes(&self) -> usize {
        0
    }

    fn running_note_publishes(&self) -> usize {
        0
    }

    fn publish_keyword(&mut self, _: &str, files: &[Entry]) -> usize {
        files.len()
    }

    fn publish_source(&mut self, hash: [u8; 16], _: u64) -> bool {
        self.sources.push(hash);
        true
    }

    fn publish_note(&mut self, hash: [u8; 16], _: &str, _: u64) -> bool {
        self.notes.push(hash);
        true
    }
}

struct KadSnapshotEdgeCases {
    node: FlexibleKadNode,
    publisher: KadPublisher,
    now: Instant,
    due_when_unready: bool,
    due_on_buddy_change: bool,
}

impl KadSnapshotEdgeCases {
    fn new() -> Self {
        Self {
            node: FlexibleKadNode { ready: false, buddy: 0, sources: Vec::new(), notes: Vec::new() },
            publisher: KadPublisher::new(),
            now: Instant::now(),
            due_when_unready: true,
            due_on_buddy_change: false,
        }
    }

    fn given_a_node_and_publisher(&mut self) {
        self.node.ready = false;
    }

    fn when_unready_buddy_changes_and_notes_toggle(&mut self) {
        let snapshot: Arc<[Shared]> = Arc::from(vec![Shared {
            hash: [5; 16],
            name: "alpha beta.bin".to_owned(),
            size: 1000,
            complete: true,
            media: Media::default(),
        }]);
        self.due_when_unready = self.publisher.is_due(&self.node, self.now);
        self.publisher.tick_snapshot(&mut self.node, &snapshot, None, self.now);
        self.node.ready = true;
        let with_comment = |hash: &[u8; 16]| (*hash == [5; 16]).then(|| FileComment::of("note", 4));
        self.publisher.tick_snapshot(&mut self.node, &snapshot, Some(&with_comment), self.now);
        self.now += Duration::from_secs(2);
        // Removing all comments clears note_done via the None fast path.
        self.publisher.tick_snapshot(&mut self.node, &snapshot, None, self.now);
        // Changing buddy immediately makes the publisher due and republishes sources.
        self.node.buddy = 0x0102_0304;
        self.due_on_buddy_change = self.publisher.is_due(&self.node, self.now);
        self.now += Duration::from_secs(2);
        self.publisher.tick_snapshot(&mut self.node, &snapshot, Some(&with_comment), self.now);
    }

    fn then_notes_and_buddy_republishes_behave_as_expected(&self) {
        assert!(!self.due_when_unready);
        assert!(self.due_on_buddy_change);
        assert_eq!(self.node.sources, vec![[5; 16], [5; 16]]);
        assert_eq!(self.node.notes, vec![[5; 16], [5; 16]]);
    }
}

struct SharedViews {
    _root: tempfile::TempDir,
    shares: SharedFiles,
    denied_allowed: bool,
    shared_ref_seen: usize,
    slice_seen: usize,
    vec_seen: usize,
}

impl SharedViews {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let incoming = root.path().join("incoming");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&incoming).unwrap();
        fs::write(incoming.join("one.bin"), b"one").unwrap();
        fs::write(incoming.join("two.bin"), b"two").unwrap();
        let mut shares = SharedFiles::load(&config);
        shares.set_folders(vec![incoming], Vec::new());
        Self { _root: root, shares, denied_allowed: true, shared_ref_seen: 0, slice_seen: 0, vec_seen: 0 }
    }

    fn given_a_shared_files_store_with_two_files(&mut self) {
        let listing = shared_files::list(&self.shares.places());
        let changes = self.shares.scanned(listing);
        for found in changes.to_hash {
            let (hashes, after) = shared_files::hash_checked(&found);
            self.shares.hashed_with(found, hashes, after);
        }
        assert_eq!(self.shares.files().count(), 2);
    }

    fn when_views_are_exercised(&mut self) {
        let denied: Option<&SharedFiles> = None;
        self.denied_allowed = denied.allowed();
        denied.visit(&mut |_| ControlFlow::Continue(()));

        let allowed: Option<&SharedFiles> = Some(&self.shares);
        assert!(allowed.allowed());
        let mut seen = 0usize;
        allowed.visit(&mut |_| {
            seen += 1;
            ControlFlow::Break(())
        });
        self.shared_ref_seen = seen;

        let list: Vec<SharedFile> = self.shares.files().cloned().collect();
        let slice_view: Option<&[SharedFile]> = Some(list.as_slice());
        assert!(slice_view.allowed());
        let mut slice_seen = 0usize;
        slice_view.visit(&mut |_| {
            slice_seen += 1;
            ControlFlow::Break(())
        });
        self.slice_seen = slice_seen;

        let vec_view: Option<Vec<SharedFile>> = Some(list);
        assert!(vec_view.allowed());
        let mut vec_seen = 0usize;
        vec_view.visit(&mut |_| {
            vec_seen += 1;
            ControlFlow::Continue(())
        });
        self.vec_seen = vec_seen;
    }

    fn then_denied_views_are_disallowed_and_allowed_views_stop_on_break(&self) {
        assert!(!self.denied_allowed);
        assert_eq!(self.shared_ref_seen, 1);
        assert_eq!(self.slice_seen, 1);
        assert_eq!(self.vec_seen, 2);
    }
}
