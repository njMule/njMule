// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What clients tell as they ask us for a file, and what those we download from have for us: what counts in their
//! score, and how rare a shared file is.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use njmule_engine::files::shared_files::SharedFile;
use njmule_engine::net::tcp_connection::{FrameReader, FrameWriter, TcpConnection};
use njmule_engine::peer::peer_link::{self, LinkEvent, LinkHandle};
use njmule_engine::protocol::ed2k::client_messages::{self, PartStatus};
use njmule_engine::protocol::ed2k::client_reasks::{self, Ping};
use njmule_engine::protocol::ed2k::hello::{Hello, MISC1_UDP_VERSION_SHIFT, Ours};
use njmule_engine::protocol::io::PacketWriter;
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol};
use njmule_engine::upload::client_analyzer::{
    AnalyzerReason, CHUNK_UNIT, ClientAnalyzer, FLAG_FILE_FAKER, FLAG_HOLD_SECS, SourceStanding,
};
use njmule_engine::upload::credits::Credits;
use njmule_engine::upload::upload_manager::{Settings, UploadManager};
use njmule_engine::upload::uploadable::Uploadable;
use tokio::sync::mpsc;

const FILE: [u8; 16] = [0x40; 16];
const CLIENT: [u8; 16] = [0x11; 16];
const UDP_PORT: u16 = 4673;

#[tokio::test]
async fn should_flag_a_client_that_asks_for_a_file_it_says_it_has() {
    for (parts, flagged) in [(vec![true, true], true), (vec![true, false], false), (vec![], false)] {
        let mut queue = Queue::new();

        queue.when_a_client_with_parts_asks_for_the_file(CLIENT, parts, 3);

        queue.then_it_is_flagged(flagged);
    }
}

#[tokio::test]
async fn should_flag_a_client_that_asks_for_a_file_we_download_from_it_whole() {
    for (complete, flagged) in [(vec![FILE], true), (vec![[0x41; 16]], false)] {
        let mut queue = Queue::new();
        queue.given_we_download_from(CLIENT, SourceStanding { needed: true, complete });

        queue.when_a_client_with_parts_asks_for_the_file(CLIENT, vec![], 3);

        queue.then_it_is_flagged(flagged);
    }
}

#[test]
fn should_forgive_a_false_claim_once_a_client_asks_honestly_later() {
    for (after, flagged) in [(FLAG_HOLD_SECS - 1, true), (FLAG_HOLD_SECS, false)] {
        let mut analyzer = ClientAnalyzer::in_memory();
        analyzer.record_file_faker(CLIENT, true, 1_000);

        analyzer.record_honest_request(&CLIENT, 1_000 + after);

        assert_eq!(analyzer.get(&CLIENT).unwrap().has_flag(FLAG_FILE_FAKER), flagged, "after {after} s");
    }
}

#[tokio::test]
async fn should_count_what_a_client_sent_us_only_while_it_has_parts_we_need() {
    for (needed, score) in [(true, Some(2_000)), (false, Some(1_000))] {
        let mut queue = Queue::new();
        queue.given_a_client_sent_us_chunks(CLIENT, 10);

        queue.given_we_download_from(CLIENT, SourceStanding { needed, complete: vec![] });

        queue.then_its_score_is(score);
    }
}

#[tokio::test]
async fn should_know_who_waits_for_a_file_and_whether_it_is_trusted() {
    let mut queue = Queue::new();

    queue.when_a_client_with_parts_asks_for_the_file(CLIENT, vec![], 3);

    assert_eq!(queue.uploads.requester_trusted(&CLIENT, &FILE), Some(true));
    assert_eq!(queue.uploads.requester_trusted(&CLIENT, &[0x41; 16]), None);
}

#[tokio::test]
async fn should_count_what_those_that_ask_for_a_file_tell_of_it() {
    let mut queue = Queue::new();
    queue.when_a_client_with_parts_asks_for_the_file([0x21; 16], vec![true, false], 2);
    queue.when_a_client_with_parts_asks_for_the_file([0x22; 16], vec![false, false], 900);

    queue.when_a_client_with_parts_asks_for_the_file([0x23; 16], vec![true, false], 3);

    queue.then_the_file_is_asked_for_by(3, 2, Some(3));
}

#[tokio::test]
async fn should_take_what_a_client_tells_as_it_asks_again_over_udp() {
    let mut queue = Queue::new();
    queue.given_a_client_with_the_slot();
    queue.when_a_client_with_parts_asks_for_the_file(CLIENT, vec![], 2);

    queue.when_it_asks_again_over_udp(vec![true, false], 7);

    queue.then_the_file_is_asked_for_by(2, 1, Some(7));
}

/// The uploads of one file with one slot, and the clients that ask for it.
struct Queue {
    uploads: UploadManager,
    links: u64,
    events: mpsc::UnboundedSender<LinkEvent>,
}

impl Queue {
    fn new() -> Self {
        let settings = Settings {
            max_upload_kibps: 0,
            upload_capacity_kibps: 0,
            max_slots: 1,
            slot_speed_kibps: 0,
            queue_size: 100,
            save_wait_time: false,
            obfuscation: false,
            friend_slot: None,
        };
        let credits = Credits::load(&PathBuf::from("none"), njmule_engine::upload::credits::system_clock());
        let mut uploads = UploadManager::new(mpsc::unbounded_channel().0, credits, settings);
        uploads.set_client_analyzer_enabled(true);
        Self { uploads, links: 0, events: mpsc::unbounded_channel().0 }
    }

    fn given_we_download_from(&mut self, user_hash: [u8; 16], standing: SourceStanding) {
        self.uploads.set_source_standings([(user_hash, standing)].into());
    }

    fn given_a_client_sent_us_chunks(&mut self, user_hash: [u8; 16], chunks: u64) {
        self.uploads.analyzer_mut().record_download_bytes(user_hash, true, chunks * CHUNK_UNIT, false, false, 1_000);
    }

    fn when_a_client_with_parts_asks_for_the_file(&mut self, user_hash: [u8; 16], parts: Vec<bool>, sources: u16) {
        self.links += 1;
        let link = self.link();
        let misc_options1 = client_reasks::UDP_VERSION << MISC1_UDP_VERSION_SHIFT;
        let ours = Ours { nick: "asker", udp_port: UDP_PORT, kad_port: 0, misc_options1, misc_options2: 0 };
        let hello = Hello::of(user_hash, 0, 4662, &ours, 0, 0);
        let mut asked = PacketWriter::new();
        asked.hash16(&FILE);
        PartStatus { part_count: parts.len(), parts }.write(&mut asked).unwrap();
        asked.u16(sources);
        self.receive(&link, &hello, &Packet::written(protocol::EDONKEY, client::REQUESTFILENAME, asked));
        self.receive(&link, &hello, &client_messages::for_file(client::STARTUPLOADREQ, &FILE));
    }

    fn given_a_client_with_the_slot(&mut self) {
        self.when_a_client_with_parts_asks_for_the_file([0x31; 16], vec![], 1);
    }

    fn when_it_asks_again_over_udp(&mut self, parts: Vec<bool>, complete_sources: u32) {
        let parts = PartStatus { part_count: parts.len(), parts };
        let ping = Ping { file: FILE, parts, complete_sources }.encode(client_reasks::UDP_VERSION).unwrap();
        let find = |file: &[u8; 16]| (*file == FILE).then(shared);
        let at = Instant::now() + Duration::from_secs(30 * 60);
        assert!(self.uploads.reasked(self.address().ip(), UDP_PORT, &ping, &find, at).is_some());
    }

    fn then_the_file_is_asked_for_by(&self, clients: usize, partial: u32, complete: Option<u32>) {
        let requesters = &self.uploads.requesters()[&FILE];
        assert_eq!((requesters.count, requesters.partial, requesters.complete_sources()), (clients, partial, complete));
    }

    fn then_it_is_flagged(&self, flagged: bool) {
        let found = self.uploads.analyzer().get(&CLIENT).is_some_and(|record| record.has_flag(FLAG_FILE_FAKER));
        assert_eq!(found, flagged);
        let reasons = self.uploads.behaviour(&CLIENT, 1_000).map(|summary| summary.reasons).unwrap_or_default();
        assert_eq!(reasons.contains(&AnalyzerReason::FileFaker), flagged);
    }

    fn then_its_score_is(&self, milli: Option<u32>) {
        assert_eq!(self.uploads.behaviour(&CLIENT, 1_000).map(|summary| summary.score_milli), milli);
    }

    fn receive(&mut self, link: &LinkHandle, hello: &Hello, packet: &Packet) {
        let find = |file: &[u8; 16]| (*file == FILE).then(shared);
        let visible: Option<Vec<SharedFile>> = None;
        let now = Instant::now();
        self.uploads.received(link, hello, true, packet, hello, &find, &visible, &|_| None, now);
    }

    // Each client has an address of its own; this is the last one's.
    fn address(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::from(0xC633_6400 + u32::try_from(self.links).unwrap()), 4662))
    }

    fn link(&self) -> LinkHandle {
        let (input, output) = tokio::io::split(tokio::io::duplex(4096).0);
        let remote = self.address();
        let (input, output) = (FrameReader::new(input, None), FrameWriter::new(output, None));
        let connection = TcpConnection::new(input, output, remote, None, false, frame_limits::client);
        peer_link::start(self.links, connection, self.events.clone())
    }
}

fn shared() -> Uploadable {
    Uploadable {
        hash: FILE,
        name: "rare.bin".to_owned(),
        size: 4096,
        part_hashes: Vec::new(),
        parts: None,
        data: PathBuf::from("rare.bin"),
        aich_hash: None,
    }
}
