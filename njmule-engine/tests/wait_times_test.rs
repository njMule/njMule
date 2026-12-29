// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persistence, expiry, identity checks and UploadManager integration of saved upload queue waiting times.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use njmule_engine::files::hash::ed2k;
use njmule_engine::files::shared_files::SharedFile;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle, LinkId};
use njmule_engine::protocol::ed2k::client_messages;
use njmule_engine::protocol::ed2k::hello::{Hello, Ours};
use njmule_engine::protocol::packet::frame_limits;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::upload::credits::{self, Credits};
use njmule_engine::upload::upload_manager::{self, Settings, UploadManager};
use njmule_engine::upload::uploadable::Uploadable;
use njmule_engine::upload::wait_times::{self, SavedWait, WaitTimes};
use tokio::sync::mpsc;

const FILE_HASH: [u8; 16] = [0xAA; 16];
const OURS: [u8; 16] = [0x01; 16];
const START_EPOCH: u64 = 1_700_000_000;

fn peer_hash(seed: u8) -> [u8; 16] {
    [seed; 16]
}

fn ip_v4(last: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(198, 51, 100, last))
}

fn ip_v6(last: u16) -> IpAddr {
    IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 1, 0, 0, 0, last))
}

// --- WaitTimes store and codec scenarios ---

struct StoreFixture {
    dir: tempfile::TempDir,
    clock: Arc<AtomicU64>,
    store: WaitTimes,
    taken: Option<Duration>,
    decoded: Result<Vec<([u8; 16], SavedWait)>, String>,
}

impl StoreFixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicU64::new(START_EPOCH));
        let store = Self::load(&dir, &clock);
        Self { dir, clock, store, taken: None, decoded: Ok(Vec::new()) }
    }

    fn load(dir: &tempfile::TempDir, clock: &Arc<AtomicU64>) -> WaitTimes {
        let now = Arc::clone(clock);
        WaitTimes::load(dir.path(), Box::new(move || now.load(Ordering::Relaxed)))
    }

    fn given_recorded(&mut self, seed: u8, waited: Duration, age: Duration, bound_ip: Option<IpAddr>) {
        self.store.record(peer_hash(seed), waited, age, bound_ip, 5_000);
    }

    fn given_saved_to_disk(&mut self) {
        self.store.save_with(&[], 5_000, false);
    }

    fn given_a_corrupt_file_on_disk(&self, bytes: &[u8]) {
        fs::write(self.dir.path().join(wait_times::FILE_NAME), bytes).unwrap();
    }

    fn given_time_advances(&self, by: Duration) {
        self.clock.fetch_add(by.as_secs(), Ordering::Relaxed);
    }

    fn when_reloaded(&mut self) {
        self.store = Self::load(&self.dir, &self.clock);
    }

    fn when_taken(&mut self, seed: u8, ip: IpAddr, identified: bool) {
        self.taken = self.store.take(&peer_hash(seed), ip, identified);
    }

    fn when_encoded_and_decoded(&mut self, entries: &[([u8; 16], SavedWait)]) {
        let bytes = wait_times::encode(entries).unwrap();
        self.decoded = wait_times::decode(&bytes).map_err(|e| e.to_string());
    }

    fn when_cleared_and_saved(&mut self) {
        self.store.clear();
        self.store.save_with(&[], 5_000, true);
    }

    fn then_taken_is(&self, expected: Option<Duration>) {
        assert_eq!(self.taken, expected);
    }

    fn then_file_exists(&self, expected: bool) {
        assert_eq!(self.dir.path().join(wait_times::FILE_NAME).exists(), expected);
    }
}

#[test]
fn should_round_trip_sui_ipv4_and_ipv6_entries_through_the_binary_codec() {
    let mut f = StoreFixture::new();
    let entries = vec![
        (peer_hash(1), SavedWait { waited_secs: 900, saved_at: START_EPOCH, bound_ip: None }),
        (peer_hash(2), SavedWait { waited_secs: 1800, saved_at: START_EPOCH + 5, bound_ip: Some(ip_v4(20)) }),
        (peer_hash(3), SavedWait { waited_secs: 3600, saved_at: START_EPOCH + 10, bound_ip: Some(ip_v6(7)) }),
    ];

    f.when_encoded_and_decoded(&entries);

    assert_eq!(f.decoded.unwrap(), entries);
}

#[test]
fn should_reject_corrupt_header_and_unknown_version_and_start_empty() {
    let mut f = StoreFixture::new();
    f.given_a_corrupt_file_on_disk(b"BAD!123456");

    f.when_reloaded();

    assert!(f.store.is_empty());
    assert!(wait_times::decode(b"NJWT\x99\x00\x00\x00\x00").is_err());
}

#[test]
fn should_restore_sui_wait_across_ip_change_and_consume_entry_once() {
    let mut f = StoreFixture::new();
    f.given_recorded(1, Duration::from_secs(3600), Duration::ZERO, None);
    f.given_saved_to_disk();
    f.when_reloaded();

    f.when_taken(1, ip_v4(99), false);
    f.then_taken_is(None);

    f.when_taken(1, ip_v4(99), true);
    f.then_taken_is(Some(Duration::from_secs(3600)));

    f.when_taken(1, ip_v4(99), true);
    f.then_taken_is(None);
}

#[test]
fn should_bind_unsecured_wait_to_ip_without_consuming_on_spoof() {
    let mut f = StoreFixture::new();
    f.given_recorded(2, Duration::from_secs(2400), Duration::ZERO, Some(ip_v4(10)));
    f.given_saved_to_disk();
    f.when_reloaded();

    // Another IP claiming the same user hash is rejected and must not wipe the legitimate peer's entry.
    f.when_taken(2, ip_v4(11), false);
    f.then_taken_is(None);

    f.when_taken(2, ip_v4(10), false);
    f.then_taken_is(Some(Duration::from_secs(2400)));
}

#[test]
fn should_expire_entries_after_ttl_and_cap_saved_duration() {
    let mut f = StoreFixture::new();
    f.given_recorded(3, Duration::from_secs(48 * 3600), Duration::ZERO, None);
    f.given_recorded(4, Duration::from_secs(1200), Duration::from_secs(2 * 3600), None);
    f.given_saved_to_disk();

    f.given_time_advances(Duration::from_secs(10 * 3600));
    f.when_reloaded();

    // Entry 4 was already 2h old at record time, so 10h later it reached the 12h TTL.
    f.when_taken(4, ip_v4(4), true);
    f.then_taken_is(None);

    // Entry 3 is still within TTL, and its waited duration was capped to 24h.
    f.when_taken(3, ip_v4(3), true);
    f.then_taken_is(Some(wait_times::MAX_WAITED));
}

#[test]
fn should_delete_file_when_cleared() {
    let mut f = StoreFixture::new();
    f.given_recorded(5, Duration::from_secs(600), Duration::ZERO, None);
    f.given_saved_to_disk();
    f.then_file_exists(true);

    f.when_cleared_and_saved();

    f.then_file_exists(false);
}

// --- UploadManager integration scenarios ---

struct ManagerFixture {
    dir: tempfile::TempDir,
    clock: Arc<AtomicU64>,
    now: Instant,
    settings: Settings,
    manager: UploadManager,
    ours: Hello,
    file: Uploadable,
    next_link: LinkId,
    _events: mpsc::UnboundedReceiver<LinkEvent>,
    events_in: mpsc::UnboundedSender<LinkEvent>,
    _reads: mpsc::UnboundedReceiver<upload_manager::BlockRead>,
    links: Vec<LinkHandle>,
}

impl ManagerFixture {
    fn new(save_wait_time: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicU64::new(START_EPOCH));
        let now = Instant::now();
        let settings = Settings {
            max_upload_kibps: 10,
            upload_capacity_kibps: 0,
            max_slots: 2,
            slot_speed_kibps: 0,
            queue_size: 100,
            save_wait_time,
            obfuscation: false,
            friend_slot: None,
        };
        let (reads_in, reads) = mpsc::unbounded_channel();
        let (events_in, events) = mpsc::unbounded_channel();
        let manager = Self::build_manager(&dir, &clock, settings, reads_in);
        let ours = Hello::of(
            OURS,
            0,
            4662,
            &Ours { nick: "njMule", udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        );
        let file = Uploadable {
            hash: FILE_HASH,
            name: "dummy.bin".to_owned(),
            data: PathBuf::from("dummy.bin"),
            size: ed2k::PARTSIZE * 2,
            part_hashes: Vec::new(),
            parts: None,
            aich_hash: None,
        };
        Self {
            dir,
            clock,
            now,
            settings,
            manager,
            ours,
            file,
            next_link: 1,
            _events: events,
            events_in,
            _reads: reads,
            links: Vec::new(),
        }
    }

    fn build_manager(
        dir: &tempfile::TempDir,
        clock: &Arc<AtomicU64>,
        settings: Settings,
        reads_in: mpsc::UnboundedSender<upload_manager::BlockRead>,
    ) -> UploadManager {
        let c1 = Arc::clone(clock);
        let c2 = Arc::clone(clock);
        let credits = Credits::load(dir.path(), Box::new(move || c1.load(Ordering::Relaxed)));
        let wait_times = if settings.save_wait_time {
            WaitTimes::load(dir.path(), Box::new(move || c2.load(Ordering::Relaxed)))
        } else {
            WaitTimes::empty_at(dir.path(), Box::new(move || c2.load(Ordering::Relaxed)))
        };
        let mut manager = UploadManager::new(reads_in, credits, settings);
        manager.set_wait_times(wait_times);
        manager
    }

    fn make_link(&mut self, ip: IpAddr, port: u16) -> LinkHandle {
        let id = self.next_link;
        self.next_link += 1;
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
        let handle = peer_link::start(id, conn, self.events_in.clone());
        self.links.push(handle.clone());
        handle
    }

    fn peer_hello(seed: u8, port: u16) -> Hello {
        Hello::of(
            peer_hash(seed),
            0x0102_0304,
            port,
            &Ours { nick: &format!("peer-{seed}"), udp_port: 0, kad_port: 0, misc_options1: 0, misc_options2: 0 },
            0,
            0,
        )
    }

    fn given_two_slots_are_busy(&mut self) {
        self.given_peer_requests_upload(101, ip_v4(101), true);
        self.given_peer_requests_upload(102, ip_v4(102), true);
        assert_eq!(self.manager.slot_count(), 2);
    }

    fn given_peer_has_pinned_sui_key(&mut self, seed: u8) {
        self.manager.credits_mut().identified(peer_hash(seed), &[seed, 1, 2, 3, 4]);
        // Credits only saves records with non-zero bytes, so record 1 byte uploaded to persist the pinned key.
        self.manager.credits_mut().uploaded(peer_hash(seed), 1);
    }

    fn given_peer_requests_upload(&mut self, seed: u8, ip: IpAddr, trusted: bool) -> LinkId {
        let port = 4662 + u16::from(seed);
        let handle = self.make_link(ip, port);
        let id = handle.id();
        let peer = Self::peer_hello(seed, port);
        let packet = client_messages::for_file(client::STARTUPLOADREQ, &FILE_HASH);
        let file = self.file.clone();
        let find = |hash: &[u8; 16]| (*hash == FILE_HASH).then(|| file.clone());
        let visible: Option<Vec<SharedFile>> = None;
        let sources = |_: &[u8; 16]| None;
        self.manager.received(&handle, &peer, trusted, &packet, &self.ours, &find, &visible, &sources, self.now);
        id
    }

    fn advance(&mut self, by: Duration) {
        self.now += by;
        self.clock.fetch_add(by.as_secs(), Ordering::Relaxed);
    }

    fn tick(&mut self) {
        let file = self.file.clone();
        let find = |hash: &[u8; 16]| (*hash == FILE_HASH).then(|| file.clone());
        self.manager.tick(self.settings, &find, self.now);
    }

    fn when_engine_restarts(&mut self) {
        self.manager.close_at(self.now);
        let (reads_in, reads) = mpsc::unbounded_channel();
        self._reads = reads;
        self.manager = Self::build_manager(&self.dir, &self.clock, self.settings, reads_in);
    }

    fn waited_of(&mut self, seed: u8) -> Option<Duration> {
        self.manager
            .uploads(self.now)
            .into_iter()
            .find(|u| u.user_hash == peer_hash(seed) && u.sent.is_none())
            .map(|u| u.waited)
    }

    fn rank_of(&self, seed: u8) -> Option<usize> {
        self.manager.rank_of(&peer_hash(seed), self.now)
    }
}

#[tokio::test]
async fn should_preserve_waiting_time_across_restart_for_sui_peer_even_on_new_ip() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_has_pinned_sui_key(1);
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(30 * 60));

    f.when_engine_restarts();
    f.advance(Duration::from_secs(10 * 60));
    f.given_two_slots_are_busy();
    // A brand new peer arrives before peer 1 returns.
    f.given_peer_requests_upload(2, ip_v4(2), true);
    // Peer 1 returns from a different IP after a router reboot, completing SUI asynchronously.
    let link = f.given_peer_requests_upload(1, ip_v4(50), false);
    assert_eq!(f.waited_of(1), Some(Duration::ZERO), "held back until SUI finishes");

    f.manager.identified(link);

    assert_eq!(f.waited_of(1), Some(Duration::from_secs(30 * 60)));
    assert_eq!(f.rank_of(1), Some(1));
    assert_eq!(f.rank_of(2), Some(2));
}

#[tokio::test]
async fn should_preserve_waiting_time_on_purge_without_counting_offline_silence() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(1, ip_v4(1), true);
    // Peer waits 25 minutes and re-asks, then disappears past PURGE_AFTER (1h).
    f.advance(Duration::from_secs(25 * 60));
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(upload_manager::PURGE_AFTER + Duration::from_secs(60));
    f.tick();
    assert_eq!(f.rank_of(1), None, "purged after silence");

    // Two hours later the peer reconnects from the same IP: only the 25 minutes up to last_ask count.
    f.advance(Duration::from_secs(2 * 3600));
    f.given_peer_requests_upload(1, ip_v4(1), true);

    assert_eq!(f.waited_of(1), Some(Duration::from_secs(25 * 60)));
}

#[tokio::test]
async fn should_not_restore_unsecured_peer_from_a_different_ip() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(20 * 60));

    f.when_engine_restarts();
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(1, ip_v4(2), true);

    assert_eq!(f.waited_of(1), Some(Duration::ZERO));
}

#[tokio::test]
async fn should_not_preserve_waiting_time_for_a_peer_that_received_a_slot_or_was_banned() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_has_pinned_sui_key(1);
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(15 * 60));

    // Ban wipes peer 1's waiting time.
    f.manager.ban(ip_v4(1), f.now, "test ban");
    f.when_engine_restarts();
    // Occupy the two slots with fresh peers so both peer 1 and former slot-holder 101 land in waiting.
    f.given_peer_requests_upload(103, ip_v4(103), true);
    f.given_peer_requests_upload(104, ip_v4(104), true);
    f.given_peer_requests_upload(1, ip_v4(1), true);
    assert_eq!(f.waited_of(1), Some(Duration::ZERO));

    // Peer 101 was uploading in a slot before restart, so it also gets no saved wait time.
    f.given_peer_requests_upload(101, ip_v4(101), true);
    assert_eq!(f.waited_of(101), Some(Duration::ZERO));
}

#[tokio::test]
async fn should_clear_saved_file_when_feature_is_disabled() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(10 * 60));
    f.when_engine_restarts();
    assert!(f.dir.path().join(wait_times::FILE_NAME).exists());

    f.settings.save_wait_time = false;
    f.manager.set_settings(f.settings);

    assert!(!f.dir.path().join(wait_times::FILE_NAME).exists());
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(1, ip_v4(1), true);
    assert_eq!(f.waited_of(1), Some(Duration::ZERO));
}

#[tokio::test]
async fn should_preserve_waiting_time_when_callback_fails_for_a_queued_peer() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_has_pinned_sui_key(1);
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(18 * 60));
    let link = f.given_peer_requests_upload(1, ip_v4(1), true);
    // Peer disconnects before its turn comes.
    f.manager.closed(link);
    // Free one slot so the manager calls peer 1 back.
    let slot_link = f.links[0].id();
    f.manager.closed(slot_link);
    f.advance(Duration::from_secs(5 * 60));
    f.tick();
    assert_eq!(f.manager.take_calls().len(), 1);

    // Outgoing call fails: peer leaves queue, wait up to last_ask (18 min, not 23 min) is saved.
    f.manager.call_failed_at(peer_hash(1), "unreachable", f.now);
    assert_eq!(f.rank_of(1), None);

    // Re-fill slots and have peer 1 return from a new IP.
    f.given_peer_requests_upload(103, ip_v4(103), true);
    f.given_peer_requests_upload(1, ip_v4(60), true);
    assert_eq!(f.waited_of(1), Some(Duration::from_secs(18 * 60)));
}

#[tokio::test]
async fn should_keep_unclaimed_entries_alongside_active_peers_on_deferred_periodic_save() {
    let mut f = ManagerFixture::new(true);
    f.given_two_slots_are_busy();
    f.given_peer_has_pinned_sui_key(1);
    f.given_peer_requests_upload(1, ip_v4(1), true);
    f.advance(Duration::from_secs(20 * 60));
    f.when_engine_restarts();

    // After restart, peer 1 has not returned yet while peer 2 waits in the new session.
    f.manager.defer_credits_save();
    f.given_two_slots_are_busy();
    f.given_peer_requests_upload(2, ip_v4(2), true);
    f.tick();
    f.advance(Duration::from_secs(14 * 60));
    f.tick();

    let snapshot = f.manager.take_wait_times_save().expect("deferred wait times snapshot");
    snapshot.write().unwrap();

    // Reload directly and verify both the unclaimed peer 1 and active peer 2 are present, and clients.met is untouched.
    let reloaded = WaitTimes::load(
        f.dir.path(),
        Box::new({
            let c = Arc::clone(&f.clock);
            move || c.load(Ordering::Relaxed)
        }),
    );
    assert_eq!(reloaded.len(), 2);
    let credits_data = fs::read(f.dir.path().join(credits::FILE_NAME)).unwrap();
    assert_eq!(credits_data[0], 0x12, "clients.met stays standard format");
}
