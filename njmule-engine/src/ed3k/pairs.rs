// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which BLAKE3 root an eD2K file has (`Protocol.md` §14.4). Others claim it; it is trusted once the same bytes passed
//! under both hashes, and false once a whole part passes under one and fails under the other.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use prost::Message;

use crate::ed3k::lock;
use crate::persist::atomic_files;

pub const PAIRS_FILE: &str = "pairs.dat";
/// Roots tried for one file at most.
const MAX_CLAIMS: usize = 3;

/// What is known of a claimed pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, prost::Enumeration)]
#[repr(i32)]
pub enum Trust {
    Claimed = 0,
    Trusted = 1,
    False = 2,
}

#[derive(Clone, PartialEq, Message)]
struct SavedPair {
    #[prost(bytes = "vec", tag = "1")]
    ed2k: Vec<u8>,
    #[prost(uint64, tag = "2")]
    size: u64,
    #[prost(bytes = "vec", tag = "3")]
    root: Vec<u8>,
    #[prost(enumeration = "Trust", tag = "4")]
    trust: i32,
}

#[derive(Clone, PartialEq, Message)]
struct SavedPairs {
    #[prost(message, repeated, tag = "1")]
    pairs: Vec<SavedPair>,
}

type File = ([u8; 16], u64);
// The roots claimed for a file, in the order they were named.
type Claims = Vec<([u8; 32], Trust)>;

/// The pairs claimed, trusted and refused, kept over a restart.
pub struct Pairs {
    path: PathBuf,
    known: Mutex<HashMap<File, Claims>>,
}

impl Pairs {
    pub fn open(directory: &Path) -> Self {
        let path = directory.join(PAIRS_FILE);
        let saved = atomic_files::read(&path, |data| {
            SavedPairs::decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        });
        let mut known: HashMap<File, Claims> = HashMap::new();
        for pair in saved.map(|saved| saved.pairs).unwrap_or_default() {
            let trust = pair.trust();
            if let (Ok(ed2k), Ok(root)) = (pair.ed2k.try_into(), pair.root.try_into()) {
                known.entry((ed2k, pair.size)).or_default().push((root, trust));
            }
        }
        Self { path, known: Mutex::new(known) }
    }

    /// Somebody says that the file has this root.
    pub fn claim(&self, ed2k: [u8; 16], size: u64, root: [u8; 32]) {
        let mut known = lock(&self.known);
        let claims = known.entry((ed2k, size)).or_default();
        let open = claims.iter().filter(|(_, trust)| *trust != Trust::False).count();
        if open < MAX_CLAIMS && !claims.iter().any(|(other, _)| *other == root) {
            claims.push((root, Trust::Claimed));
        }
    }

    /// The root to use for a file: the trusted one, else the first claimed that is not false.
    pub fn root(&self, ed2k: [u8; 16], size: u64) -> Option<([u8; 32], Trust)> {
        let known = lock(&self.known);
        let claims = known.get(&(ed2k, size))?;
        let with = |wanted| claims.iter().find(|(_, trust)| *trust == wanted).copied();
        with(Trust::Trusted).or_else(|| with(Trust::Claimed))
    }

    /// The bytes settled the claim. A pair once false stays so.
    pub fn settle(&self, ed2k: [u8; 16], size: u64, root: [u8; 32], trust: Trust) {
        {
            let mut known = lock(&self.known);
            let claims = known.entry((ed2k, size)).or_default();
            match claims.iter_mut().find(|(other, _)| *other == root) {
                Some((_, known)) if *known == Trust::False || *known == trust => return,
                Some((_, known)) => *known = trust,
                None => claims.push((root, trust)),
            }
        }
        self.save();
    }

    /// Keeps what the bytes settled; mere claims are made again.
    fn save(&self) {
        let pairs = {
            let known = lock(&self.known);
            let settled = known.iter().flat_map(|((ed2k, size), claims)| {
                claims.iter().filter(|(_, trust)| *trust != Trust::Claimed).map(|(root, trust)| SavedPair {
                    ed2k: ed2k.to_vec(),
                    size: *size,
                    root: root.to_vec(),
                    trust: *trust as i32,
                })
            });
            SavedPairs { pairs: settled.collect() }
        };
        if let Err(e) = atomic_files::write(&self.path, &pairs.encode_to_vec()) {
            tracing::warn!("Cannot save {}: {e}", self.path.display());
        }
    }
}
