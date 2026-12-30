// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the `ed3k` side asks of the engine that owns the downloads and the shared files, and what the engine tells it.

use std::net::SocketAddr;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::oneshot;

use crate::api::search_result::SearchResult;
use crate::ed3k::shares::SharedEntry;
use crate::search::search_expr::SearchExpr;

/// A 256 KiB block of a file, or its shorter last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockSpan {
    pub offset: u64,
    pub length: u32,
}

impl BlockSpan {
    pub fn end(&self) -> u64 {
        self.offset.saturating_add(u64::from(self.length))
    }
}

/// A running download that `ed3k` nodes may help with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub ed2k: [u8; 16],
    pub size: u64,
    pub name: String,
    /// Whether the part hashes are known, which check the parts.
    pub has_hash_set: bool,
    /// Its eD2K parts that miss every byte, and those that miss some.
    pub untouched: Vec<bool>,
    pub incomplete: Vec<bool>,
    /// The data, when every byte is there but no part hashes came to check it.
    pub unchecked_data: Option<PathBuf>,
    /// Its eD2K sources whose user hash says they speak `ed3k`: where, and the start of their node ID (§14.2).
    pub hinted: Vec<(SocketAddr, [u8; 12])>,
}

/// What the `ed3k` side asks of the engine.
#[derive(Debug)]
pub enum HostRequest {
    /// The complete files shared now.
    Shares(oneshot::Sender<Vec<SharedEntry>>),
    /// The running downloads.
    Wanted(oneshot::Sender<Vec<Wanted>>),
    /// Takes up to `most` missing blocks of a download out of those eD2K sources are asked for, from the pieces of a
    /// source and, when given, inside one eD2K part.
    Reserve {
        file: [u8; 16],
        pieces: Vec<bool>,
        part: Option<usize>,
        most: usize,
        answer: oneshot::Sender<Vec<BlockSpan>>,
    },
    /// Gives blocks back that will not come.
    Release { file: [u8; 16], blocks: Vec<BlockSpan> },
    /// A block checked under the root of the file.
    Deliver { file: [u8; 16], start: u64, data: Vec<u8> },
    /// The part hashes of a download, computed from its data; whether they are those of its hash.
    HashSet { file: [u8; 16], hashes: Vec<[u8; 16]>, answer: oneshot::Sender<bool> },
    /// Bytes of a download that came under the root of another file: where no part check passed, they are downloaded
    /// again.
    Discard { file: [u8; 16], ranges: Vec<Range<u64>> },
    /// Files found for a search of the engine.
    Found { search: u64, results: Vec<SearchResult> },
}

/// What the engine tells the `ed3k` side.
#[derive(Debug, Clone)]
pub enum News {
    /// The share list changed.
    SharesChanged,
    /// A search started, whose results are also looked for on `ed3k`.
    Search { search: u64, expression: SearchExpr },
    /// A part of a download was checked under its MD4 hash.
    PartChecked { file: [u8; 16], part: usize, passed: bool },
}

/// The way to the engine; asks go unanswered once it stopped.
#[derive(Clone)]
pub struct Host(Arc<dyn Fn(HostRequest) + Send + Sync>);

impl Host {
    pub fn new(ask: impl Fn(HostRequest) + Send + Sync + 'static) -> Self {
        Self(Arc::new(ask))
    }

    async fn ask<T: Default>(&self, request: impl FnOnce(oneshot::Sender<T>) -> HostRequest) -> T {
        let (answer, answered) = oneshot::channel();
        (self.0)(request(answer));
        answered.await.unwrap_or_default()
    }

    pub async fn shares(&self) -> Vec<SharedEntry> {
        self.ask(HostRequest::Shares).await
    }

    pub async fn wanted(&self) -> Vec<Wanted> {
        self.ask(HostRequest::Wanted).await
    }

    pub async fn reserve(&self, file: [u8; 16], pieces: Vec<bool>, part: Option<usize>, most: usize) -> Vec<BlockSpan> {
        self.ask(|answer| HostRequest::Reserve { file, pieces, part, most, answer }).await
    }

    pub fn release(&self, file: [u8; 16], blocks: Vec<BlockSpan>) {
        if !blocks.is_empty() {
            (self.0)(HostRequest::Release { file, blocks });
        }
    }

    pub fn deliver(&self, file: [u8; 16], start: u64, data: Vec<u8>) {
        (self.0)(HostRequest::Deliver { file, start, data });
    }

    pub async fn hash_set(&self, file: [u8; 16], hashes: Vec<[u8; 16]>) -> bool {
        self.ask(|answer| HostRequest::HashSet { file, hashes, answer }).await
    }

    pub fn discard(&self, file: [u8; 16], ranges: Vec<Range<u64>>) {
        if !ranges.is_empty() {
            (self.0)(HostRequest::Discard { file, ranges });
        }
    }

    pub fn found(&self, search: u64, results: Vec<SearchResult>) {
        (self.0)(HostRequest::Found { search, results });
    }
}
