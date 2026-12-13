// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Endgame source trim: pure selection rules and integration with [`DownloadManager`].

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::panic
)]

use crate::download_lab;
use crate::scripted_source;

use std::time::Duration;

use download_lab::Downloads;
use njmule_engine::api::download_info::SourceState;
use njmule_engine::api::ed2k_link::{FileLink, Source};
use njmule_engine::download::endgame_trim::{self, BLOCKS_LEFT, Candidate, GRACE, INTERVAL, SECONDS_LEFT};
use njmule_engine::files::hash::ed2k::{self, EMBLOCKSIZE};
use njmule_engine::protocol::ed2k::client_messages::{FileStatus, Range, RequestParts, SendingPart};
use njmule_engine::protocol::packet::opcodes::client;
use njmule_engine::protocol::packet::{Packet, protocol};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use scripted_source::{Link, ScriptedSource};

const OUR_ID: u32 = u32::from_le_bytes([198, 51, 100, 9]);

struct Rules {
    candidates: Vec<Candidate<u32>>,
    blocks_left: u64,
    dropped: Vec<u32>,
}

impl Rules {
    fn new() -> Self {
        Self { candidates: Vec::new(), blocks_left: 2, dropped: Vec::new() }
    }

    fn given_blocks_left(&mut self, blocks: u64) {
        self.blocks_left = blocks;
    }

    fn given_source(&mut self, id: u32, rate: u64, has_all: bool, droppable: bool) {
        self.candidates.push(Candidate { id, rate, has_all, droppable });
    }

    fn when_trimming(&mut self) {
        self.dropped = endgame_trim::to_drop(self.candidates.clone(), self.blocks_left);
    }

    fn then_dropped_are(&self, expected: &[u32]) {
        assert_eq!(self.dropped, expected);
    }
}

struct LiveEndgame {
    data: Vec<u8>,
    hash: [u8; 16],
    downloads: Option<Downloads>,
    sources: Vec<ScriptedSource>,
    links: Vec<(Link, Vec<Range>)>,
    sent: Vec<u64>,
}

impl LiveEndgame {
    fn new() -> Self {
        // Seven blocks (one single part): each of the three sources gets its own blocks right away, and the combined
        // delivery rate reaches endgame by estimated time remaining (<= SECONDS_LEFT).
        let mut data = vec![0u8; 7 * EMBLOCKSIZE as usize];
        StdRng::seed_from_u64(0xE1D6_A3E1).fill(&mut data[..]);
        let hash = ed2k::md4(&data);
        Self { data, hash, downloads: None, sources: Vec::new(), links: Vec::new(), sent: Vec::new() }
    }

    async fn given_three_complete_sources_with_slots(&mut self) {
        let mut sources = Vec::new();
        let mut link_sources = Vec::new();
        for index in 0..3u8 {
            let source = ScriptedSource::new([0x30 + index; 16], 0, 0).await;
            link_sources.push(Source { host: "127.0.0.1".to_owned(), port: source.port() });
            sources.push(source);
        }
        let link = FileLink::new(
            "endgame.bin".to_owned(),
            self.data.len() as u64,
            self.hash,
            None,
            Vec::new(),
            link_sources,
            Vec::new(),
        )
        .unwrap();
        let downloads = Downloads::start([0xab; 16], OUR_ID, Downloads::settings());
        downloads.add(link).await;
        let mut links = Vec::new();
        for source in &sources {
            let mut peer = source.accept().await;
            peer.until(protocol::EDONKEY, client::SETREQFILEID).await;
            peer.send(&FileStatus { file: self.hash, part_count: 0, parts: Vec::new() }.encode().unwrap()).await;
            peer.until(protocol::EDONKEY, client::STARTUPLOADREQ).await;
            peer.send(&Packet::empty(protocol::EDONKEY, client::ACCEPTUPLOADREQ)).await;
            let asked = peer.until(protocol::EDONKEY, client::REQUESTPARTS).await.pop().unwrap();
            let ranges: Vec<Range> =
                RequestParts::decode(&asked).unwrap().ranges.into_iter().filter(|r| r.end > r.start).collect();
            assert!(!ranges.is_empty());
            links.push((peer, ranges));
        }
        self.sent = vec![0; links.len()];
        self.sources = sources;
        self.links = links;
        self.downloads = Some(downloads);
    }

    async fn when_sources_deliver_at_rates_for_seconds(&mut self, bytes_per_second: [u64; 3], seconds: u32) {
        let downloads = self.downloads.as_ref().unwrap();
        for _ in 0..seconds {
            for (index, &rate) in bytes_per_second.iter().enumerate() {
                let (peer, ranges) = &mut self.links[index];
                let mut left = rate;
                let mut offset = self.sent[index];
                for range in ranges.iter() {
                    let len = range.end.saturating_sub(range.start);
                    if offset >= len {
                        offset -= len;
                        continue;
                    }
                    let start = range.start + offset;
                    let take = left.min(range.end.saturating_sub(start).saturating_sub(1));
                    if take > 0 {
                        let end = start + take;
                        let payload = self.data[start as usize..end as usize].to_vec();
                        let packet = SendingPart { file: self.hash, start, end, data: payload }.encode(false).unwrap();
                        peer.send(&packet).await;
                        self.sent[index] += take;
                        left -= take;
                    }
                    offset = 0;
                    if left == 0 {
                        break;
                    }
                }
            }
            let expected_total: u64 = self.sent.iter().sum();
            let hash = self.hash;
            downloads
                .wait_for("bytes received in this second", move |lab| {
                    lab.manager
                        .sources()
                        .iter()
                        .filter(|source| source.file == hash)
                        .map(|source| source.received)
                        .sum::<u64>()
                        >= expected_total
                })
                .await;
            downloads.advance(Duration::from_secs(1));
        }
    }

    async fn then_all_three_sources_are_still_downloading(&self) {
        let downloads = self.downloads.as_ref().unwrap();
        let hash = self.hash;
        downloads
            .wait_for("all three sources downloading", move |lab| {
                lab.manager
                    .sources()
                    .iter()
                    .filter(|source| source.file == hash && source.state == SourceState::Downloading)
                    .count()
                    == 3
            })
            .await;
    }

    async fn then_the_slow_source_is_released_while_the_two_fast_sources_stay(&mut self) {
        let downloads = self.downloads.as_ref().unwrap();
        downloads.advance(INTERVAL + Duration::from_secs(1));
        self.links[2].0.until(protocol::EDONKEY, client::CANCELTRANSFER).await;
        let hash = self.hash;
        let fast_a = self.sources[0].port();
        let fast_b = self.sources[1].port();
        let slow = self.sources[2].port();
        downloads
            .wait_for("slow source released and fast sources kept", move |lab| {
                let sources = lab.manager.sources();
                let state_of = |port: u16| {
                    sources
                        .iter()
                        .find(|source| source.file == hash && source.address.ends_with(&format!(":{port}")))
                        .map(|source| source.state)
                };
                state_of(fast_a) == Some(SourceState::Downloading)
                    && state_of(fast_b) == Some(SourceState::Downloading)
                    && state_of(slow) != Some(SourceState::Downloading)
            })
            .await;
    }
}

#[test]
fn should_detect_endgame_by_remaining_blocks_ratio_or_estimated_time() {
    let size = 100 * 1024 * 1024; // 100 MiB
    assert!(!endgame_trim::reached(0, size, 100_000, EMBLOCKSIZE));
    assert!(!endgame_trim::reached(EMBLOCKSIZE, 0, 100_000, EMBLOCKSIZE));
    // Well above all three thresholds.
    assert!(!endgame_trim::reached(10 * EMBLOCKSIZE, size, 10_000, EMBLOCKSIZE));
    // Reached by remaining blocks (<= BLOCKS_LEFT * block_size).
    assert!(endgame_trim::reached(BLOCKS_LEFT * EMBLOCKSIZE, size, 0, EMBLOCKSIZE));
    // Reached by 99.9% ratio (left <= size / 1000) on a large file.
    let huge = 2 * 1024 * 1024 * 1024; // 2 GiB -> 0.1% ~= 2 MiB (> 3 blocks)
    assert!(endgame_trim::reached(huge / 1000, huge, 0, EMBLOCKSIZE));
    // Reached by estimated finish time (left <= rate * SECONDS_LEFT).
    assert!(endgame_trim::reached(10 * EMBLOCKSIZE, size, (10 * EMBLOCKSIZE) / SECONDS_LEFT + 1, EMBLOCKSIZE));
}

#[test]
fn should_drop_nothing_without_an_actively_delivering_complete_source() {
    let mut rules = Rules::new();
    rules.given_source(1, 50_000, false, true);
    rules.given_source(2, 0, true, true);
    rules.given_source(3, 1_000, false, true);

    rules.when_trimming();

    rules.then_dropped_are(&[]);
}

#[test]
fn should_keep_fastest_complete_source_and_one_backup_and_release_incomplete_and_slow_sources() {
    let mut rules = Rules::new();
    rules.given_blocks_left(3);
    rules.given_source(1, 100_000, true, true); // keeper
    rules.given_source(2, 80_000, true, true); // backup
    rules.given_source(3, 50_000, true, true); // fast enough (>= 100k / 5) and within blocks_left = 3
    rules.given_source(4, 20_000, true, true); // exactly 5x slower -> dropped
    rules.given_source(5, 200_000, false, true); // fast but lacks a needed part -> dropped

    rules.when_trimming();

    // Slowest first: id 4 (rate 20_000), then id 5 (rate 200_000, incomplete).
    rules.then_dropped_are(&[4, 5]);
}

#[test]
fn should_trim_excess_complete_sources_beyond_remaining_blocks_keeping_at_least_two() {
    let mut rules = Rules::new();
    rules.given_blocks_left(1);
    rules.given_source(1, 100_000, true, true); // keeper
    rules.given_source(2, 95_000, true, true); // backup (kept: MIN_KEPT = 2)
    rules.given_source(3, 90_000, true, true); // fast, but excess beyond max(2, 1)
    rules.given_source(4, 85_000, true, true); // fast, but excess beyond max(2, 1)

    rules.when_trimming();

    rules.then_dropped_are(&[4, 3]);
}

#[test]
fn should_never_drop_non_droppable_sources() {
    let mut rules = Rules::new();
    rules.given_blocks_left(1);
    rules.given_source(1, 100_000, true, true);
    rules.given_source(2, 90_000, true, true);
    rules.given_source(3, 1_000, false, false);
    rules.given_source(4, 1_000, true, false);

    rules.when_trimming();

    rules.then_dropped_are(&[]);
}

#[tokio::test]
async fn should_release_a_slow_third_source_once_a_download_reaches_endgame_and_rates_settle() {
    let mut live = LiveEndgame::new();
    live.given_three_complete_sources_with_slots().await;

    // Before GRACE (10 s), all three sources stay downloading even with disparate rates.
    live.when_sources_deliver_at_rates_for_seconds([30_000, 20_000, 4_000], 5).await;
    live.then_all_three_sources_are_still_downloading().await;

    // Past GRACE (total 12 s > 10 s), the slow third source (>= 5x slower than the fastest) is released.
    let extra = u32::try_from(GRACE.as_secs()).unwrap() - 5 + 2;
    live.when_sources_deliver_at_rates_for_seconds([30_000, 20_000, 4_000], extra).await;

    live.then_the_slow_source_is_released_while_the_two_fast_sources_stay().await;
}
