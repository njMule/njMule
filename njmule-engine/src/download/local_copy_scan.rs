// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Local copy scanner (`LocalCopyScan`): walks user-selected folders with `walkdir`, filters
//! candidates strictly by file size first (zero file opens for non-matching sizes), then hashes
//! only same-size candidates with MD4 to recover missing parts for incomplete downloads.

use std::collections::HashMap;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use walkdir::WalkDir;

use crate::download::import_parts::{self, ImportPartsTarget};
use crate::files::hash::ed2k;

/// One local file matching an incomplete download (either full eD2K root hash or verified parts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCopyMatch {
    pub download_hash: [u8; 16],
    pub source_path: PathBuf,
    pub discovered_hash_set: Option<Vec<[u8; 16]>>,
    pub full_match: bool,
}

/// Progress counters updated during a `LocalCopyScan`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub scanned_files: usize,
    pub candidate_files: usize,
    pub matched_files: usize,
}

/// Summary of a folder scan before/after part import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalScanResult {
    pub scanned_files: usize,
    pub candidate_files: usize,
    pub matches: Vec<LocalCopyMatch>,
    pub cancelled: bool,
}

/// Walks `folders` using a size-first index over `targets`, hashing only files whose exact size
/// matches at least one incomplete download.
pub fn scan_folders(
    folders: &[PathBuf],
    targets: &[ImportPartsTarget],
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(ScanProgress),
) -> LocalScanResult {
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, target) in targets.iter().enumerate() {
        if !target.missing_parts.is_empty() && target.size > 0 {
            by_size.entry(target.size).or_default().push(idx);
        }
    }
    if by_size.is_empty() {
        return LocalScanResult { scanned_files: 0, candidate_files: 0, matches: Vec::new(), cancelled: false };
    }

    let mut scanned_files = 0usize;
    let mut candidate_files = 0usize;
    let mut matches: Vec<LocalCopyMatch> = Vec::new();
    let mut cancelled = false;

    for root in folders {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        for entry in WalkDir::new(root).follow_links(false).into_iter().filter_map(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            scanned_files = scanned_files.saturating_add(1);
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let len = meta.len();
            let Some(target_indices) = by_size.get(&len) else {
                continue;
            };
            candidate_files = candidate_files.saturating_add(1);
            on_progress(ScanProgress { scanned_files, candidate_files, matched_files: matches.len() });

            let Ok(mut file) = File::open(entry.path()) else {
                continue;
            };
            let Ok(part_hashes) = import_parts::hash_file_parts(&mut file, len, cancel) else {
                continue;
            };
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let root_hash = ed2k::file_hash(&part_hashes);

            for &t_idx in target_indices {
                let Some(target) = targets.get(t_idx) else {
                    continue;
                };
                if root_hash == Ok(target.hash) {
                    let discovered = if target.size > ed2k::PARTSIZE && target.part_hashes.is_empty() {
                        Some(part_hashes.clone())
                    } else {
                        None
                    };
                    matches.push(LocalCopyMatch {
                        download_hash: target.hash,
                        source_path: entry.path().to_path_buf(),
                        discovered_hash_set: discovered,
                        full_match: true,
                    });
                } else if !target.part_hashes.is_empty()
                    && target.missing_parts.iter().any(|&p| {
                        target.part_hashes.get(p).is_some() && target.part_hashes.get(p) == part_hashes.get(p)
                    })
                {
                    matches.push(LocalCopyMatch {
                        download_hash: target.hash,
                        source_path: entry.path().to_path_buf(),
                        discovered_hash_set: None,
                        full_match: false,
                    });
                }
            }
            on_progress(ScanProgress { scanned_files, candidate_files, matched_files: matches.len() });
        }
        if cancelled {
            break;
        }
    }

    LocalScanResult { scanned_files, candidate_files, matches, cancelled }
}
