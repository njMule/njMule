// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shared files by their BLAKE3 root. Files are hashed one after the other in the background; roots and trees are
//! kept in `Config/ed3k/`, so that a file is hashed once.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use data_encoding::HEXLOWER;
use prost::Message;
use tokio::sync::Notify;

use crate::ed3k::lock;
use crate::ed3k::merkle::{BLOCK_SIZE, BlockTree, EMPTY_FILE_ROOT, root_from_cvs};
use crate::files::disk_load_limiter::{DiskLoadLimiter, LimitedReader, StopSignal};
use crate::persist::atomic_files;

pub const ROOTS_FILE: &str = "roots.dat";
const TREES_DIR: &str = "trees";
const TREES_IN_MEMORY: usize = 8;
const CV: usize = 32;
/// A root an unfinished hashing of this many files leaves unsaved at most.
const SAVE_EVERY: usize = 16;

/// A complete file of the engine's share list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedEntry {
    pub ed2k: [u8; 16],
    pub size: u64,
    pub name: String,
    pub path: PathBuf,
    /// When the file was last changed, as the share list keeps it.
    pub mtime: u32,
}

/// A shared file whose root is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    pub root: [u8; 32],
    pub entry: SharedEntry,
}

#[derive(Clone, PartialEq, Message)]
struct SavedRoot {
    #[prost(bytes = "vec", tag = "1")]
    ed2k: Vec<u8>,
    #[prost(uint64, tag = "2")]
    size: u64,
    #[prost(uint32, tag = "3")]
    mtime: u32,
    #[prost(bytes = "vec", tag = "4")]
    root: Vec<u8>,
}

#[derive(Clone, PartialEq, Message)]
struct SavedRoots {
    #[prost(message, repeated, tag = "1")]
    roots: Vec<SavedRoot>,
}

// A file as its root was computed: another time of change means other bytes, until hashed again.
type Key = ([u8; 16], u64, u32);

#[derive(Default)]
struct Books {
    known: HashMap<Key, [u8; 32]>,
    shared: HashMap<[u8; 32], Share>,
    waiting: VecDeque<SharedEntry>,
    // Files that could not be read, not tried again while they stay the same.
    unreadable: HashSet<Key>,
    trees: VecDeque<Arc<BlockTree>>,
    unsaved: usize,
}

/// The files we share on `ed3k`.
pub struct Shares {
    directory: PathBuf,
    books: Mutex<Books>,
    more: Notify,
    changed: Notify,
    stop: StopSignal,
}

fn key(entry: &SharedEntry) -> Key {
    (entry.ed2k, entry.size, entry.mtime)
}

impl Shares {
    /// Shares whose roots are kept in `directory`.
    pub fn open(directory: &Path) -> Self {
        let file = directory.join(ROOTS_FILE);
        let saved = atomic_files::read(&file, |data| {
            SavedRoots::decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        });
        let roots = saved.map(|saved| saved.roots).unwrap_or_default();
        let known = roots
            .into_iter()
            .filter_map(|saved| {
                let key = (saved.ed2k.try_into().ok()?, saved.size, saved.mtime);
                Some((key, saved.root.try_into().ok()?))
            })
            .collect();
        Self {
            directory: directory.to_owned(),
            books: Mutex::new(Books { known, ..Books::default() }),
            more: Notify::new(),
            changed: Notify::new(),
            stop: StopSignal::new(),
        }
    }

    /// Takes the share list as it is now: files hashed before are shared at once, the others once hashed.
    pub fn set(&self, entries: Vec<SharedEntry>) {
        let mut books = lock(&self.books);
        let before: HashSet<[u8; 32]> = books.shared.keys().copied().collect();
        books.shared.clear();
        books.waiting.clear();
        for entry in entries {
            let key = key(&entry);
            if let Some(root) = books.known.get(&key).copied() {
                books.shared.insert(root, Share { root, entry });
            } else if !books.unreadable.contains(&key) {
                books.waiting.push_back(entry);
            }
        }
        let same = before.len() == books.shared.len() && before.iter().all(|root| books.shared.contains_key(root));
        drop(books);
        self.more.notify_one();
        if !same {
            self.changed.notify_one();
        }
    }

    /// Waits for files to be added or removed.
    pub async fn changed(&self) {
        self.changed.notified().await;
    }

    pub fn get(&self, root: &[u8; 32]) -> Option<Share> {
        lock(&self.books).shared.get(root).cloned()
    }

    pub fn all(&self) -> Vec<Share> {
        lock(&self.books).shared.values().cloned().collect()
    }

    /// Files shared, and files still to be hashed.
    pub fn counts(&self) -> (usize, usize) {
        let books = lock(&self.books);
        (books.shared.len(), books.waiting.len())
    }

    /// The tree of a shared file, read from the disk when not used lately.
    pub fn tree(&self, root: &[u8; 32]) -> Option<Arc<BlockTree>> {
        let size = {
            let books = lock(&self.books);
            if let Some(tree) = books.trees.iter().find(|tree| tree.root == *root) {
                return Some(tree.clone());
            }
            books.shared.get(root)?.entry.size
        };
        let tree = Arc::new(self.read_tree(root, size)?);
        let mut books = lock(&self.books);
        books.trees.push_front(tree.clone());
        books.trees.truncate(TREES_IN_MEMORY);
        Some(tree)
    }

    /// A file whose bytes no longer give its root: it is no longer shared, and hashed again once it changes.
    pub fn damaged(&self, root: &[u8; 32]) {
        let mut books = lock(&self.books);
        if let Some(share) = books.shared.remove(root) {
            let key = key(&share.entry);
            books.known.remove(&key);
            books.unreadable.insert(key);
            books.unsaved = books.unsaved.saturating_add(1);
            drop(books);
            self.changed.notify_one();
        }
    }

    fn tree_file(&self, root: &[u8; 32]) -> PathBuf {
        self.directory.join(TREES_DIR).join(HEXLOWER.encode(root))
    }

    // A file of one block needs no tree: its root is the hash of the block.
    fn read_tree(&self, root: &[u8; 32], size: u64) -> Option<BlockTree> {
        if size == 0 {
            return Some(BlockTree { size, root: EMPTY_FILE_ROOT, block_cvs: Vec::new() });
        }
        if size <= BLOCK_SIZE as u64 {
            return Some(BlockTree { size, root: *root, block_cvs: vec![*root] });
        }
        let bytes = fs::read(self.tree_file(root)).ok()?;
        let block_cvs = bytes.as_chunks::<CV>().0.to_vec();
        (root_from_cvs(&block_cvs) == *root).then_some(BlockTree { size, root: *root, block_cvs })
    }

    fn keep_tree(&self, tree: &BlockTree) -> io::Result<()> {
        if tree.size <= BLOCK_SIZE as u64 {
            return Ok(());
        }
        let file = self.tree_file(&tree.root);
        if let Some(directory) = file.parent() {
            fs::create_dir_all(directory)?;
        }
        atomic_files::write(&file, &tree.block_cvs.concat())
    }

    /// Hashes the files that wait, one after the other, until [`Shares::stop`]; `disk_load` is the share of the disk's
    /// time hashing may take, in percent.
    pub async fn hash_waiting(self: Arc<Self>, disk_load: Arc<dyn Fn() -> u32 + Send + Sync>) {
        loop {
            let next = lock(&self.books).waiting.pop_front();
            let Some(entry) = next else {
                self.save();
                self.more.notified().await;
                continue;
            };
            let (shares, load) = (self.clone(), disk_load.clone());
            let hashed = tokio::task::spawn_blocking(move || {
                let mut limiter = DiskLoadLimiter::new(move || load(), shares.stop.clone());
                limiter.set_file(&entry.path);
                let tree = File::open(&entry.path)
                    .and_then(|file| BlockTree::from_reader(LimitedReader::new(file, &mut limiter)));
                let kept = tree.and_then(|tree| shares.keep_tree(&tree).map(|()| tree));
                (entry, kept)
            })
            .await;
            if self.stop.is_stopped() {
                return;
            }
            let Ok((entry, tree)) = hashed else {
                continue;
            };
            self.hashed(entry, tree);
        }
    }

    fn hashed(&self, entry: SharedEntry, tree: io::Result<BlockTree>) {
        let key = key(&entry);
        let mut books = lock(&self.books);
        match tree {
            Ok(tree) if tree.size == entry.size => {
                books.known.insert(key, tree.root);
                books.shared.insert(tree.root, Share { root: tree.root, entry });
                books.unsaved = books.unsaved.saturating_add(1);
            }
            other => {
                let why = other.err().map_or_else(|| "its size changed".to_owned(), |e| e.to_string());
                tracing::debug!("Cannot hash {} for ed3k: {why}", entry.path.display());
                books.unreadable.insert(key);
            }
        }
        let save = books.unsaved >= SAVE_EVERY;
        drop(books);
        if save {
            self.save();
        }
        self.changed.notify_one();
    }

    /// Keeps the roots found since the last save.
    pub fn save(&self) {
        let roots = {
            let mut books = lock(&self.books);
            if books.unsaved == 0 {
                return;
            }
            books.unsaved = 0;
            let saved = books.known.iter().map(|((ed2k, size, mtime), root)| SavedRoot {
                ed2k: ed2k.to_vec(),
                size: *size,
                mtime: *mtime,
                root: root.to_vec(),
            });
            SavedRoots { roots: saved.collect() }
        };
        let file = self.directory.join(ROOTS_FILE);
        if let Err(e) = atomic_files::write(&file, &roots.encode_to_vec()) {
            tracing::warn!("Cannot save {}: {e}", file.display());
        }
    }

    pub fn stop(&self) {
        self.stop.stop();
        self.save();
    }
}
