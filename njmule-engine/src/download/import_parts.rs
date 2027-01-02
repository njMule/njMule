// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Non-blocking per-part MD4 verification and import from an existing local file into an
//! incomplete download's `PartFile`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::files::hash::ed2k;

/// Snapshot of an incomplete download needed to verify and import missing parts off-thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPartsTarget {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub part_hashes: Vec<[u8; 16]>,
    pub missing_parts: Vec<usize>,
}

impl ImportPartsTarget {
    /// Expected MD4 digest for `part`, if known.
    pub fn expected_part_hash(&self, part: usize) -> Option<[u8; 16]> {
        if self.size <= ed2k::PARTSIZE && part == 0 && self.part_hashes.is_empty() {
            return Some(self.hash);
        }
        self.part_hashes.get(part).copied()
    }

    /// Byte range `(offset, len)` of `part` within the file, or `None` if out of bounds.
    pub fn part_span(&self, part: usize) -> Option<(u64, usize)> {
        let start = u64::try_from(part).ok()?.checked_mul(ed2k::PARTSIZE)?;
        if start >= self.size {
            return None;
        }
        let len = self.size.saturating_sub(start).min(ed2k::PARTSIZE);
        let len_usize = usize::try_from(len).ok()?;
        Some((start, len_usize))
    }
}

/// One verified part ready to be written into the download's `PartFileStorage`.
#[derive(Debug, Clone)]
pub struct VerifiedPart {
    pub part: usize,
    pub offset: u64,
    pub data: Vec<u8>,
}

/// Progress snapshot emitted while scanning parts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportProgress {
    pub scanned_parts: usize,
    pub total_parts: usize,
    pub imported_parts: usize,
    pub imported_bytes: u64,
}

/// Summary returned when `scan_matching_parts` completes or is cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPartsReport {
    pub source_path: PathBuf,
    pub total_parts: usize,
    pub scanned_parts: usize,
    pub imported_parts: usize,
    pub imported_bytes: u64,
    pub skipped_parts: usize,
    pub cancelled: bool,
    /// Full part hash set derived when the source file's eD2K root matched a download that had no hash set yet.
    pub discovered_hash_set: Option<Vec<[u8; 16]>>,
}

/// What became of a part offered to a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartTaken {
    Written,
    /// The download got it meanwhile.
    AlreadyThere,
    /// The download takes no more parts.
    Refused,
}

/// Reads `source_path` part-by-part, verifies each missing part of `target` with MD4, and invokes
/// `on_match` for every verified part, until one is refused. Safe to run on a blocking worker thread; honours `cancel`.
pub fn scan_matching_parts(
    source_path: &Path,
    target: &ImportPartsTarget,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(ImportProgress),
    mut on_match: impl FnMut(VerifiedPart) -> PartTaken,
) -> Result<ImportPartsReport, String> {
    let mut file = File::open(source_path).map_err(|e| format!("cannot open source file: {e}"))?;
    let source_len = file.metadata().map_err(|e| format!("cannot stat source file: {e}"))?.len();
    if source_len == 0 {
        return Err("source file is empty".to_owned());
    }

    // If a multi-part download has no part hash set yet, check whether the source file is an exact
    // whole-file copy (same size and matching eD2K root hash) to recover its part hash set first.
    let mut working = target.clone();
    let mut discovered_hash_set: Option<Vec<[u8; 16]>> = None;
    if working.size > ed2k::PARTSIZE && working.part_hashes.is_empty() {
        if source_len == working.size {
            let hashes = hash_file_parts(&mut file, source_len, cancel)?;
            if cancel.load(Ordering::Relaxed) {
                return Ok(cancelled_report(source_path, working.missing_parts.len()));
            }
            if ed2k::file_hash(&hashes) == Ok(working.hash) {
                working.part_hashes = hashes.clone();
                discovered_hash_set = Some(hashes);
            } else {
                return Err("download has no part hash set yet and source file root hash does not match".to_owned());
            }
        } else {
            return Err("download has no part hash set yet; wait for a source or pick a same-size copy".to_owned());
        }
    }

    let total_parts = working.missing_parts.len();
    let mut scanned_parts = 0usize;
    let mut imported_parts = 0usize;
    let mut imported_bytes = 0u64;
    let mut skipped_parts = 0usize;
    let mut cancelled = false;

    for &part in &working.missing_parts {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        scanned_parts = scanned_parts.saturating_add(1);
        let Some(expected) = working.expected_part_hash(part) else {
            skipped_parts = skipped_parts.saturating_add(1);
            continue;
        };
        let Some((offset, len)) = working.part_span(part) else {
            skipped_parts = skipped_parts.saturating_add(1);
            continue;
        };
        if offset.saturating_add(len as u64) > source_len {
            skipped_parts = skipped_parts.saturating_add(1);
            on_progress(ImportProgress { scanned_parts, total_parts, imported_parts, imported_bytes });
            continue;
        }
        file.seek(SeekFrom::Start(offset)).map_err(|e| format!("seek failed at {offset}: {e}"))?;
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf).map_err(|e| format!("read failed for part {part}: {e}"))?;
        let actual = ed2k::md4(&buf);
        if actual == expected {
            match on_match(VerifiedPart { part, offset, data: buf }) {
                PartTaken::Written => {
                    imported_parts = imported_parts.saturating_add(1);
                    imported_bytes = imported_bytes.saturating_add(len as u64);
                }
                PartTaken::AlreadyThere => skipped_parts = skipped_parts.saturating_add(1),
                PartTaken::Refused => return Err("the download takes no more parts".to_owned()),
            }
        } else {
            skipped_parts = skipped_parts.saturating_add(1);
        }
        on_progress(ImportProgress { scanned_parts, total_parts, imported_parts, imported_bytes });
    }

    Ok(ImportPartsReport {
        source_path: source_path.to_path_buf(),
        total_parts,
        scanned_parts,
        imported_parts,
        imported_bytes,
        skipped_parts,
        cancelled,
        discovered_hash_set,
    })
}

/// Computes the eD2K per-part MD4 hashes of `file` (honouring `cancel`).
pub fn hash_file_parts(file: &mut File, size: u64, cancel: &AtomicBool) -> Result<Vec<[u8; 16]>, String> {
    file.seek(SeekFrom::Start(0)).map_err(|e| format!("seek failed: {e}"))?;
    let mut hashes = Vec::new();
    let mut remaining = size;
    let mut part_buf = Vec::new();
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let part_len = usize::try_from(remaining.min(ed2k::PARTSIZE)).unwrap_or(0);
        part_buf.resize(part_len, 0);
        let mut filled = 0usize;
        while filled < part_len {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Vec::new());
            }
            let step = (part_len.saturating_sub(filled)).min(256 * 1024);
            let Some(slice) = part_buf.get_mut(filled..filled.saturating_add(step)) else {
                break;
            };
            file.read_exact(slice).map_err(|e| format!("read failed while hashing: {e}"))?;
            filled = filled.saturating_add(step);
        }
        hashes.push(ed2k::md4(&part_buf));
        remaining = remaining.saturating_sub(part_len as u64);
    }
    if size > 0 && size.checked_rem(ed2k::PARTSIZE) == Some(0) {
        // Standard eD2K trailing empty-part MD4 hash for exact multiples of PARTSIZE.
        hashes.push(ed2k::EMPTY_PART_HASH);
    }
    Ok(hashes)
}

fn cancelled_report(source_path: &Path, total_parts: usize) -> ImportPartsReport {
    ImportPartsReport {
        source_path: source_path.to_path_buf(),
        total_parts,
        scanned_parts: 0,
        imported_parts: 0,
        imported_bytes: 0,
        skipped_parts: 0,
        cancelled: true,
        discovered_hash_set: None,
    }
}
