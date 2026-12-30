// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! BLAKE3 256 KiB block Merkle tree, per-block verification, and range proof generation/verification
//! (`Protocol.md` §7.1, §7.2, §12.4).
//!
//! Every file is identified by its standard unkeyed BLAKE3 root (`b3sum` compatible). Files are verified in 256 KiB
//! blocks (256 × 1 KiB BLAKE3 chunks) and tracked in 4 MiB pieces (16 blocks).

use std::io::{self, Read};

use blake3::hazmat::{HasherExt, Mode, merge_subtrees_non_root, merge_subtrees_root};

/// BLAKE3 chunk size (1 KiB).
pub const CHUNK_SIZE: u64 = 1024;
/// Verification and hash-exchange block size (256 KiB = 256 chunks).
pub const BLOCK_SIZE: usize = 256 * 1024;
/// Availability bitmap piece size (4 MiB = 16 blocks).
pub const PIECE_SIZE: usize = 16 * BLOCK_SIZE;
/// Number of 1 KiB BLAKE3 chunks per 256 KiB block.
pub const CHUNKS_PER_BLOCK: u64 = 256;
/// Maximum block chaining values requested in a single `HashRequest` (§12.4).
pub const MAX_HASH_REQUEST_COUNT: u32 = 32_000;
/// Maximum block chaining values requested while queued (§12.4).
pub const MAX_QUEUED_HASH_REQUEST_COUNT: u32 = 1_024;

/// Root hash of a zero-byte file: `BLAKE3("")`.
pub const EMPTY_FILE_ROOT: [u8; 32] = [
    0xAF, 0x13, 0x49, 0xB9, 0xF5, 0xF9, 0xA1, 0xA6, 0xA0, 0x40, 0x4D, 0xEA, 0x36, 0xDC, 0xC9, 0x49, 0x9B, 0xCB, 0x25,
    0xC9, 0xAD, 0xC1, 0x12, 0xB7, 0xCC, 0x9A, 0x93, 0xCA, 0xE4, 0x1F, 0x32, 0x62,
];

/// Number of 256 KiB blocks in a file of `size` bytes (0 for an empty file).
pub fn block_count(size: u64) -> u64 {
    size.div_ceil(BLOCK_SIZE as u64)
}

/// Number of 4 MiB pieces in a file of `size` bytes (0 for an empty file).
pub fn piece_count(size: u64) -> u64 {
    size.div_ceil(PIECE_SIZE as u64)
}

/// Computes the 32-byte non-root BLAKE3 chaining value of block `block_index` (starting at byte offset
/// `block_index * 256 KiB`) for multi-block files (`total_blocks > 1`).
pub fn block_chaining_value(block_index: u64, data: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    let offset = block_index.saturating_mul(BLOCK_SIZE as u64);
    hasher.set_input_offset(offset);
    hasher.update(data);
    hasher.finalize_non_root()
}

/// Verifies a single 256 KiB (or final shorter) block `data` at `block_index` against its expected 32-byte value:
/// - For a 1-block file (`total_blocks == 1`, `block_index == 0`), compares `BLAKE3(data)` against `expected` (root).
/// - For a multi-block file (`total_blocks > 1`), compares the block's non-root chaining value at offset
///   `block_index * 256 KiB` against `expected`.
pub fn verify_block(block_index: u64, total_blocks: u64, data: &[u8], expected: &[u8; 32]) -> bool {
    if total_blocks == 0 || block_index >= total_blocks || data.is_empty() || data.len() > BLOCK_SIZE {
        return false;
    }
    if total_blocks == 1 {
        *blake3::hash(data).as_bytes() == *expected
    } else {
        block_chaining_value(block_index, data) == *expected
    }
}

/// Verified range proof returned by [`BlockTree::build_proof`] (`HashAnswer` §12.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeProof {
    pub cvs: Vec<[u8; 32]>,
    pub proof: Vec<[u8; 32]>,
}

/// Complete BLAKE3 block tree for a file: root hash, byte length, and level-0 256 KiB block chaining values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockTree {
    pub size: u64,
    pub root: [u8; 32],
    /// Empty for 0-byte files; for 1-block files holds the single root hash; for multi-block files holds each
    /// block's non-root 32-byte chaining value.
    pub block_cvs: Vec<[u8; 32]>,
}

impl BlockTree {
    /// Builds the block tree from an in-memory byte slice.
    pub fn from_bytes(data: &[u8]) -> Self {
        let size = data.len() as u64;
        if data.is_empty() {
            return Self { size: 0, root: EMPTY_FILE_ROOT, block_cvs: Vec::new() };
        }
        if data.len() <= BLOCK_SIZE {
            let root = *blake3::hash(data).as_bytes();
            return Self { size, root, block_cvs: vec![root] };
        }
        let mut block_cvs = Vec::with_capacity(data.len().div_ceil(BLOCK_SIZE));
        for (idx, chunk) in data.chunks(BLOCK_SIZE).enumerate() {
            block_cvs.push(block_chaining_value(idx as u64, chunk));
        }
        let root = root_from_cvs(&block_cvs);
        Self { size, root, block_cvs }
    }

    /// Builds the block tree by streaming from `reader` in 256 KiB blocks.
    pub fn from_reader(mut reader: impl Read) -> io::Result<Self> {
        let mut size = 0u64;
        let mut block_cvs: Vec<[u8; 32]> = Vec::new();
        let mut first_block: Option<Vec<u8>> = None;
        let mut buf = vec![0u8; BLOCK_SIZE];
        let mut block_idx = 0u64;
        loop {
            let read = read_full(&mut reader, &mut buf)?;
            if read == 0 {
                break;
            }
            let Some(slice) = buf.get(..read) else {
                break;
            };
            size = size.saturating_add(read as u64);
            if block_idx == 0 {
                first_block = Some(slice.to_vec());
            } else {
                if let Some(first) = first_block.take() {
                    block_cvs.push(block_chaining_value(0, &first));
                }
                block_cvs.push(block_chaining_value(block_idx, slice));
            }
            block_idx = block_idx.saturating_add(1);
        }
        if size == 0 {
            return Ok(Self { size: 0, root: EMPTY_FILE_ROOT, block_cvs: Vec::new() });
        }
        if let Some(only) = first_block {
            let root = *blake3::hash(&only).as_bytes();
            return Ok(Self { size, root, block_cvs: vec![root] });
        }
        let root = root_from_cvs(&block_cvs);
        Ok(Self { size, root, block_cvs })
    }

    /// Builds the `HashAnswer` `(cvs, proof)` sibling list linking blocks `first .. first + count` to `self.root`
    /// (`Protocol.md` §12.4).
    pub fn build_proof(&self, first: usize, count: usize) -> Option<RangeProof> {
        let total = self.block_cvs.len();
        let end = first.checked_add(count)?;
        if total <= 1 || count == 0 || end > total {
            return None;
        }
        let cvs = self.block_cvs.get(first..end)?.to_vec();
        let mut proof = Vec::new();
        let mut level = self.block_cvs.clone();
        let mut a = first;
        let mut b = end.saturating_sub(1);

        while level.len() > 1 {
            if a & 1 == 1
                && let Some(&left_sib) = level.get(a.saturating_sub(1))
            {
                proof.push(left_sib);
            }
            if b & 1 == 0
                && let Some(&right_sib) = level.get(b.saturating_add(1))
            {
                proof.push(right_sib);
            }
            let mut next = Vec::with_capacity(level.len().div_ceil(2));
            let mut i = 0usize;
            while i < level.len() {
                if let (Some(left), Some(right)) = (level.get(i), level.get(i.saturating_add(1))) {
                    next.push(merge_subtrees_non_root(left, right, Mode::Hash));
                } else if let Some(&lone) = level.get(i) {
                    next.push(lone);
                }
                i = i.saturating_add(2);
            }
            level = next;
            a /= 2;
            b /= 2;
        }
        Some(RangeProof { cvs, proof })
    }
}

/// Computes the BLAKE3 root from the complete list of level-0 block chaining values (`cvs.len() >= 2`).
pub fn root_from_cvs(cvs: &[[u8; 32]]) -> [u8; 32] {
    if cvs.is_empty() {
        return EMPTY_FILE_ROOT;
    }
    if let [only] = cvs {
        return *only;
    }
    let mut level = cvs.to_vec();
    while level.len() > 2 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut i = 0usize;
        while i < level.len() {
            if let (Some(left), Some(right)) = (level.get(i), level.get(i.saturating_add(1))) {
                next.push(merge_subtrees_non_root(left, right, Mode::Hash));
            } else if let Some(&lone) = level.get(i) {
                next.push(lone);
            }
            i = i.saturating_add(2);
        }
        level = next;
    }
    match level.as_slice() {
        [left, right] => *merge_subtrees_root(left, right, Mode::Hash).as_bytes(),
        [only] => *only,
        _ => EMPTY_FILE_ROOT,
    }
}

/// Verifies a `HashAnswer` `(cvs, proof)` for blocks `first .. first + cvs.len()` of a `total_blocks`-block file
/// against `expected_root` (`Protocol.md` §12.4).
pub fn verify_proof(
    first: usize,
    total_blocks: usize,
    cvs: &[[u8; 32]],
    proof: &[[u8; 32]],
    expected_root: &[u8; 32],
) -> bool {
    let Some(end) = first.checked_add(cvs.len()) else {
        return false;
    };
    if total_blocks <= 1 || cvs.is_empty() || end > total_blocks {
        return false;
    }
    let mut cur = cvs.to_vec();
    let mut a = first;
    let mut b = end.saturating_sub(1);
    let mut level_len = total_blocks;
    let mut proof_idx = 0usize;

    while level_len > 1 {
        let is_top = level_len == 2;
        let mut expanded = Vec::with_capacity(cur.len().saturating_add(2));
        if a & 1 == 1 {
            let Some(&left_sib) = proof.get(proof_idx) else {
                return false;
            };
            proof_idx = proof_idx.saturating_add(1);
            expanded.push(left_sib);
        }
        expanded.extend_from_slice(&cur);
        if b & 1 == 0 && b.saturating_add(1) < level_len {
            let Some(&right_sib) = proof.get(proof_idx) else {
                return false;
            };
            proof_idx = proof_idx.saturating_add(1);
            expanded.push(right_sib);
        }
        if is_top {
            if proof_idx != proof.len() {
                return false;
            }
            return match expanded.as_slice() {
                [left, right] => *merge_subtrees_root(left, right, Mode::Hash).as_bytes() == *expected_root,
                _ => false,
            };
        }
        let mut next = Vec::with_capacity(expanded.len().div_ceil(2));
        let mut i = 0usize;
        while i < expanded.len() {
            if let (Some(left), Some(right)) = (expanded.get(i), expanded.get(i.saturating_add(1))) {
                next.push(merge_subtrees_non_root(left, right, Mode::Hash));
            } else if let Some(&lone) = expanded.get(i) {
                next.push(lone);
            }
            i = i.saturating_add(2);
        }
        cur = next;
        a /= 2;
        b /= 2;
        level_len = level_len.div_ceil(2);
    }
    false
}

fn read_full(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0usize;
    while filled < buf.len() {
        let Some(slice) = buf.get_mut(filled..) else {
            break;
        };
        let n = reader.read(slice)?;
        if n == 0 {
            break;
        }
        filled = filled.saturating_add(n);
    }
    Ok(filled)
}
