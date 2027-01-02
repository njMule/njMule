// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Publishes what we share on Kad: each keyword of the complete files once a day, with all its files, ourselves as a
//! source of every shared file every five hours, and our comment on a shared file once a day and whenever it changes.
//! Only a node that is ready and reachable publishes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use indexmap::IndexMap;

use crate::api::file_comment::FileComment;
use crate::api::search_result::Media;
use crate::files::file_types;
use crate::kad::keywords;
use crate::kad::uint128::UInt128;
use crate::protocol::kad::kad_messages::Entry;
use crate::protocol::tag::{Tag, TagName, file_tag, media_tags};

pub const KEYWORD_EVERY: Duration = Duration::from_secs(24 * 3600);
pub const SOURCE_EVERY: Duration = Duration::from_secs(5 * 3600);
pub const NOTE_EVERY: Duration = Duration::from_secs(24 * 3600);
/// Files published under one keyword a day at most.
pub const FILES_PER_KEYWORD: usize = 150;

const START_EVERY: Duration = Duration::from_secs(2);
const MAX_KEYWORD_PUBLISHES: usize = 3;
const MAX_SOURCE_PUBLISHES: usize = 4;
const MAX_NOTE_PUBLISHES: usize = 1;

/// Looks up our local comment on a file hash.
pub type CommentLookup<'a> = &'a dyn Fn(&[u8; 16]) -> Option<FileComment>;

/// A file we share; `complete` is false for the checked parts of a download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shared {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub complete: bool,
    pub media: Media,
}

/// What publishing needs of the node.
pub trait Node {
    fn is_ready(&self) -> bool;

    fn is_connected(&self) -> bool;

    fn is_firewalled(&self) -> bool;

    /// Whether other clients can reach us: directly, through a buddy or by a direct callback.
    fn is_reachable(&self) -> bool {
        !self.is_firewalled()
    }

    /// The address of the buddy that relays callbacks to us, 0 without one.
    fn buddy_ip(&self) -> u32 {
        0
    }

    fn running_keyword_publishes(&self) -> usize;

    fn running_source_publishes(&self) -> usize;

    fn running_note_publishes(&self) -> usize;

    /// Starts publishing the first of `files` under `word`, and tells how many; none when it cannot now.
    fn publish_keyword(&mut self, word: &str, files: &[Entry]) -> usize;

    /// Starts publishing us as a source of a file; false when it cannot now.
    fn publish_source(&mut self, hash: [u8; 16], size: u64) -> bool;

    /// Starts publishing our comment on a file, which the node reads again for each node it goes to: taken away, the
    /// publish ends. False when it cannot start now.
    fn publish_note(&mut self, hash: [u8; 16], name: &str, size: u64) -> bool;
}

/// Caches the shared-files snapshot passed to [`KadPublisher::tick_snapshot`], rebuilding it only when complete shared
/// files were invalidated or the set of verifiable partial downloads changed.
#[derive(Debug, Default)]
pub struct SharedCache {
    snapshot: Option<Arc<[Shared]>>,
    partials: Vec<[u8; 16]>,
    dirty: bool,
}

impl SharedCache {
    pub fn new() -> Self {
        Self { snapshot: None, partials: Vec::new(), dirty: true }
    }

    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    pub fn snapshot(&mut self, complete: impl FnOnce() -> Vec<Shared>, partials: Vec<Shared>) -> Arc<[Shared]> {
        let partial_hashes: Vec<[u8; 16]> = partials.iter().map(|file| file.hash).collect();
        if !self.dirty
            && partial_hashes == self.partials
            && let Some(snapshot) = &self.snapshot
        {
            return Arc::clone(snapshot);
        }
        let mut shared = complete();
        shared.extend(partials);
        let snapshot: Arc<[Shared]> = Arc::from(shared);
        self.snapshot = Some(Arc::clone(&snapshot));
        self.partials = partial_hashes;
        self.dirty = false;
        snapshot
    }
}

#[derive(Debug)]
struct KeywordCache {
    snapshot: Arc<[Shared]>,
    by_keyword: IndexMap<String, Vec<usize>>,
    next_ready: Option<Instant>,
}

/// How far the files of each keyword are published. A keyword has its share of them published a day, in as many
/// publishes as the nodes need to take them.
#[derive(Debug, Default)]
struct KeywordRounds {
    // When the last whole share began to go out.
    done: HashMap<String, Instant>,
    // The file each keyword starts with at its next publish.
    start: HashMap<String, usize>,
    // Of the shares partly out: when they began to go out, and the files left.
    open: HashMap<String, (Instant, usize)>,
}

impl KeywordRounds {
    /// When `word` is due again; none when it is now.
    fn rests_until(&self, word: &str, now: Instant) -> Option<Instant> {
        self.done.get(word)?.checked_add(KEYWORD_EVERY).filter(|ready| now < *ready)
    }

    /// The first of the `files` files of `word` to publish now, and how many.
    fn next(&self, word: &str, files: usize) -> (usize, usize) {
        let start = self.start.get(word).copied().unwrap_or(0).checked_rem(files).unwrap_or(0);
        let left = self.open.get(word).map_or(FILES_PER_KEYWORD, |(_, left)| *left);
        (start, files.min(left))
    }

    /// The node took `taken` of the files [`Self::next`] gave. Nodes forget a file a day after they got it: the day is
    /// counted from the first publish of the share.
    fn published(&mut self, word: &str, files: usize, taken: usize, now: Instant) {
        if taken == 0 {
            return;
        }
        let (start, offered) = self.next(word, files);
        self.start.insert(word.to_owned(), start.saturating_add(taken).checked_rem(files).unwrap_or(0));
        let since = self.open.remove(word).map_or(now, |(since, _)| since);
        let left = offered.saturating_sub(taken);
        if left == 0 {
            self.done.insert(word.to_owned(), since);
        } else {
            self.open.insert(word.to_owned(), (since, left));
        }
    }
}

#[derive(Debug, Default)]
pub struct KadPublisher {
    keyword_rounds: KeywordRounds,
    source_done: HashMap<[u8; 16], Instant>,
    // Our comment on a file as last published, and when.
    note_done: HashMap<[u8; 16], (FileComment, Instant)>,
    next_keyword: Option<Instant>,
    next_source: Option<Instant>,
    next_note: Option<Instant>,
    last_buddy: u32,
    // What each kind tried last: the next try starts after it.
    last_keyword: Option<String>,
    last_source: Option<[u8; 16]>,
    last_note: Option<[u8; 16]>,
    // Cached keyword index and earliest re-publish times for the current shared-files snapshot.
    keyword_cache: Option<KeywordCache>,
    source_ready: Option<(Arc<[Shared]>, Instant)>,
}

impl KadPublisher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether any publish step may run at `now`; callers can skip preparing snapshots when false.
    pub fn is_due(&self, node: &dyn Node, now: Instant) -> bool {
        if !node.is_ready() || !node.is_connected() || !node.is_reachable() {
            return false;
        }
        if node.buddy_ip() != self.last_buddy {
            return true;
        }
        (is_due(self.next_keyword, now) && node.running_keyword_publishes() < MAX_KEYWORD_PUBLISHES)
            || (is_due(self.next_source, now) && node.running_source_publishes() < MAX_SOURCE_PUBLISHES)
            || (is_due(self.next_note, now) && node.running_note_publishes() < MAX_NOTE_PUBLISHES)
    }

    /// Runs every second: starts at most one keyword, one source and one note publish every two seconds, of the
    /// `shared` files with our `comments` on them. A new buddy has every source published again at once: the old ones
    /// point to the buddy we left.
    pub fn tick(&mut self, node: &mut dyn Node, shared: &[Shared], comments: CommentLookup<'_>, now: Instant) {
        if !node.is_ready() || !node.is_connected() || !node.is_reachable() {
            return;
        }
        self.check_buddy(node);
        let next = now.checked_add(START_EVERY);
        if is_due(self.next_keyword, now) && node.running_keyword_publishes() < MAX_KEYWORD_PUBLISHES {
            self.next_keyword = next;
            self.publish_one_keyword(node, shared, now);
        }
        if is_due(self.next_source, now) && node.running_source_publishes() < MAX_SOURCE_PUBLISHES {
            self.next_source = next;
            self.publish_one_source(node, shared, now);
        }
        if is_due(self.next_note, now) && node.running_note_publishes() < MAX_NOTE_PUBLISHES {
            self.next_note = next;
            self.publish_one_note(node, shared, comments, now);
        }
    }

    /// As [`Self::tick`], reusing a cached keyword index across ticks while `shared` points to the same snapshot;
    /// pass `None` for `comments` when no file has a local comment.
    pub fn tick_snapshot(
        &mut self,
        node: &mut dyn Node,
        shared: &Arc<[Shared]>,
        comments: Option<CommentLookup<'_>>,
        now: Instant,
    ) {
        if !node.is_ready() || !node.is_connected() || !node.is_reachable() {
            return;
        }
        self.check_buddy(node);
        let next = now.checked_add(START_EVERY);
        if is_due(self.next_keyword, now) && node.running_keyword_publishes() < MAX_KEYWORD_PUBLISHES {
            self.next_keyword = next;
            self.publish_one_keyword_cached(node, shared, now);
        }
        if is_due(self.next_source, now) && node.running_source_publishes() < MAX_SOURCE_PUBLISHES {
            self.next_source = next;
            self.publish_one_source_cached(node, shared, now);
        }
        if is_due(self.next_note, now) && node.running_note_publishes() < MAX_NOTE_PUBLISHES {
            self.next_note = next;
            match comments {
                Some(comments) => self.publish_one_note(node, shared, comments, now),
                None => self.note_done.clear(),
            }
        }
    }

    fn check_buddy(&mut self, node: &dyn Node) {
        let buddy = node.buddy_ip();
        if buddy != self.last_buddy {
            self.last_buddy = buddy;
            if buddy != 0 {
                self.source_done.clear();
                self.source_ready = None;
            }
        }
    }

    fn publish_one_keyword_cached(&mut self, node: &mut dyn Node, shared: &Arc<[Shared]>, now: Instant) {
        let valid = self.keyword_cache.as_ref().is_some_and(|cache| Arc::ptr_eq(&cache.snapshot, shared));
        if !valid {
            let mut by_keyword: IndexMap<String, Vec<usize>> = IndexMap::new();
            for (index, file) in shared.iter().enumerate() {
                if !file.complete {
                    continue;
                }
                for word in keywords::of(&file.name) {
                    by_keyword.entry(word).or_default().push(index);
                }
            }
            self.keyword_cache = Some(KeywordCache { snapshot: Arc::clone(shared), by_keyword, next_ready: None });
        }
        let Some(cache) = self.keyword_cache.as_mut() else {
            return;
        };
        if cache.next_ready.is_some_and(|ready| now < ready) {
            return;
        }
        let total = cache.by_keyword.len();
        if total == 0 {
            return;
        }
        let start_at = self
            .last_keyword
            .as_ref()
            .and_then(|last| cache.by_keyword.get_index_of(last))
            .map_or(0, |last| last.saturating_add(1).checked_rem(total).unwrap_or(0));
        let mut earliest: Option<Instant> = None;
        for step in 0..total {
            let at = start_at.saturating_add(step).checked_rem(total).unwrap_or(0);
            let Some((word, indices)) = cache.by_keyword.get_index(at) else {
                continue;
            };
            if let Some(ready) = self.keyword_rounds.rests_until(word, now) {
                earliest = Some(earliest.map_or(ready, |best| best.min(ready)));
                continue;
            }
            self.last_keyword = Some(word.clone());
            if indices.is_empty() {
                return;
            }
            let (start, count) = self.keyword_rounds.next(word, indices.len());
            let entries: Vec<Entry> = indices
                .iter()
                .cycle()
                .skip(start)
                .take(count)
                .filter_map(|&index| shared.get(index))
                .map(|file| Entry { id: UInt128::from_big_endian(file.hash), tags: tags(file) })
                .collect();
            let taken = node.publish_keyword(word, &entries);
            self.keyword_rounds.published(word, indices.len(), taken, now);
            cache.next_ready = None;
            return;
        }
        cache.next_ready = earliest;
    }

    fn publish_one_source_cached(&mut self, node: &mut dyn Node, shared: &Arc<[Shared]>, now: Instant) {
        if self.source_ready.as_ref().is_some_and(|(snap, ready)| Arc::ptr_eq(snap, shared) && now < *ready) {
            return;
        }
        let total = shared.len();
        if total == 0 {
            return;
        }
        let start_at = self
            .last_source
            .and_then(|last| shared.iter().position(|file| file.hash == last))
            .map_or(0, |last| last.saturating_add(1).checked_rem(total).unwrap_or(0));
        let mut earliest: Option<Instant> = None;
        for step in 0..total {
            let at = start_at.saturating_add(step).checked_rem(total).unwrap_or(0);
            let Some(file) = shared.get(at) else {
                continue;
            };
            if let Some(done) = self.source_done.get(&file.hash)
                && now.saturating_duration_since(*done) < SOURCE_EVERY
            {
                if let Some(ready) = done.checked_add(SOURCE_EVERY) {
                    earliest = Some(earliest.map_or(ready, |best| best.min(ready)));
                }
                continue;
            }
            self.last_source = Some(file.hash);
            if node.publish_source(file.hash, file.size) {
                self.source_done.insert(file.hash, now);
            }
            self.source_ready = None;
            return;
        }
        if let Some(ready) = earliest {
            self.source_ready = Some((Arc::clone(shared), ready));
        }
    }

    // A keyword with more files than go out at once publishes the next ones each time, round the list.
    fn publish_one_keyword(&mut self, node: &mut dyn Node, shared: &[Shared], now: Instant) {
        let mut by_keyword: IndexMap<String, Vec<&Shared>> = IndexMap::new();
        for file in shared.iter().filter(|file| file.complete) {
            for word in keywords::of(&file.name) {
                by_keyword.entry(word).or_default().push(file);
            }
        }
        let words: Vec<&String> = by_keyword.keys().collect();
        let last = self.last_keyword.as_ref().and_then(|last| words.iter().position(|word| *word == last));
        for word in turned(&words, last) {
            if self.keyword_rounds.rests_until(word, now).is_some() {
                continue;
            }
            self.last_keyword = Some((*word).clone());
            let Some(all) = by_keyword.get(*word).filter(|all| !all.is_empty()) else {
                return;
            };
            let (start, count) = self.keyword_rounds.next(word, all.len());
            let entries: Vec<Entry> = all
                .iter()
                .cycle()
                .skip(start)
                .take(count)
                .map(|file| Entry { id: UInt128::from_big_endian(file.hash), tags: tags(file) })
                .collect();
            let taken = node.publish_keyword(word, &entries);
            self.keyword_rounds.published(word, all.len(), taken, now);
            return;
        }
    }

    fn publish_one_source(&mut self, node: &mut dyn Node, shared: &[Shared], now: Instant) {
        let last = self.last_source.and_then(|last| shared.iter().position(|file| file.hash == last));
        let files: Vec<&Shared> = shared.iter().collect();
        for file in turned(&files, last) {
            if self.source_done.get(&file.hash).is_some_and(|done| now.saturating_duration_since(*done) < SOURCE_EVERY)
            {
                continue;
            }
            self.last_source = Some(file.hash);
            if node.publish_source(file.hash, file.size) {
                self.source_done.insert(file.hash, now);
            }
            return;
        }
    }

    // A changed comment is due at once; one taken away is published no more, and at once if it comes back.
    fn publish_one_note(
        &mut self,
        node: &mut dyn Node,
        shared: &[Shared],
        comments: &dyn Fn(&[u8; 16]) -> Option<FileComment>,
        now: Instant,
    ) {
        let last = self.last_note.and_then(|last| shared.iter().position(|file| file.hash == last));
        let files: Vec<&Shared> = shared.iter().collect();
        let mut commented = HashSet::new();
        let mut due: Option<(&Shared, FileComment)> = None;
        for file in turned(&files, last) {
            let Some(comment) = comments(&file.hash).filter(|comment| !comment.is_empty()) else {
                continue;
            };
            commented.insert(file.hash);
            let done = self.note_done.get(&file.hash);
            let stale = done.is_none_or(|(published, at)| {
                *published != comment || now.saturating_duration_since(*at) >= NOTE_EVERY
            });
            if due.is_none() && stale {
                due = Some((file, comment));
            }
        }
        self.note_done.retain(|hash, _| commented.contains(hash));
        let Some((file, comment)) = due else {
            return;
        };
        self.last_note = Some(file.hash);
        if node.publish_note(file.hash, &file.name, file.size) {
            self.note_done.insert(file.hash, (comment, now));
        }
    }
}

fn is_due(next: Option<Instant>, now: Instant) -> bool {
    next.is_none_or(|next| now >= next)
}

// The words of keywords, or the shared files, starting after the one tried last: one that cannot be published now does
// not hold back the others, and is tried again at its next turn.
fn turned<T>(items: &[T], last: Option<usize>) -> impl Iterator<Item = &T> {
    let after = last.map_or(0, |last| last.saturating_add(1)).min(items.len());
    let (head, tail) = items.split_at(after);
    tail.iter().chain(head.iter())
}

fn tags(file: &Shared) -> Vec<Tag> {
    let mut tags = vec![
        Tag::String { name: TagName::id(file_tag::FILENAME), value: file.name.clone() },
        Tag::Int { name: TagName::id(file_tag::FILESIZE), value: file.size },
        Tag::Int { name: TagName::id(file_tag::SOURCES), value: 1 },
    ];
    if let Some(file_type) = file_types::of(&file.name) {
        tags.push(Tag::String { name: TagName::id(file_tag::FILETYPE), value: file_type.to_owned() });
    }
    tags.extend(media_tags::of(&file.media));
    tags
}
