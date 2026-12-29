// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AICH recovery hash sets, `known2_64.met`: `<0x02>` then, appended per file, `<master hash 20><u32 count><leaf hash
//! 20 × count>`. The older `known2.met` has no header and u16 counts.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};

use crate::persist::format::met_codecs;
use crate::protocol::io::{DecodeError, EncodeError, PacketReader, PacketWriter};

pub const VERSION: u8 = 0x02;
/// The leaves of 2 GiB of hashes.
const MAX_LEAVES: usize = 107_374_182;
const ENTRY_HEADER_LEN: u64 = 24;
const HASH_LEN: u64 = 20;
const IO_BUFFER_SIZE: usize = 64 * 1024;

/// The leaves of one file's AICH tree, as `AichTree::from_block_hashes` rebuilds it; 20 bytes each, packed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub master_hash: [u8; 20],
    pub block_hashes: Vec<[u8; 20]>,
}

/// Location of one entry inside `known2_64.met`, so block hashes can stay on disk until needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexEntry {
    pub master_hash: [u8; 20],
    pub offset: u64,
    pub count: u32,
}

pub fn read(data: &[u8]) -> Result<Vec<Entry>, DecodeError> {
    let mut input = PacketReader::of(data);
    met_codecs::header(&mut input, "known2_64.met", &[VERSION])?;
    let mut entries = Vec::new();
    read_entries(&mut input, true, &mut entries)?;
    Ok(entries)
}

/// The entries of a damaged `known2_64.met` that come before the damage; none without its header.
pub fn salvage(data: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut input = PacketReader::of(data);
    // What follows the damage is lost.
    let _ = met_codecs::header(&mut input, "known2_64.met", &[VERSION])
        .and_then(|_| read_entries(&mut input, true, &mut entries));
    entries
}

/// Reads the pre-64-bit `known2.met`.
pub fn read_old(data: &[u8]) -> Result<Vec<Entry>, DecodeError> {
    let mut entries = Vec::new();
    read_entries(&mut PacketReader::of(data), false, &mut entries)?;
    Ok(entries)
}

pub fn write(entries: &[Entry]) -> Result<Vec<u8>, EncodeError> {
    let mut out = PacketWriter::new();
    out.u8(VERSION);
    for entry in entries {
        out.hash20(&entry.master_hash).count32(entry.block_hashes.len())?;
        for hash in &entry.block_hashes {
            out.hash20(hash);
        }
    }
    Ok(out.into_byte_array())
}

/// Streams `known2_64.met` directly to `out`, avoiding a single multi-megabyte allocation for large shared libraries.
pub fn write_to<'a>(out: &mut (impl Write + ?Sized), entries: impl IntoIterator<Item = &'a Entry>) -> io::Result<()> {
    out.write_all(&[VERSION])?;
    for entry in entries {
        write_entry(out, entry)?;
    }
    Ok(())
}

/// Scans `known2_64.met` without loading block hashes into memory, returning each entry's master hash and byte offset.
pub fn index_from(input: &mut (impl Read + Seek)) -> io::Result<Vec<IndexEntry>> {
    let mut entries = Vec::new();
    scan_index(input, &mut entries)?;
    Ok(entries)
}

/// Like [`index_from`], returning the valid entries before any truncation or corruption; empty without a valid header.
pub fn salvage_index_from(input: &mut (impl Read + Seek)) -> Vec<IndexEntry> {
    let mut entries = Vec::new();
    let _ = scan_index(input, &mut entries);
    entries
}

/// Reads a single entry's block hashes from `known2_64.met` at the byte offset recorded by [`index_from`].
pub fn read_entry_at(input: &mut (impl Read + Seek), offset: u64) -> io::Result<Entry> {
    let len = input.seek(SeekFrom::End(0))?;
    input.seek(SeekFrom::Start(offset))?;
    let (master_hash, count) = read_entry_header(input)?;
    let payload = entry_payload_bytes(count)?;
    let end = offset
        .checked_add(ENTRY_HEADER_LEN)
        .and_then(|pos| pos.checked_add(payload))
        .ok_or_else(|| invalid_data("known2_64.met entry offset overflow"))?;
    if end > len {
        return Err(invalid_data("known2_64.met entry truncated"));
    }
    let count_usize = usize::try_from(count).map_err(|_| invalid_data("too many AICH block hashes"))?;
    let mut reader = BufReader::with_capacity(IO_BUFFER_SIZE, input);
    let mut block_hashes = Vec::with_capacity(count_usize);
    for _ in 0..count_usize {
        let mut hash = [0u8; 20];
        reader.read_exact(&mut hash)?;
        block_hashes.push(hash);
    }
    Ok(Entry { master_hash, block_hashes })
}

/// Appends new entries to an existing or empty `known2_64.met`, truncating back to the previous length on write error.
pub fn append_to<'a>(file: &mut File, entries: impl IntoIterator<Item = &'a Entry>) -> io::Result<Vec<IndexEntry>> {
    let existing_len = file.seek(SeekFrom::End(0))?;
    if existing_len > 0 {
        file.seek(SeekFrom::Start(0))?;
        let mut header = [0u8; 1];
        file.read_exact(&mut header)?;
        if header != [VERSION] {
            return Err(invalid_data("known2_64.met has an unexpected header"));
        }
        file.seek(SeekFrom::End(0))?;
    }
    let mut pos = existing_len;
    let mut added = Vec::new();
    let result = (|| -> io::Result<()> {
        let mut out = BufWriter::with_capacity(IO_BUFFER_SIZE, &mut *file);
        if existing_len == 0 {
            out.write_all(&[VERSION])?;
            pos = 1;
        }
        for entry in entries {
            let count = write_entry(&mut out, entry)?;
            let bytes = entry_total_bytes(count)?;
            added.push(IndexEntry { master_hash: entry.master_hash, offset: pos, count });
            pos = pos.checked_add(bytes).ok_or_else(|| invalid_data("known2_64.met size overflow"))?;
        }
        out.flush()
    })();
    if let Err(e) = result {
        let _ = file.set_len(existing_len);
        return Err(e);
    }
    file.sync_all()?;
    Ok(added)
}

/// Rewrites `known2_64.met` streaming kept entries from `src` and appending `added`, returning the new index.
pub fn compact_to<'a>(
    src: Option<&mut (impl Read + Seek)>,
    out: &mut (impl Write + ?Sized),
    kept: &[IndexEntry],
    added: impl IntoIterator<Item = &'a Entry>,
) -> io::Result<Vec<IndexEntry>> {
    out.write_all(&[VERSION])?;
    let mut pos = 1u64;
    let mut index = Vec::with_capacity(kept.len());
    if !kept.is_empty() {
        let src = src.ok_or_else(|| io::Error::new(ErrorKind::NotFound, "missing known2_64.met source"))?;
        for entry in kept {
            let bytes = entry_total_bytes(entry.count)?;
            src.seek(SeekFrom::Start(entry.offset))?;
            let copied = io::copy(&mut src.by_ref().take(bytes), out)?;
            if copied != bytes {
                return Err(io::Error::new(ErrorKind::UnexpectedEof, "known2_64.met entry truncated"));
            }
            index.push(IndexEntry { master_hash: entry.master_hash, offset: pos, count: entry.count });
            pos = pos.checked_add(bytes).ok_or_else(|| invalid_data("known2_64.met size overflow"))?;
        }
    }
    for entry in added {
        let count = write_entry(out, entry)?;
        let bytes = entry_total_bytes(count)?;
        index.push(IndexEntry { master_hash: entry.master_hash, offset: pos, count });
        pos = pos.checked_add(bytes).ok_or_else(|| invalid_data("known2_64.met size overflow"))?;
    }
    Ok(index)
}

fn scan_index(input: &mut (impl Read + Seek), entries: &mut Vec<IndexEntry>) -> io::Result<()> {
    let len = input.seek(SeekFrom::End(0))?;
    input.seek(SeekFrom::Start(0))?;
    let mut header = [0u8; 1];
    input.read_exact(&mut header)?;
    if header != [VERSION] {
        return Err(invalid_data("known2_64.met has an unexpected header"));
    }
    let mut pos = 1u64;
    while pos < len {
        let (master_hash, count) = read_entry_header(input)?;
        let payload = entry_payload_bytes(count)?;
        let next = pos
            .checked_add(ENTRY_HEADER_LEN)
            .and_then(|p| p.checked_add(payload))
            .ok_or_else(|| invalid_data("known2_64.met entry offset overflow"))?;
        if next > len {
            return Err(invalid_data("known2_64.met entry truncated"));
        }
        entries.push(IndexEntry { master_hash, offset: pos, count });
        input.seek(SeekFrom::Start(next))?;
        pos = next;
    }
    Ok(())
}

fn read_entry_header(input: &mut impl Read) -> io::Result<([u8; 20], u32)> {
    let mut master_hash = [0u8; 20];
    input.read_exact(&mut master_hash)?;
    let mut count_bytes = [0u8; 4];
    input.read_exact(&mut count_bytes)?;
    let count = u32::from_le_bytes(count_bytes);
    if !usize::try_from(count).is_ok_and(|c| c <= MAX_LEAVES) {
        return Err(invalid_data("too many AICH block hashes"));
    }
    Ok((master_hash, count))
}

fn write_entry(out: &mut (impl Write + ?Sized), entry: &Entry) -> io::Result<u32> {
    let count = u32::try_from(entry.block_hashes.len())
        .map_err(|_| io::Error::new(ErrorKind::InvalidInput, "too many AICH block hashes"))?;
    out.write_all(&entry.master_hash)?;
    out.write_all(&count.to_le_bytes())?;
    for hash in &entry.block_hashes {
        out.write_all(hash)?;
    }
    Ok(count)
}

fn entry_payload_bytes(count: u32) -> io::Result<u64> {
    u64::from(count).checked_mul(HASH_LEN).ok_or_else(|| invalid_data("known2_64.met entry size overflow"))
}

fn entry_total_bytes(count: u32) -> io::Result<u64> {
    entry_payload_bytes(count)?
        .checked_add(ENTRY_HEADER_LEN)
        .ok_or_else(|| invalid_data("known2_64.met entry size overflow"))
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn read_entries(input: &mut PacketReader<'_>, wide_counts: bool, entries: &mut Vec<Entry>) -> Result<(), DecodeError> {
    while input.has_remaining() {
        let master_hash = input.hash20()?;
        let declared = if wide_counts { u64::from(input.u32()?) } else { u64::from(input.u16()?) };
        let count = input.count(declared, 20, MAX_LEAVES)?;
        let block_hashes = (0..count).map(|_| input.hash20()).collect::<Result<_, _>>()?;
        entries.push(Entry { master_hash, block_hashes });
    }
    Ok(())
}
