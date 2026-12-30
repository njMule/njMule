// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Uploading shared files to other nodes (`Protocol.md` §12): the queue and its slots, and the file streams.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prost::Message;
use tokio::sync::mpsc;

use crate::ed3k::exchange::{Exchange, Fault, Reader, Writer};
use crate::ed3k::host::BlockSpan;
use crate::ed3k::identity::NodeId;
use crate::ed3k::limit::Limit;
use crate::ed3k::lock;
use crate::ed3k::merkle::{BLOCK_SIZE, BlockTree, MAX_HASH_REQUEST_COUNT, MAX_QUEUED_HASH_REQUEST_COUNT, verify_block};
use crate::ed3k::node::Peer;
use crate::ed3k::shares::{Share, Shares};
use crate::ed3k::transfer::{MAX_OUTSTANDING, block_index, block_span};
use crate::ed3k::transport::{HostGroup, SiteGroup};
use crate::ed3k::wire::{
    BadBlock, Block, BlockRequest, Error, ErrorCode, FileRequest, FileStatus, Frame, HashAnswer, HashRequest,
    frame_type,
};
use crate::upload::blocks;

const MAX_WAITING: usize = 1_000;
const WAITING_PER_HOST: usize = 16;
const WAITING_PER_SITE: usize = 64;
const QUEUE_FULL_RETRY: u32 = 30 * 60;
/// What one turn at a slot gives: this much data, and this long, whichever ends later.
const TURN_BYTES: u64 = 16 * 1024 * 1024;
const TURN_MIN: Duration = Duration::from_secs(60);
const TURN_MAX: Duration = Duration::from_secs(60 * 60);
// A slot asked for nothing, or whose stream ended, is kept this long.
const SLOT_IDLE: Duration = Duration::from_secs(30);
// The place of a downloader that left is kept this long.
const PLACE_KEPT: Duration = Duration::from_secs(30 * 60);
const PING_EVERY: Duration = Duration::from_secs(30 * 60);
const PING_ANSWER: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_secs(5);
const READ_WAIT: Duration = Duration::from_secs(15);
const WRITE_WAIT: Duration = Duration::from_secs(120);
const HASHES_PER_HOST: u64 = 64_000;
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const BAD_BLOCK_AGAIN: Duration = Duration::from_secs(60 * 60);
const BAD_BLOCKS_PER_DAY: usize = 16;
const MAX_FRAMES_WAITING: usize = 32;

// What the queue tells a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Granted,
    /// Another stream of the same downloader took its place.
    Replaced,
}

struct Line {
    number: u64,
    turns: mpsc::UnboundedSender<Turn>,
}

struct Waiting {
    id: NodeId,
    ip: IpAddr,
    line: Option<Line>,
    left: Option<Instant>,
}

struct Slot {
    id: NodeId,
    ip: IpAddr,
    line: Option<Line>,
    granted: Instant,
    sent: u64,
    left: Option<Instant>,
}

#[derive(Default)]
struct Queue {
    // The next one first.
    waiting: VecDeque<Waiting>,
    slots: Vec<Slot>,
    lines: u64,
    hashes_by_file: HashMap<(NodeId, [u8; 32]), (u64, Instant)>,
    hashes_by_host: HashMap<HostGroup, (u64, Instant)>,
    bad_blocks: HashMap<([u8; 32], u64), Instant>,
    bad_block_senders: HashMap<NodeId, Vec<Instant>>,
}

/// Our uploads to `ed3k` nodes.
pub struct Uploads {
    shares: Arc<Shares>,
    limit: Arc<Limit>,
    slots: AtomicUsize,
    exempt: bool,
    queue: Mutex<Queue>,
}

/// An upload as it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub slots: usize,
    pub waiting: usize,
}

struct Place {
    number: u64,
    rank: u32,
    turns: mpsc::UnboundedReceiver<Turn>,
}

impl Queue {
    // Drops what nobody came back for, and gives the free slots to the next downloaders that are connected.
    fn fill(&mut self, slots: usize) {
        let now = Instant::now();
        let gone = |left: &Option<Instant>, kept| left.is_some_and(|at| now.saturating_duration_since(at) >= kept);
        self.slots.retain(|slot| !gone(&slot.left, SLOT_IDLE));
        self.waiting.retain(|waiting| !gone(&waiting.left, PLACE_KEPT));
        while self.slots.len() < slots {
            let Some(next) = self.waiting.iter().position(|waiting| waiting.line.is_some()) else {
                return;
            };
            let Some(waiting) = self.waiting.remove(next) else {
                return;
            };
            if let Some(line) = &waiting.line {
                let _ = line.turns.send(Turn::Granted);
            }
            let Waiting { id, ip, line, .. } = waiting;
            self.slots.push(Slot { id, ip, line, granted: now, sent: 0, left: None });
        }
    }

    fn rank(&self, number: u64) -> Option<u32> {
        let at = self.waiting.iter().position(|w| w.line.as_ref().is_some_and(|line| line.number == number))?;
        u32::try_from(at.saturating_add(1)).ok()
    }

    fn slot(&mut self, number: u64) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|slot| slot.line.as_ref().is_some_and(|line| line.number == number))
    }
}

impl Uploads {
    /// `exempt` in a network whose nodes may share addresses, as a test network's do.
    pub fn new(shares: Arc<Shares>, limit: Arc<Limit>, exempt: bool) -> Self {
        Self { shares, limit, slots: AtomicUsize::new(2), exempt, queue: Mutex::default() }
    }

    pub fn set_slots(&self, slots: usize) {
        self.slots.store(slots.max(2), Ordering::Relaxed);
        self.fill();
    }

    pub fn counts(&self) -> Counts {
        let queue = lock(&self.queue);
        Counts { slots: queue.slots.len(), waiting: queue.waiting.len() }
    }

    /// Whether the node whose ID starts with `obf_id` holds a slot or a place in the queue.
    pub fn knows(&self, obf_id: &[u8; 12]) -> bool {
        let queue = lock(&self.queue);
        queue
            .slots
            .iter()
            .map(|slot| slot.id)
            .chain(queue.waiting.iter().map(|w| w.id))
            .any(|id| id.obf_id() == *obf_id)
    }

    /// Gives free slots to those who wait; called now and then for slots and places nobody came back for.
    pub fn fill(&self) {
        lock(&self.queue).fill(self.slots.load(Ordering::Relaxed));
    }

    // A new stream takes the slot or place its downloader has, else a place at the end. None when there is no room.
    fn join(&self, peer: &Peer) -> Option<Place> {
        let (turns_in, turns) = mpsc::unbounded_channel();
        let mut queue = lock(&self.queue);
        queue.lines = queue.lines.wrapping_add(1);
        let number = queue.lines;
        let line = Line { number, turns: turns_in };
        let ip = peer.address.ip();
        if let Some(slot) = queue.slots.iter_mut().find(|slot| slot.id == peer.id) {
            (slot.left, slot.ip) = (None, ip);
            if let Some(old) = slot.line.replace(line) {
                let _ = old.turns.send(Turn::Replaced);
            }
            return Some(Place { number, rank: 0, turns });
        }
        if let Some(waiting) = queue.waiting.iter_mut().find(|waiting| waiting.id == peer.id) {
            (waiting.left, waiting.ip) = (None, ip);
            if let Some(old) = waiting.line.replace(line) {
                let _ = old.turns.send(Turn::Replaced);
            }
        } else {
            let near = |same: &dyn Fn(IpAddr) -> bool| queue.waiting.iter().filter(|w| same(w.ip)).count();
            let (host, site) = (HostGroup::of(ip), SiteGroup::of(ip));
            let crowded = !self.exempt
                && (near(&|other| HostGroup::of(other) == host) >= WAITING_PER_HOST
                    || near(&|other| SiteGroup::of(other) == site) >= WAITING_PER_SITE);
            if crowded || queue.waiting.len() >= MAX_WAITING {
                return None;
            }
            queue.waiting.push_back(Waiting { id: peer.id, ip, line: Some(line), left: None });
        }
        queue.fill(self.slots.load(Ordering::Relaxed));
        // A slot granted at once is told by the first answer, not by a turn.
        let rank = queue.rank(number).unwrap_or(0);
        Some(Place { number, rank, turns })
    }

    // The stream ended; `for_good` when its downloader wants nothing more or its connection is lost.
    fn leave(&self, number: u64, for_good: bool) {
        let now = Instant::now();
        let mut queue = lock(&self.queue);
        if let Some(slot) = queue.slot(number) {
            (slot.line, slot.left) = (None, Some(now));
            if for_good {
                queue.slots.retain(|slot| slot.left != Some(now));
            }
        } else if let Some(at) = queue.rank(number).and_then(|rank| usize::try_from(rank).ok()?.checked_sub(1)) {
            if for_good {
                queue.waiting.remove(at);
            } else if let Some(waiting) = queue.waiting.get_mut(at) {
                (waiting.line, waiting.left) = (None, Some(now));
            }
        }
        queue.fill(self.slots.load(Ordering::Relaxed));
    }

    // Counts what a slot sent; whether its turn is over, others waiting for theirs.
    fn sent(&self, number: u64, bytes: usize) -> bool {
        let mut queue = lock(&self.queue);
        let others = queue.waiting.iter().any(|waiting| waiting.line.is_some());
        let Some(slot) = queue.slot(number) else {
            return false;
        };
        slot.sent = slot.sent.saturating_add(bytes as u64);
        let held = slot.granted.elapsed();
        others && ((slot.sent >= TURN_BYTES && held >= TURN_MIN) || held >= TURN_MAX)
    }

    // Takes the slot away: its downloader waits again, at the end. The rank it has now.
    fn take_away(&self, number: u64) -> u32 {
        let mut queue = lock(&self.queue);
        let at = queue.slots.iter().position(|slot| slot.line.as_ref().is_some_and(|line| line.number == number));
        if let Some(at) = at {
            let Slot { id, ip, line, .. } = queue.slots.remove(at);
            queue.fill(self.slots.load(Ordering::Relaxed));
            queue.waiting.push_back(Waiting { id, ip, line, left: None });
        }
        queue.rank(number).unwrap_or(1)
    }

    // Whether the values asked for fit what a node may ask of a file in a day, and a host in a minute.
    fn may_have_hashes(&self, peer: &Peer, root: &[u8; 32], blocks: usize, count: u32) -> bool {
        let now = Instant::now();
        let mut queue = lock(&self.queue);
        queue.hashes_by_file.retain(|_, (_, since)| now.saturating_duration_since(*since) < DAY);
        queue.hashes_by_host.retain(|_, (_, since)| now.saturating_duration_since(*since) < MINUTE);
        let of_file = queue.hashes_by_file.get(&(peer.id, *root)).map_or(0, |(count, _)| *count);
        let of_host = queue.hashes_by_host.get(&HostGroup::of(peer.address.ip())).map_or(0, |(count, _)| *count);
        let count = u64::from(count);
        if of_file.saturating_add(count) > (blocks as u64).saturating_mul(2)
            || (!self.exempt && of_host.saturating_add(count) > HASHES_PER_HOST)
        {
            return false;
        }
        let queue = &mut *queue;
        for served in [
            queue.hashes_by_file.entry((peer.id, *root)).or_insert((0, now)),
            queue.hashes_by_host.entry(HostGroup::of(peer.address.ip())).or_insert((0, now)),
        ] {
            served.0 = served.0.saturating_add(count);
        }
        true
    }

    // A node may have us read a block of ours again once an hour, and sixteen a day.
    fn may_check(&self, peer: NodeId, root: [u8; 32], offset: u64) -> bool {
        let now = Instant::now();
        let mut queue = lock(&self.queue);
        queue.bad_blocks.retain(|_, at| now.saturating_duration_since(*at) < BAD_BLOCK_AGAIN);
        let told = queue.bad_block_senders.entry(peer).or_default();
        told.retain(|at| now.saturating_duration_since(*at) < DAY);
        if told.len() >= BAD_BLOCKS_PER_DAY {
            return false;
        }
        told.push(now);
        queue.bad_blocks.insert((root, offset), now).is_none()
    }

    /// Serves a file stream, from its first request until a side ends it.
    pub async fn serve(self: Arc<Self>, peer: Arc<Peer>, first: FileRequest, exchange: Exchange) {
        let Ok(root) = <[u8; 32]>::try_from(first.root.as_slice()) else {
            return exchange.refuse(ErrorCode::Malformed, 0).await;
        };
        let Some(share) = self.shares.get(&root).filter(|_| !first.done) else {
            return exchange.refuse(ErrorCode::NotFound, 0).await;
        };
        let shares = self.shares.clone();
        let Ok(Some(tree)) = tokio::task::spawn_blocking(move || shares.tree(&root)).await else {
            return exchange.refuse(ErrorCode::NotFound, 0).await;
        };
        let Some(place) = self.join(&peer) else {
            return exchange.refuse(ErrorCode::Busy, QUEUE_FULL_RETRY).await;
        };
        let Exchange { reader, writer } = exchange;
        let (frames_in, frames) = mpsc::channel(MAX_FRAMES_WAITING);
        let reading = tokio::spawn(read(reader, frames_in));
        let Place { number, rank, turns } = place;
        let mut stream = Stream {
            uploads: self.clone(),
            peer: peer.clone(),
            share,
            tree,
            number,
            rank,
            outstanding: VecDeque::new(),
            sent: Vec::new(),
            crossing: false,
            idle_since: Instant::now(),
            pinged: None,
            last_ping: Instant::now(),
            writer,
        };
        let ended = stream.run(&first, frames, turns).await;
        reading.abort();
        match ended {
            End::Replaced => {}
            End::Done => self.leave(number, true),
            End::Left => self.leave(number, !peer.is_open() && rank == 0),
        }
        stream.writer.finish();
        stream.writer.delivered().await;
    }
}

// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// The downloader wants nothing more.
    Done,
    /// Its place is kept for a while.
    Left,
    Replaced,
}

// Frames are read by a task of their own, as reading one cannot be broken off.
async fn read(mut reader: Reader, frames: mpsc::Sender<Result<Frame, Fault>>) {
    loop {
        let frame = reader.read().await;
        let last = frame.is_err();
        if frames.send(frame).await.is_err() || last {
            return;
        }
    }
}

struct Stream {
    uploads: Arc<Uploads>,
    peer: Arc<Peer>,
    share: Share,
    tree: Arc<BlockTree>,
    number: u64,
    // 0 while the downloader holds a slot.
    rank: u32,
    outstanding: VecDeque<BlockSpan>,
    sent: Vec<u64>,
    // The slot was taken away: requests sent before the downloader knew are neither served nor an offence.
    crossing: bool,
    idle_since: Instant,
    pinged: Option<Instant>,
    last_ping: Instant,
    writer: Writer,
}

impl Stream {
    async fn run(
        &mut self,
        first: &FileRequest,
        mut frames: mpsc::Receiver<Result<Frame, Fault>>,
        mut turns: mpsc::UnboundedReceiver<Turn>,
    ) -> End {
        if self.tell_all(first.brief).await.is_err() {
            return End::Left;
        }
        let mut checks = tokio::time::interval(CHECK_EVERY);
        loop {
            let step = tokio::select! {
                biased;
                frame = frames.recv() => match frame {
                    Some(Ok(frame)) => self.frame(&frame).await,
                    Some(Err(Fault::Malformed)) => self.refuse(ErrorCode::Malformed).await,
                    _ => Err(End::Left),
                },
                turn = turns.recv() => self.turn(turn).await,
                _ = checks.tick() => self.check().await,
                () = std::future::ready(()), if self.rank == 0 && !self.outstanding.is_empty() => self.send_block().await,
            };
            if let Err(end) = step {
                return end;
            }
        }
    }

    async fn write<M: Message>(&mut self, kind: u64, message: &M) -> Result<(), End> {
        match tokio::time::timeout(WRITE_WAIT, self.writer.write(kind, message)).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(End::Left),
        }
    }

    async fn refuse(&mut self, code: ErrorCode) -> Result<(), End> {
        self.write(frame_type::ERROR, &Error { code: code as i32, retry_after: 0 }).await?;
        Err(End::Left)
    }

    async fn tell_all(&mut self, brief: bool) -> Result<(), End> {
        let status = FileStatus {
            size: self.share.entry.size,
            name: if brief { String::new() } else { self.share.entry.name.clone() },
            ed2k: if brief { Vec::new() } else { self.share.entry.ed2k.to_vec() },
            // No bit is missing: the file is complete.
            have: Some(Vec::new()),
            rank: Some(self.rank),
            recheck: Some(0),
            ..FileStatus::default()
        };
        self.write(frame_type::FILE_STATUS, &status).await
    }

    async fn turn(&mut self, turn: Option<Turn>) -> Result<(), End> {
        match turn {
            Some(Turn::Granted) if self.rank == 0 => Ok(()),
            Some(Turn::Granted) => {
                self.rank = 0;
                self.outstanding.clear();
                self.idle_since = Instant::now();
                self.write(frame_type::FILE_STATUS, &FileStatus { rank: Some(0), ..FileStatus::default() }).await
            }
            Some(Turn::Replaced) | None => Err(End::Replaced),
        }
    }

    // A slot asked for nothing is taken away; a queued downloader is asked now and then whether it is still there.
    async fn check(&mut self) -> Result<(), End> {
        let now = Instant::now();
        let waited = |since: Instant| now.saturating_duration_since(since);
        if self.rank == 0 {
            if self.outstanding.is_empty() && waited(self.idle_since) >= SLOT_IDLE {
                return self.take_away().await;
            }
            return Ok(());
        }
        if self.pinged.is_some_and(|at| waited(at) >= PING_ANSWER) {
            return Err(End::Left);
        }
        let rank = lock(&self.uploads.queue).rank(self.number).unwrap_or(self.rank);
        if waited(self.last_ping) >= PING_EVERY {
            (self.last_ping, self.pinged) = (now, Some(now));
            let changed = (rank != self.rank).then_some(rank);
            self.rank = rank;
            let ping = FileStatus { rank: changed, ping: true, ..FileStatus::default() };
            return self.write(frame_type::FILE_STATUS, &ping).await;
        }
        Ok(())
    }

    async fn take_away(&mut self) -> Result<(), End> {
        let rank = self.uploads.take_away(self.number);
        self.rank = rank;
        self.outstanding.clear();
        self.crossing = true;
        let status = FileStatus { rank: Some(rank), recheck: Some(0), ..FileStatus::default() };
        self.write(frame_type::FILE_STATUS, &status).await
    }

    async fn frame(&mut self, frame: &Frame) -> Result<(), End> {
        let body = frame.body.as_slice();
        match frame.frame_type {
            frame_type::FILE_REQUEST => match FileRequest::decode(body) {
                Ok(request) => self.request(&request).await,
                Err(_) => self.refuse(ErrorCode::Malformed).await,
            },
            frame_type::BLOCK_REQUEST => match BlockRequest::decode(body) {
                Ok(request) => self.blocks(&request).await,
                Err(_) => self.refuse(ErrorCode::Malformed).await,
            },
            frame_type::HASH_REQUEST => match HashRequest::decode(body) {
                Ok(request) => self.hashes(&request).await,
                Err(_) => self.refuse(ErrorCode::Malformed).await,
            },
            frame_type::BAD_BLOCK => match BadBlock::decode(body) {
                Ok(bad) => self.bad_block(bad.offset).await,
                Err(_) => self.refuse(ErrorCode::Malformed).await,
            },
            frame_type::ERROR => Err(End::Left),
            _ => self.refuse(ErrorCode::Unsupported).await,
        }
    }

    async fn request(&mut self, request: &FileRequest) -> Result<(), End> {
        (self.crossing, self.pinged) = (false, None);
        if request.done {
            return Err(End::Done);
        }
        if request.want_sources > 0 {
            // We know no other source with a connection of its own.
            return self.write(frame_type::FILE_STATUS, &FileStatus::default()).await;
        }
        Ok(())
    }

    async fn blocks(&mut self, request: &BlockRequest) -> Result<(), End> {
        if self.crossing {
            return Ok(());
        }
        let asked = request.offset.len();
        if self.rank != 0 || self.outstanding.len().saturating_add(asked) > MAX_OUTSTANDING {
            return self.refuse(ErrorCode::Denied).await;
        }
        if asked != request.length.len() {
            return self.refuse(ErrorCode::Malformed).await;
        }
        for (offset, length) in request.offset.iter().zip(&request.length) {
            let block = BlockSpan { offset: *offset, length: *length };
            let known = block_span(self.share.entry.size, block_index(*offset)) == Some(block);
            if !known || self.outstanding.contains(&block) {
                return self.refuse(ErrorCode::Malformed).await;
            }
            self.outstanding.push_back(block);
        }
        Ok(())
    }

    async fn hashes(&mut self, request: &HashRequest) -> Result<(), End> {
        let blocks = self.tree.block_cvs.len();
        let (Ok(first), Ok(count)) = (usize::try_from(request.first), usize::try_from(request.count)) else {
            return self.refuse(ErrorCode::Malformed).await;
        };
        if request.count > MAX_HASH_REQUEST_COUNT || first.saturating_add(count) > blocks {
            return self.refuse(ErrorCode::Malformed).await;
        }
        let too_many = self.rank != 0 && request.count > MAX_QUEUED_HASH_REQUEST_COUNT;
        if too_many || !self.uploads.may_have_hashes(&self.peer, &self.share.root, blocks, request.count) {
            return self.write(frame_type::ERROR, &Error { code: ErrorCode::Busy as i32, retry_after: 0 }).await;
        }
        let Some(proof) = self.tree.build_proof(first, count) else {
            return self.refuse(ErrorCode::Malformed).await;
        };
        self.idle_since = Instant::now();
        self.write(frame_type::HASH_ANSWER, &HashAnswer { cvs: proof.cvs.concat(), proof: proof.proof.concat() })
            .await
    }

    async fn read_block(&self, block: BlockSpan) -> Option<Vec<u8>> {
        let path: PathBuf = self.share.entry.path.clone();
        let length = usize::try_from(block.length).ok()?;
        let reading = tokio::task::spawn_blocking(move || blocks::read(&path, block.offset, length));
        tokio::time::timeout(READ_WAIT, reading).await.ok()?.ok()?.ok()
    }

    async fn send_block(&mut self) -> Result<(), End> {
        let Some(block) = self.outstanding.pop_front() else {
            return Ok(());
        };
        let Some(data) = self.read_block(block).await else {
            // Moved, renamed or cut short: the share list will tell; until then nobody is offered it.
            self.uploads.shares.damaged(&self.share.root);
            return self.refuse(ErrorCode::NotFound).await;
        };
        self.uploads.limit.take(data.len()).await;
        self.write(frame_type::BLOCK, &Block { offset: block.offset, size: block.length, plain: 0 }).await?;
        match tokio::time::timeout(WRITE_WAIT, self.writer.write_bytes(&data)).await {
            Ok(Ok(())) => {}
            _ => return Err(End::Left),
        }
        self.uploads.limit.moved(data.len());
        self.sent.push(block.offset);
        self.idle_since = Instant::now();
        if self.uploads.sent(self.number, data.len()) {
            return self.take_away().await;
        }
        Ok(())
    }

    // A downloader says that a block we sent is bad: an honest node checks its own copy.
    async fn bad_block(&mut self, offset: u64) -> Result<(), End> {
        let index = block_index(offset);
        if !self.sent.contains(&offset) || !self.uploads.may_check(self.peer.id, self.share.root, offset) {
            return Ok(());
        }
        let (Some(block), Some(expected)) = (
            block_span(self.share.entry.size, index),
            usize::try_from(index).ok().and_then(|at| self.tree.block_cvs.get(at)).copied(),
        ) else {
            return Ok(());
        };
        let blocks = self.tree.block_cvs.len() as u64;
        let data = self.read_block(block).await;
        if data.is_some_and(|data| verify_block(index, blocks, &data, &expected)) {
            return Ok(());
        }
        tracing::warn!("{} is damaged: no longer shared on ed3k", self.share.entry.path.display());
        self.uploads.shares.damaged(&self.share.root);
        self.refuse(ErrorCode::NotFound).await
    }
}

/// How many slots a limit of `kibps` KiB/s gives, so that each gets a useful rate.
pub fn slots_for(kibps: u32) -> usize {
    const BLOCK_KIB: u32 = (BLOCK_SIZE / 1024) as u32;
    match kibps {
        0 => 4,
        _ => usize::try_from(kibps / BLOCK_KIB).unwrap_or(2).clamp(2, 8),
    }
}
