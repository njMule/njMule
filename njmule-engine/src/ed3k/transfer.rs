// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What both sides of a file transfer share (`Protocol.md` §12): piece bitmaps, blocks and the upload ratio.

use crate::ed3k::host::BlockSpan;
use crate::ed3k::merkle::BLOCK_SIZE;

/// Blocks a downloader may ask for before they come (§12.2).
pub const MAX_OUTSTANDING: usize = 16;

/// Computes the §12 download rate cap (KiB/s) implied by a low upload limit (`< 20 KiB/s`), or `None` when uncapped.
pub fn download_cap_for_upload_limit(upload_limit_kibps: u32) -> Option<u32> {
    if upload_limit_kibps == 0 || upload_limit_kibps >= 20 {
        None
    } else if upload_limit_kibps < 4 {
        Some(upload_limit_kibps.saturating_mul(3))
    } else if upload_limit_kibps < 10 {
        Some(upload_limit_kibps.saturating_mul(4))
    } else {
        Some(upload_limit_kibps.saturating_mul(5))
    }
}

/// Encodes a boolean piece availability slice into LSB-first wire bytes.
///
/// - When `missing_bits_are_one` is `false` (`FileRequest.have`), trailing zero bytes are trimmed (empty = no pieces).
/// - When `missing_bits_are_one` is `true` (`FileStatus.have`), trailing `0xFF` bytes (and all-1 complete files) are
///   trimmed (empty = complete file).
pub fn encode_piece_bitmap(pieces: &[bool], missing_bits_are_one: bool) -> Vec<u8> {
    if pieces.is_empty() {
        return Vec::new();
    }
    if missing_bits_are_one && pieces.iter().all(|&have| have) {
        return Vec::new();
    }
    let byte_len = pieces.len().div_ceil(8);
    let fill = if missing_bits_are_one { 0xFFu8 } else { 0x00u8 };
    let mut out = vec![fill; byte_len];
    for (idx, &have) in pieces.iter().enumerate() {
        let byte_idx = idx / 8;
        let bit = 1u8 << (idx % 8);
        if let Some(slot) = out.get_mut(byte_idx) {
            if have {
                *slot |= bit;
            } else {
                *slot &= !bit;
            }
        }
    }
    while out.last() == Some(&fill) {
        out.pop();
    }
    out
}

/// Decodes an LSB-first wire bitmap for a file of `total_pieces` pieces.
pub fn decode_piece_bitmap(bytes: &[u8], total_pieces: usize, missing_bits_are_one: bool) -> Vec<bool> {
    let mut out = vec![missing_bits_are_one; total_pieces];
    for (idx, slot) in out.iter_mut().enumerate() {
        let byte_idx = idx / 8;
        if let Some(&byte) = bytes.get(byte_idx) {
            let bit = 1u8 << (idx % 8);
            *slot = (byte & bit) != 0;
        }
    }
    out
}

/// Block `index` of a file, none past its end.
pub fn block_span(size: u64, index: u64) -> Option<BlockSpan> {
    let offset = index.checked_mul(BLOCK_SIZE as u64).filter(|offset| *offset < size)?;
    let length = u32::try_from(size.saturating_sub(offset).min(BLOCK_SIZE as u64)).ok()?;
    Some(BlockSpan { offset, length })
}

const BLOCK: u64 = 256 * 1024;
const PIECE: u64 = 16 * BLOCK;

/// The index of the block that starts at `offset`.
pub fn block_index(offset: u64) -> u64 {
    offset / BLOCK
}

/// The piece that holds the block at `offset`.
pub fn piece_index(offset: u64) -> usize {
    usize::try_from(offset / PIECE).unwrap_or(usize::MAX)
}
