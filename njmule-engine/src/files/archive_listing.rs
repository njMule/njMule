// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Gap-aware, pure-Rust archive content listing for downloads and shared files.
//!
//! Supports ZIP (full Central Directory via `zip` crate with local-header fallback when the
//! trailing directory is still missing), TAR and `.tar.gz`/`.tgz` (via `tar` + `flate2`),
//! RAR v4/v5, 7z (signature + uncompressed or single-LZMA headers), and ISO 9660.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use flate2::read::GzDecoder;

/// Maximum entries returned in a single listing to bound memory and JSON size.
pub const MAX_ENTRIES: usize = 4096;
/// Maximum size of a 7z header we attempt to decode in memory (4 MiB).
const MAX_7Z_HEADER_BYTES: usize = 4 * 1024 * 1024;
/// Maximum directory recursion depth when walking an ISO 9660 tree.
const MAX_ISO_DEPTH: usize = 16;

/// Recognised archive container kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    Tar,
    Rar,
    SevenZip,
    Iso,
    #[default]
    Unknown,
}

impl ArchiveKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::Rar => "rar",
            Self::SevenZip => "7z",
            Self::Iso => "iso",
            Self::Unknown => "unknown",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Tar => "tar",
            Self::Rar => "rar",
            Self::SevenZip => "7z",
            Self::Iso => "iso",
            Self::Unknown => "bin",
        }
    }
}

/// One file or directory entry discovered inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub packed_size: Option<u64>,
    pub is_directory: bool,
    pub encrypted: bool,
    pub crc: Option<u32>,
    pub offset: Option<u64>,
    /// True when the entry's header and payload bytes are present on disk (no missing gap overlaps).
    pub complete: bool,
}

/// Result of inspecting an archive file (complete or partial `.part`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchiveListing {
    pub kind: ArchiveKind,
    pub entries: Vec<ArchiveEntry>,
    pub partial: bool,
    pub truncated: bool,
    pub note: Option<String>,
    /// The missing ranges `[start, end)` that stand in the way of a whole listing, in the order they were met: what comes
    /// after one is known only once it is there.
    pub needs: Vec<(u64, u64)>,
    /// Whether the archive hides the names of its files too.
    pub headers_encrypted: bool,
}

/// Normalized sorted list of missing byte intervals `[start, end)` inside a file of `file_size`.
#[derive(Debug, Clone)]
pub struct GapMap {
    file_size: u64,
    missing: Vec<(u64, u64)>,
    // Where a listing looked for the contents of the archive in vain.
    needed: RefCell<Vec<(u64, u64)>>,
}

impl GapMap {
    pub fn new(file_size: u64, raw_missing: &[(u64, u64)]) -> Self {
        let mut ranges: Vec<(u64, u64)> = raw_missing
            .iter()
            .filter_map(|&(s, e)| {
                let start = s.min(file_size);
                let end = e.min(file_size);
                (start < end).then_some((start, end))
            })
            .collect();
        ranges.sort_unstable_by_key(|&(s, _)| s);
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
        for (s, e) in ranges {
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(e);
            } else {
                merged.push((s, e));
            }
        }
        Self { file_size, missing: merged, needed: RefCell::default() }
    }

    /// As [`Self::is_present`], for the bytes that tell what the archive holds: what is missing of them is needed.
    fn has_index(&self, start: u64, len: u64) -> bool {
        let present = self.is_present(start, len);
        if !present {
            self.need(start, len);
        }
        present
    }

    fn need(&self, start: u64, len: u64) {
        let end = start.saturating_add(len).min(self.file_size);
        let missing = self.missing.iter().map(|&(s, e)| (s.max(start), e.min(end))).filter(|(s, e)| s < e);
        self.needed.borrow_mut().extend(missing);
    }

    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    pub fn is_complete(&self) -> bool {
        self.missing.is_empty()
    }

    /// True if `[start, start + len)` lies within the file and overlaps no missing gap.
    pub fn is_present(&self, start: u64, len: u64) -> bool {
        let Some(end) = start.checked_add(len) else {
            return false;
        };
        if end > self.file_size {
            return false;
        }
        if len == 0 {
            return true;
        }
        for &(ms, me) in &self.missing {
            if ms >= end {
                break;
            }
            if me > start {
                return false;
            }
        }
        true
    }

    /// Returns the complementary sorted downloaded byte intervals `[start, end)`.
    pub fn present_ranges(&self) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        let mut cursor = 0u64;
        for &(ms, me) in &self.missing {
            if cursor < ms {
                out.push((cursor, ms));
            }
            cursor = cursor.max(me);
        }
        if cursor < self.file_size {
            out.push((cursor, self.file_size));
        }
        out
    }

    /// Returns the contiguous downloaded byte length starting at `offset` (0 if inside a gap or past EOF).
    pub fn contiguous_from(&self, offset: u64) -> u64 {
        if offset >= self.file_size {
            return 0;
        }
        for &(ms, me) in &self.missing {
            if offset < ms {
                return ms.saturating_sub(offset);
            }
            if offset < me {
                return 0;
            }
        }
        self.file_size.saturating_sub(offset)
    }
}

/// Detects the archive kind from magic bytes (and ISO sector 16) plus an optional file name hint.
pub fn detect_kind(file: &mut File, gaps: &GapMap, name_hint: &str) -> ArchiveKind {
    let mut head = [0u8; 512];
    let head_len = usize::try_from(gaps.contiguous_from(0).min(512)).unwrap_or(0);
    gaps.need(0, 512);
    if head_len >= 4
        && file.seek(SeekFrom::Start(0)).is_ok()
        && let Some(buf) = head.get_mut(..head_len)
        && file.read_exact(buf).is_ok()
    {
        if buf.starts_with(b"PK\x03\x04") || buf.starts_with(b"PK\x05\x06") || buf.starts_with(b"PK\x07\x08") {
            return ArchiveKind::Zip;
        }
        if buf.len() >= 7 && (buf.starts_with(b"Rar!\x1A\x07\x00") || buf.starts_with(b"Rar!\x1A\x07\x01")) {
            return ArchiveKind::Rar;
        }
        if buf.len() >= 6 && buf.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
            return ArchiveKind::SevenZip;
        }
        if buf.len() >= 262 && buf.get(257..262) == Some(b"ustar") {
            return ArchiveKind::Tar;
        }
        if buf.starts_with(&[0x1F, 0x8B]) && is_tar_gz_name(name_hint) {
            return ArchiveKind::Tar;
        }
    }

    // Check ISO 9660 Primary Volume Descriptor at sector 16 (offset 0x8000, "CD001" at +1).
    if gaps.is_present(0x8000, 8)
        && file.seek(SeekFrom::Start(0x8000)).is_ok()
        && let Ok(pvd_head) = read_exact_array::<8>(file)
        && pvd_head.get(1..6) == Some(b"CD001")
    {
        return ArchiveKind::Iso;
    }

    // Fallback to extension when the beginning of a partial download is still missing.
    let lower = name_hint.to_ascii_lowercase();
    if lower.ends_with(".zip") || lower.ends_with(".cbz") || lower.ends_with(".jar") || lower.ends_with(".epub") {
        ArchiveKind::Zip
    } else if lower.ends_with(".rar") || lower.ends_with(".cbr") {
        ArchiveKind::Rar
    } else if lower.ends_with(".7z") {
        ArchiveKind::SevenZip
    } else if lower.ends_with(".tar") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        ArchiveKind::Tar
    } else if lower.ends_with(".iso") {
        ArchiveKind::Iso
    } else {
        ArchiveKind::Unknown
    }
}

fn is_tar_gz_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".tar.gz") || lower.ends_with(".tgz")
}

/// Inspects an archive on disk (complete or `.part` with missing byte ranges).
pub fn inspect_archive(
    path: &Path,
    name_hint: &str,
    file_size: u64,
    missing: &[(u64, u64)],
) -> io::Result<ArchiveListing> {
    let mut file = File::open(path)?;
    let actual_len = file.metadata()?.len();
    let effective_size = if file_size > 0 { file_size } else { actual_len };
    let gaps = GapMap::new(effective_size, missing);
    let kind = detect_kind(&mut file, &gaps, name_hint);

    let mut listing = match kind {
        ArchiveKind::Zip => inspect_zip(&mut file, &gaps),
        ArchiveKind::Tar => inspect_tar(&mut file, &gaps, name_hint),
        ArchiveKind::Rar => inspect_rar(&mut file, &gaps),
        ArchiveKind::SevenZip => inspect_7z(&mut file, &gaps),
        ArchiveKind::Iso => inspect_iso(&mut file, &gaps),
        ArchiveKind::Unknown => ArchiveListing {
            kind: ArchiveKind::Unknown,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("File is not a recognised archive format.".to_owned()),
            ..ArchiveListing::default()
        },
    };
    listing.needs = gaps.needed.take();
    listing.needs.dedup();
    Ok(listing)
}

fn inspect_zip(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    // Try full Central Directory first when the tail of the file is present.
    let tail_check = gaps.file_size().min(65_557);
    let tail_start = gaps.file_size().saturating_sub(tail_check);
    if gaps.has_index(tail_start, tail_check)
        && central_directory(file, gaps, tail_start).is_none_or(|(start, len)| gaps.has_index(start, len))
        && file.seek(SeekFrom::Start(0)).is_ok()
        && let Ok(mut archive) = zip::ZipArchive::new(&mut *file)
    {
        let mut entries = Vec::new();
        let total = archive.len();
        let truncated = total > MAX_ENTRIES;
        for idx in 0..total.min(MAX_ENTRIES) {
            if let Ok(entry) = archive.by_index_raw(idx) {
                let offset = entry.header_start();
                let data_start = entry.data_start().unwrap_or(offset);
                let packed = entry.compressed_size();
                let header_len = data_start.saturating_sub(offset);
                let span = header_len.saturating_add(packed);
                let complete = gaps.is_present(offset, span);
                let name = entry.name().map(std::borrow::Cow::into_owned).unwrap_or_default();
                entries.push(ArchiveEntry {
                    name,
                    size: entry.size(),
                    packed_size: Some(packed),
                    is_directory: entry.is_dir(),
                    encrypted: entry.encrypted(),
                    crc: Some(entry.crc32()),
                    offset: Some(offset),
                    complete,
                });
            }
        }
        return ArchiveListing {
            kind: ArchiveKind::Zip,
            entries,
            partial: !gaps.is_complete(),
            truncated,
            note: None,
            ..ArchiveListing::default()
        };
    }

    // Fallback: gap-aware Local File Header scan across downloaded ranges.
    scan_zip_local_headers(file, gaps)
}

// Where the directory of the archive is, as the record in its last bytes tells; none for one that is not told there, as
// beyond 4 GB.
fn central_directory(file: &mut File, gaps: &GapMap, tail_start: u64) -> Option<(u64, u64)> {
    let mut tail = vec![0u8; usize::try_from(gaps.file_size().saturating_sub(tail_start)).ok()?];
    file.seek(SeekFrom::Start(tail_start)).ok()?;
    file.read_exact(&mut tail).ok()?;
    let record = tail.windows(22).rposition(|bytes| bytes.starts_with(b"PK\x05\x06"))?;
    let record = tail.get(record..)?;
    let (len, start) = (u64::from(read_u32_le(record, 12)), u64::from(read_u32_le(record, 16)));
    (start.saturating_add(len) <= gaps.file_size()).then_some((start, len))
}

/// Public helper shared with archive recovery: scans downloaded ranges for ZIP Local File Headers.
pub(crate) fn scan_zip_local_headers(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    let mut entries = Vec::new();
    let mut truncated = false;

    for (range_start, range_end) in gaps.present_ranges() {
        let mut pos = range_start;
        while pos.saturating_add(30) <= range_end {
            if entries.len() >= MAX_ENTRIES {
                truncated = true;
                break;
            }
            if file.seek(SeekFrom::Start(pos)).is_err() {
                break;
            }
            let Ok(hdr) = read_exact_array::<30>(file) else {
                break;
            };
            if hdr.get(0..4) != Some(b"PK\x03\x04") {
                // Advance to next candidate signature within this downloaded span.
                match find_signature_in_range(file, pos.saturating_add(1), range_end, b"PK\x03\x04") {
                    Some(next) => {
                        pos = next;
                        continue;
                    }
                    None => break,
                }
            }
            let flags = read_u16_le(&hdr, 6);
            let crc = read_u32_le(&hdr, 14);
            let comp_size = u64::from(read_u32_le(&hdr, 18));
            let uncomp_size = u64::from(read_u32_le(&hdr, 22));
            let name_len = usize::from(read_u16_le(&hdr, 26));
            let extra_len = usize::from(read_u16_le(&hdr, 28));
            let total_hdr = 30u64.saturating_add(name_len as u64).saturating_add(extra_len as u64);
            if pos.saturating_add(total_hdr) > range_end || name_len == 0 || name_len > 4096 {
                pos = pos.saturating_add(4);
                continue;
            }
            let mut name_bytes = vec![0u8; name_len];
            if file.read_exact(&mut name_bytes).is_err() {
                break;
            }
            let name = String::from_utf8_lossy(&name_bytes).into_owned();
            let is_directory = name.ends_with('/');
            let encrypted = (flags & 0x0001) != 0;
            let has_descriptor = (flags & 0x0008) != 0;
            let complete = !has_descriptor && gaps.is_present(pos, total_hdr.saturating_add(comp_size));
            entries.push(ArchiveEntry {
                name,
                size: uncomp_size,
                packed_size: (!has_descriptor).then_some(comp_size),
                is_directory,
                encrypted,
                crc: (!has_descriptor).then_some(crc),
                offset: Some(pos),
                complete,
            });
            let step = if has_descriptor { 4 } else { total_hdr.saturating_add(comp_size).max(4) };
            pos = pos.saturating_add(step);
        }
        if truncated {
            break;
        }
    }

    let note = if entries.is_empty() {
        Some(
            "ZIP central directory is not yet downloaded and no local headers were found in downloaded ranges."
                .to_owned(),
        )
    } else {
        Some(
            "ZIP central directory is not yet downloaded; showing entries discovered from downloaded local headers."
                .to_owned(),
        )
    };
    ArchiveListing { kind: ArchiveKind::Zip, entries, partial: true, truncated, note, ..ArchiveListing::default() }
}

/// Reader wrapper that stops cleanly with EOF at the first missing gap.
struct GapStopReader<'a> {
    file: &'a mut File,
    gaps: &'a GapMap,
    pos: u64,
    hit_gap: bool,
}

impl<'a> GapStopReader<'a> {
    fn new(file: &'a mut File, gaps: &'a GapMap) -> io::Result<Self> {
        file.seek(SeekFrom::Start(0))?;
        Ok(Self { file, gaps, pos: 0, hit_gap: false })
    }
}

impl Read for GapStopReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.gaps.file_size() {
            return Ok(0);
        }
        let avail = self.gaps.contiguous_from(self.pos);
        if avail == 0 {
            self.hit_gap = true;
            self.gaps.need(self.pos, 512);
            return Ok(0);
        }
        let to_read = usize::try_from(avail).unwrap_or(buf.len()).min(buf.len());
        let Some(slice) = buf.get_mut(..to_read) else {
            return Ok(0);
        };
        let n = self.file.read(slice)?;
        self.pos = self.pos.saturating_add(n as u64);
        Ok(n)
    }
}

fn inspect_tar(file: &mut File, gaps: &GapMap, name_hint: &str) -> ArchiveListing {
    let mut head = [0u8; 2];
    let gzipped = gaps.is_present(0, 2)
        && file.seek(SeekFrom::Start(0)).is_ok()
        && file.read_exact(&mut head).is_ok()
        && head == [0x1F, 0x8B]
        && is_tar_gz_name(name_hint);

    let Ok(reader) = GapStopReader::new(file, gaps) else {
        return ArchiveListing {
            kind: ArchiveKind::Tar,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Could not seek archive.".to_owned()),
            ..ArchiveListing::default()
        };
    };

    if gzipped {
        let gz = GzDecoder::new(reader);
        return list_tar_stream(gz, !gaps.is_complete(), true);
    }
    list_tar_stream(reader, !gaps.is_complete(), false)
}

fn list_tar_stream<R: Read>(reader: R, file_partial: bool, gzipped: bool) -> ArchiveListing {
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut partial = file_partial;

    if let Ok(iter) = archive.entries() {
        for item in iter {
            if entries.len() >= MAX_ENTRIES {
                truncated = true;
                break;
            }
            match item {
                Ok(entry) => {
                    let name = entry.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                    let size = entry.size();
                    let is_directory = entry.header().entry_type().is_dir();
                    let offset = (!gzipped).then_some(entry.raw_header_position());
                    entries.push(ArchiveEntry {
                        name,
                        size,
                        packed_size: (!gzipped).then_some(size),
                        is_directory,
                        encrypted: false,
                        crc: None,
                        offset,
                        complete: !file_partial,
                    });
                }
                Err(_) => {
                    partial = true;
                    break;
                }
            }
        }
    } else {
        partial = true;
    }

    let note = if partial && entries.is_empty() {
        Some("Beginning of TAR archive is not yet downloaded.".to_owned())
    } else if partial {
        Some("Listing stopped at the first missing byte range.".to_owned())
    } else {
        None
    };
    ArchiveListing { kind: ArchiveKind::Tar, entries, partial, truncated, note, ..ArchiveListing::default() }
}

fn inspect_rar(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    if !gaps.has_index(0, 8) || file.seek(SeekFrom::Start(0)).is_err() {
        return ArchiveListing {
            kind: ArchiveKind::Rar,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("RAR signature header is not yet downloaded.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    let Ok(sig) = read_exact_array::<8>(file) else {
        return ArchiveListing {
            kind: ArchiveKind::Rar,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("Could not read RAR signature.".to_owned()),
            ..ArchiveListing::default()
        };
    };
    if sig.starts_with(b"Rar!\x1A\x07\x01\x00") {
        inspect_rar5(file, gaps)
    } else if sig.starts_with(b"Rar!\x1A\x07\x00") {
        inspect_rar4(file, gaps)
    } else {
        ArchiveListing {
            kind: ArchiveKind::Rar,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Unrecognised RAR signature.".to_owned()),
            ..ArchiveListing::default()
        }
    }
}

fn inspect_rar4(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    let mut entries = Vec::new();
    let mut pos = 7u64;
    let mut partial = !gaps.is_complete();
    let mut truncated = false;
    let mut headers_encrypted = false;

    while pos.saturating_add(7) <= gaps.file_size() {
        if entries.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        if !gaps.has_index(pos, 7) {
            partial = true;
            break;
        }
        if file.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let Ok(base) = read_exact_array::<7>(file) else {
            break;
        };
        let head_type = base[2];
        let flags = read_u16_le(&base, 3);
        let head_size = u64::from(read_u16_le(&base, 5));
        if head_size < 7 || !gaps.has_index(pos, head_size) {
            partial = true;
            break;
        }
        // The main header of an archive whose other headers are encrypted.
        if head_type == 0x73 && flags & 0x0080 != 0 {
            headers_encrypted = true;
            break;
        }

        let mut add_size = 0u64;
        if ((flags & 0x8000) != 0 || head_type == 0x74)
            && head_size >= 11
            && let Ok(sz) = read_exact_array::<4>(file)
        {
            add_size = u64::from(u32::from_le_bytes(sz));
        }

        if head_type == 0x7B {
            // ENDARC block.
            break;
        }

        if head_type == 0x74 && head_size >= 32 {
            if file.seek(SeekFrom::Start(pos)).is_err() {
                break;
            }
            let hlen = usize::try_from(head_size).unwrap_or(0);
            let mut block = vec![0u8; hlen];
            if file.read_exact(&mut block).is_err() {
                break;
            }
            let pack_low = u64::from(read_u32_le(&block, 7));
            let unp_low = u64::from(read_u32_le(&block, 11));
            let crc = read_u32_le(&block, 16);
            let name_len = usize::from(read_u16_le(&block, 26));
            let has_large = (flags & 0x0100) != 0;
            let (pack_size, unp_size, name_offset) = if has_large && hlen >= 40 {
                let pack_hi = u64::from(read_u32_le(&block, 32));
                let unp_hi = u64::from(read_u32_le(&block, 36));
                (pack_low | (pack_hi << 32), unp_low | (unp_hi << 32), 40usize)
            } else {
                (pack_low, unp_low, 32usize)
            };
            add_size = pack_size;
            let name_end = name_offset.saturating_add(name_len);
            if let Some(raw_name) = block.get(name_offset..name_end) {
                let name = String::from_utf8_lossy(raw_name).into_owned();
                let encrypted = (flags & 0x0004) != 0;
                let is_directory = (flags & 0x00E0) == 0x00E0;
                let span = head_size.saturating_add(pack_size);
                entries.push(ArchiveEntry {
                    name,
                    size: unp_size,
                    packed_size: Some(pack_size),
                    is_directory,
                    encrypted,
                    crc: Some(crc),
                    offset: Some(pos),
                    complete: gaps.is_present(pos, span),
                });
            }
        }

        let step = head_size.saturating_add(add_size);
        if step == 0 {
            break;
        }
        pos = pos.saturating_add(step);
    }

    ArchiveListing {
        headers_encrypted,
        kind: ArchiveKind::Rar,
        entries,
        partial,
        truncated,
        note: None,
        ..ArchiveListing::default()
    }
}

fn inspect_rar5(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    let mut entries = Vec::new();
    let mut pos = 8u64;
    let mut partial = !gaps.is_complete();
    let mut truncated = false;
    let mut archive_encrypted = false;

    while pos.saturating_add(6) <= gaps.file_size() {
        if entries.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        let avail = gaps.contiguous_from(pos);
        if avail < 6 {
            gaps.need(pos, 64);
            partial = true;
            break;
        }
        let probe_len = usize::try_from(avail.min(64)).unwrap_or(64);
        if file.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
        let mut probe = vec![0u8; probe_len];
        if file.read_exact(&mut probe).is_err() {
            break;
        }
        // Bytes 0..4 are CRC32; header size vint starts at byte 4.
        let Some((header_size, size_bytes)) = read_vint(probe.get(4..).unwrap_or_default()) else {
            break;
        };
        let total_header = 4u64.saturating_add(size_bytes as u64).saturating_add(header_size);
        if header_size == 0 || header_size > 1024 * 1024 || !gaps.has_index(pos, total_header) {
            partial = true;
            break;
        }
        if file.seek(SeekFrom::Start(pos.saturating_add(4).saturating_add(size_bytes as u64))).is_err() {
            break;
        }
        let hlen = usize::try_from(header_size).unwrap_or(0);
        let mut hdr = vec![0u8; hlen];
        if file.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut cur = 0usize;
        let Some(header_type) = take_vint(&hdr, &mut cur) else {
            break;
        };
        let Some(header_flags) = take_vint(&hdr, &mut cur) else {
            break;
        };
        let _extra_size = if (header_flags & 0x0001) != 0 { take_vint(&hdr, &mut cur).unwrap_or(0) } else { 0 };
        let data_size = if (header_flags & 0x0002) != 0 { take_vint(&hdr, &mut cur).unwrap_or(0) } else { 0 };

        if header_type == 4 {
            // Archive encryption header: directory is encrypted.
            archive_encrypted = true;
            break;
        }
        if header_type == 5 {
            // End of archive header.
            break;
        }
        if header_type == 2 {
            // File header.
            if let (Some(file_flags), Some(unp_size), Some(_attrs)) =
                (take_vint(&hdr, &mut cur), take_vint(&hdr, &mut cur), take_vint(&hdr, &mut cur))
            {
                if (file_flags & 0x0002) != 0 {
                    // mtime (4 bytes)
                    cur = cur.saturating_add(4);
                }
                let crc = if (file_flags & 0x0004) != 0 {
                    let val = hdr.get(cur..cur.saturating_add(4)).map(|b| read_u32_le(b, 0));
                    cur = cur.saturating_add(4);
                    val
                } else {
                    None
                };
                let _comp_info = take_vint(&hdr, &mut cur);
                let _host_os = take_vint(&hdr, &mut cur);
                if let Some(name_len) = take_vint(&hdr, &mut cur)
                    && let Ok(nlen) = usize::try_from(name_len)
                    && let Some(raw_name) = hdr.get(cur..cur.saturating_add(nlen))
                {
                    let name = String::from_utf8_lossy(raw_name).into_owned();
                    let is_directory = (file_flags & 0x0001) != 0;
                    let span = total_header.saturating_add(data_size);
                    entries.push(ArchiveEntry {
                        name,
                        size: unp_size,
                        packed_size: Some(data_size),
                        is_directory,
                        encrypted: false,
                        crc,
                        offset: Some(pos),
                        complete: gaps.is_present(pos, span),
                    });
                }
            }
        }

        let step = total_header.saturating_add(data_size);
        if step == 0 {
            break;
        }
        pos = pos.saturating_add(step);
    }

    let note = archive_encrypted.then(|| "RAR5 archive headers are encrypted.".to_owned());
    ArchiveListing {
        headers_encrypted: archive_encrypted,
        kind: ArchiveKind::Rar,
        entries,
        partial,
        truncated,
        note,
        ..ArchiveListing::default()
    }
}

fn inspect_7z(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    if !gaps.has_index(0, 32) || file.seek(SeekFrom::Start(0)).is_err() {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("7z signature header is not yet downloaded.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    let Ok(sig) = read_exact_array::<32>(file) else {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("Could not read 7z signature header.".to_owned()),
            ..ArchiveListing::default()
        };
    };
    let next_offset = read_u64_le(&sig, 12);
    let next_size = read_u64_le(&sig, 20);
    let header_pos = 32u64.saturating_add(next_offset);
    if next_size == 0 || !gaps.has_index(header_pos, next_size) {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("7z metadata header at the end of the archive is not yet downloaded.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    if next_size > MAX_7Z_HEADER_BYTES as u64 {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("7z metadata header exceeds inspection limit.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    if file.seek(SeekFrom::Start(header_pos)).is_err() {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Could not seek to 7z header.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    let hlen = usize::try_from(next_size).unwrap_or(0);
    let mut header = vec![0u8; hlen];
    if file.read_exact(&mut header).is_err() {
        return ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Could not read 7z metadata header.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    match header.first().copied() {
        Some(0x01) => parse_7z_raw_header(&header, gaps),
        Some(0x17) => ArchiveListing {
            // A packed header names its methods in clear: AES among them hides the names.
            headers_encrypted: header.windows(4).any(|id| id == [0x06, 0xF1, 0x07, 0x01]),
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("7z metadata header is compressed or encrypted.".to_owned()),
            ..ArchiveListing::default()
        },
        _ => ArchiveListing {
            kind: ArchiveKind::SevenZip,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Unrecognised 7z header block.".to_owned()),
            ..ArchiveListing::default()
        },
    }
}

fn parse_7z_raw_header(header: &[u8], gaps: &GapMap) -> ArchiveListing {
    // Minimal pure-Rust parser for uncompressed 7z kHeader (0x01) -> kFilesInfo (0x05) -> kName (0x11).
    let mut cur = 1usize;
    let mut entries = Vec::new();
    let mut truncated = false;
    while let Some(&prop) = header.get(cur) {
        cur = cur.saturating_add(1);
        if prop == 0x00 {
            break;
        }
        if prop == 0x05 {
            // kFilesInfo
            let Some(num_files) = take_7z_u64(header, &mut cur) else {
                break;
            };
            let count = usize::try_from(num_files).unwrap_or(0);
            let capped = count.min(MAX_ENTRIES);
            truncated = count > MAX_ENTRIES;
            let mut names: Vec<String> = Vec::new();
            let mut empty_streams: Vec<bool> = vec![false; capped];
            while let Some(&sub) = header.get(cur) {
                cur = cur.saturating_add(1);
                if sub == 0x00 {
                    break;
                }
                let Some(size) = take_7z_u64(header, &mut cur).and_then(|v| usize::try_from(v).ok()) else {
                    break;
                };
                let data = header.get(cur..cur.saturating_add(size)).unwrap_or_default();
                cur = cur.saturating_add(size);
                if sub == 0x11 && data.len() > 1 {
                    // kName: 1 byte external flag (0) + null-terminated UTF-16LE strings.
                    names = decode_utf16le_strings(data.get(1..).unwrap_or_default(), capped);
                } else if sub == 0x0E {
                    // kEmptyStream bit vector
                    for (idx, slot) in empty_streams.iter_mut().enumerate() {
                        let byte = data.get(idx / 8).copied().unwrap_or(0);
                        let bit = 0x80u8 >> (idx % 8);
                        *slot = (byte & bit) != 0;
                    }
                }
            }
            for (idx, name) in names.into_iter().enumerate() {
                let is_directory = empty_streams.get(idx).copied().unwrap_or(false);
                entries.push(ArchiveEntry {
                    name,
                    size: 0,
                    packed_size: None,
                    is_directory,
                    encrypted: false,
                    crc: None,
                    offset: None,
                    complete: gaps.is_complete(),
                });
            }
            break;
        }
        // Skip unknown top-level section by scanning until kFilesInfo if needed.
        if prop == 0x04 {
            // Skip MainStreamsInfo heuristically by looking for kFilesInfo (0x05) is unreliable;
            // only handle standard small sections by breaking if unsupported.
            if let Some(pos) = find_7z_files_info(header, cur) {
                cur = pos;
                continue;
            }
            break;
        }
    }
    ArchiveListing {
        kind: ArchiveKind::SevenZip,
        entries,
        partial: !gaps.is_complete(),
        truncated,
        note: None,
        ..ArchiveListing::default()
    }
}

fn find_7z_files_info(header: &[u8], start: usize) -> Option<usize> {
    // Locate kEnd (0x00) followed by kFilesInfo (0x05) inside a small raw header.
    let mut i = start;
    while let Some(&b) = header.get(i) {
        if b == 0x00 && header.get(i.saturating_add(1)) == Some(&0x05) {
            return Some(i.saturating_add(1));
        }
        i = i.saturating_add(1);
    }
    None
}

fn take_7z_u64(data: &[u8], cur: &mut usize) -> Option<u64> {
    let first = *data.get(*cur)?;
    *cur = cur.saturating_add(1);
    let mut mask = 0x80u8;
    let mut value = 0u64;
    for i in 0..8usize {
        if (first & mask) == 0 {
            let high = u64::from(first & mask.saturating_sub(1));
            value |= high << i.saturating_mul(8);
            return Some(value);
        }
        let next = *data.get(*cur)?;
        *cur = cur.saturating_add(1);
        value |= u64::from(next) << i.saturating_mul(8);
        mask >>= 1;
    }
    Some(value)
}

fn decode_utf16le_strings(bytes: &[u8], max_items: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut units = Vec::new();
    let mut i = 0usize;
    while i.saturating_add(1) < bytes.len() && out.len() < max_items {
        let lo = bytes.get(i).copied().unwrap_or(0);
        let hi = bytes.get(i.saturating_add(1)).copied().unwrap_or(0);
        let u = u16::from_le_bytes([lo, hi]);
        i = i.saturating_add(2);
        if u == 0 {
            if !units.is_empty() {
                out.push(String::from_utf16_lossy(&units));
                units.clear();
            }
        } else {
            units.push(u);
        }
    }
    out
}

fn inspect_iso(file: &mut File, gaps: &GapMap) -> ArchiveListing {
    const SECTOR: u64 = 2048;
    const PVD_OFFSET: u64 = 16 * SECTOR;
    if !gaps.has_index(PVD_OFFSET, SECTOR) || file.seek(SeekFrom::Start(PVD_OFFSET)).is_err() {
        return ArchiveListing {
            kind: ArchiveKind::Iso,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("ISO 9660 volume descriptor is not yet downloaded.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    let Ok(pvd) = read_exact_array::<2048>(file) else {
        return ArchiveListing {
            kind: ArchiveKind::Iso,
            entries: Vec::new(),
            partial: true,
            truncated: false,
            note: Some("Could not read ISO 9660 volume descriptor.".to_owned()),
            ..ArchiveListing::default()
        };
    };
    if pvd.first() != Some(&1) || pvd.get(1..6) != Some(b"CD001") {
        return ArchiveListing {
            kind: ArchiveKind::Iso,
            entries: Vec::new(),
            partial: !gaps.is_complete(),
            truncated: false,
            note: Some("Invalid ISO 9660 Primary Volume Descriptor.".to_owned()),
            ..ArchiveListing::default()
        };
    }
    let block_size = u64::from(read_u16_le(&pvd, 128)).max(SECTOR);
    let root_extent = u64::from(read_u32_le(&pvd, 156 + 2));
    let root_len = u64::from(read_u32_le(&pvd, 156 + 10));

    let mut entries = Vec::new();
    let mut partial = !gaps.is_complete();
    let mut truncated = false;
    walk_iso_dir(file, gaps, block_size, root_extent, root_len, "", 0, &mut entries, &mut partial, &mut truncated);

    ArchiveListing { kind: ArchiveKind::Iso, entries, partial, truncated, note: None, ..ArchiveListing::default() }
}

#[allow(clippy::too_many_arguments)]
fn walk_iso_dir(
    file: &mut File,
    gaps: &GapMap,
    block_size: u64,
    extent: u64,
    dir_len: u64,
    prefix: &str,
    depth: usize,
    entries: &mut Vec<ArchiveEntry>,
    partial: &mut bool,
    truncated: &mut bool,
) {
    if depth >= MAX_ISO_DEPTH || dir_len == 0 || dir_len > 4 * 1024 * 1024 {
        return;
    }
    let dir_offset = extent.saturating_mul(block_size);
    if !gaps.has_index(dir_offset, dir_len) || file.seek(SeekFrom::Start(dir_offset)).is_err() {
        *partial = true;
        return;
    }
    let dlen = usize::try_from(dir_len).unwrap_or(0);
    let mut buf = vec![0u8; dlen];
    if file.read_exact(&mut buf).is_err() {
        *partial = true;
        return;
    }

    let mut pos = 0usize;
    let mut subdirs: Vec<(u64, u64, String)> = Vec::new();
    while pos < buf.len() {
        if entries.len() >= MAX_ENTRIES {
            *truncated = true;
            return;
        }
        let rec_len = usize::from(buf.get(pos).copied().unwrap_or(0));
        if rec_len == 0 {
            // Padding to next logical sector boundary.
            let bsz = usize::try_from(block_size).unwrap_or(2048).max(1);
            let next_sector = pos.checked_div(bsz).unwrap_or(0).saturating_add(1).saturating_mul(bsz);
            if next_sector <= pos {
                break;
            }
            pos = next_sector;
            continue;
        }
        if rec_len < 34 || pos.saturating_add(rec_len) > buf.len() {
            break;
        }
        let rec = buf.get(pos..pos.saturating_add(rec_len)).unwrap_or_default();
        pos = pos.saturating_add(rec_len);

        let child_extent = u64::from(read_u32_le(rec, 2));
        let child_size = u64::from(read_u32_le(rec, 10));
        let flags = rec.get(25).copied().unwrap_or(0);
        let id_len = usize::from(rec.get(32).copied().unwrap_or(0));
        let Some(raw_id) = rec.get(33..33usize.saturating_add(id_len)) else {
            continue;
        };
        // Skip "." (0x00) and ".." (0x01).
        if raw_id == [0x00] || raw_id == [0x01] {
            continue;
        }
        let raw_name = String::from_utf8_lossy(raw_id);
        let clean_name = raw_name.split(';').next().unwrap_or(&raw_name).trim_end_matches('.');
        if clean_name.is_empty() {
            continue;
        }
        let full_name = if prefix.is_empty() { clean_name.to_owned() } else { format!("{prefix}/{clean_name}") };
        let is_directory = (flags & 0x02) != 0;
        let data_offset = child_extent.saturating_mul(block_size);
        let complete = gaps.is_present(data_offset, child_size);
        entries.push(ArchiveEntry {
            name: full_name.clone(),
            size: if is_directory { 0 } else { child_size },
            packed_size: (!is_directory).then_some(child_size),
            is_directory,
            encrypted: false,
            crc: None,
            offset: Some(data_offset),
            complete,
        });
        if is_directory {
            subdirs.push((child_extent, child_size, full_name));
        }
    }

    for (sub_ext, sub_len, sub_name) in subdirs {
        if *truncated {
            break;
        }
        walk_iso_dir(
            file,
            gaps,
            block_size,
            sub_ext,
            sub_len,
            &sub_name,
            depth.saturating_add(1),
            entries,
            partial,
            truncated,
        );
    }
}

fn find_signature_in_range(file: &mut File, start: u64, end: u64, sig: &[u8; 4]) -> Option<u64> {
    let mut pos = start;
    let mut buf = [0u8; 8192];
    while pos < end {
        let to_read = usize::try_from(end.saturating_sub(pos).min(buf.len() as u64)).unwrap_or(0);
        if to_read < 4 || file.seek(SeekFrom::Start(pos)).is_err() {
            return None;
        }
        let slice = buf.get_mut(..to_read)?;
        let n = file.read(slice).ok()?;
        if n < 4 {
            return None;
        }
        let valid = slice.get(..n)?;
        if let Some(found) = valid.windows(4).position(|w| w == sig) {
            return Some(pos.saturating_add(found as u64));
        }
        pos = pos.saturating_add(n.saturating_sub(3) as u64);
    }
    None
}

fn read_exact_array<const N: usize>(file: &mut File) -> io::Result<[u8; N]> {
    let mut buf = [0u8; N];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

pub(crate) fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    let b0 = bytes.get(offset).copied().unwrap_or(0);
    let b1 = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    u16::from_le_bytes([b0, b1])
}

pub(crate) fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    let b0 = bytes.get(offset).copied().unwrap_or(0);
    let b1 = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    let b2 = bytes.get(offset.saturating_add(2)).copied().unwrap_or(0);
    let b3 = bytes.get(offset.saturating_add(3)).copied().unwrap_or(0);
    u32::from_le_bytes([b0, b1, b2, b3])
}

fn read_u64_le(bytes: &[u8], offset: usize) -> u64 {
    let lo = u64::from(read_u32_le(bytes, offset));
    let hi = u64::from(read_u32_le(bytes, offset.saturating_add(4)));
    lo | (hi << 32)
}

pub(crate) fn read_vint(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for (idx, &b) in bytes.iter().take(10).enumerate() {
        value |= u64::from(b & 0x7F).checked_shl(shift)?;
        if (b & 0x80) == 0 {
            return Some((value, idx.saturating_add(1)));
        }
        shift = shift.saturating_add(7);
    }
    None
}

fn take_vint(bytes: &[u8], cur: &mut usize) -> Option<u64> {
    let (val, used) = read_vint(bytes.get(*cur..)?)?;
    *cur = cur.saturating_add(used);
    Some(val)
}
