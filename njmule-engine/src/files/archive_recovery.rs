// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Non-destructive archive recovery from partial (`.part`) or complete archives.
//!
//! Always writes to a freshly reserved `<stem>-rec.<ext>` copy inside the target folder and never
//! modifies the source `.part` file.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::files::archive_listing::{self, ArchiveKind, GapMap, read_u16_le, read_u32_le, read_vint};
use crate::security::path_sanitizer;

/// Summary of an archive recovery run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub output_path: PathBuf,
    pub file_name: String,
    pub kind: ArchiveKind,
    pub recovered_entries: usize,
    pub skipped_entries: usize,
    pub bytes_written: u64,
}

/// Builds a recovered copy `<stem>-rec.<ext>` in `target_dir` containing all intact entries from
/// `source_path` without ever modifying `source_path`.
pub fn recover_archive(
    source_path: &Path,
    target_dir: &Path,
    base_name: &str,
    file_size: u64,
    missing: &[(u64, u64)],
) -> Result<RecoveryReport, String> {
    let mut source = File::open(source_path).map_err(|e| format!("cannot open source archive: {e}"))?;
    let actual_len = source.metadata().map_err(|e| format!("cannot stat source archive: {e}"))?.len();
    let effective_size = if file_size > 0 { file_size } else { actual_len };
    let gaps = GapMap::new(effective_size, missing);
    let kind = archive_listing::detect_kind(&mut source, &gaps, base_name);

    if kind == ArchiveKind::Unknown || kind == ArchiveKind::SevenZip {
        return Err(format!("recovery is not supported for {} archives", kind.name()));
    }

    let candidate_name = recovered_file_name(base_name, kind);
    let output_path = path_sanitizer::reserve(target_dir, &candidate_name)
        .map_err(|e| format!("cannot reserve recovered output file: {e}"))?;
    let file_name = output_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(candidate_name);

    let result = (|| -> Result<(usize, usize, u64), String> {
        let mut out = File::create(&output_path).map_err(|e| format!("cannot write recovered file: {e}"))?;
        let stats = match kind {
            ArchiveKind::Zip => recover_zip(&mut source, &gaps, &mut out)?,
            ArchiveKind::Tar => recover_tar(&mut source, &gaps, &mut out)?,
            ArchiveKind::Rar => recover_rar(&mut source, &gaps, &mut out)?,
            ArchiveKind::Iso => recover_iso(&mut source, &gaps, &mut out)?,
            ArchiveKind::SevenZip | ArchiveKind::Unknown => unreachable!(),
        };
        out.flush().map_err(|e| format!("cannot flush recovered file: {e}"))?;
        Ok(stats)
    })();

    match result {
        Ok((recovered_entries, skipped_entries, bytes_written)) => {
            if recovered_entries == 0 && bytes_written == 0 {
                let _ = fs::remove_file(&output_path);
                return Err("no complete entries are available to recover yet".to_owned());
            }
            Ok(RecoveryReport { output_path, file_name, kind, recovered_entries, skipped_entries, bytes_written })
        }
        Err(err) => {
            let _ = fs::remove_file(&output_path);
            Err(err)
        }
    }
}

fn recovered_file_name(base_name: &str, kind: ArchiveKind) -> String {
    let trimmed = base_name.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") {
        let stem = trimmed.get(..trimmed.len().saturating_sub(7)).unwrap_or("archive");
        return format!("{stem}-rec.tar");
    }
    if lower.ends_with(".tgz") {
        let stem = trimmed.get(..trimmed.len().saturating_sub(4)).unwrap_or("archive");
        return format!("{stem}-rec.tar");
    }
    match trimmed.rfind('.').filter(|&dot| dot > 0) {
        Some(dot) => {
            let stem = trimmed.get(..dot).unwrap_or("archive");
            let ext = trimmed.get(dot.saturating_add(1)..).unwrap_or(kind.extension());
            format!("{stem}-rec.{ext}")
        }
        None => {
            let stem = if trimmed.is_empty() { "archive" } else { trimmed };
            format!("{stem}-rec.{}", kind.extension())
        }
    }
}

struct RecoveredZipEntry {
    version_needed: u16,
    flags: u16,
    method: u16,
    mod_time: u16,
    mod_date: u16,
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
    name_bytes: Vec<u8>,
    local_offset: u32,
}

fn recover_zip(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    // Discover entries via local headers across downloaded ranges, copy intact entries verbatim,
    // and emit a fresh Central Directory + EOCD so the recovered ZIP is valid even when the
    // original Central Directory was missing.
    let listing = archive_listing::scan_zip_local_headers(source, gaps);
    let mut cd_entries: Vec<RecoveredZipEntry> = Vec::new();
    let mut skipped = 0usize;
    let mut out_offset = 0u64;

    for entry in &listing.entries {
        let Some(src_offset) = entry.offset else {
            skipped = skipped.saturating_add(1);
            continue;
        };
        if !entry.complete {
            skipped = skipped.saturating_add(1);
            continue;
        }
        source.seek(SeekFrom::Start(src_offset)).map_err(|e| e.to_string())?;
        let mut hdr = [0u8; 30];
        if source.read_exact(&mut hdr).is_err() || hdr.get(0..4) != Some(b"PK\x03\x04") {
            skipped = skipped.saturating_add(1);
            continue;
        }
        let version_needed = read_u16_le(&hdr, 4);
        let flags = read_u16_le(&hdr, 6);
        let method = read_u16_le(&hdr, 8);
        let mod_time = read_u16_le(&hdr, 10);
        let mod_date = read_u16_le(&hdr, 12);
        let crc = read_u32_le(&hdr, 14);
        let comp_size = read_u32_le(&hdr, 18);
        let uncomp_size = read_u32_le(&hdr, 22);
        let name_len = usize::from(read_u16_le(&hdr, 26));
        let extra_len = usize::from(read_u16_le(&hdr, 28));
        if (flags & 0x0008) != 0 {
            skipped = skipped.saturating_add(1);
            continue;
        }
        let Ok(local_offset) = u32::try_from(out_offset) else {
            skipped = skipped.saturating_add(1);
            continue;
        };

        let mut name_bytes = vec![0u8; name_len];
        let mut extra_bytes = vec![0u8; extra_len];
        if source.read_exact(&mut name_bytes).is_err() || source.read_exact(&mut extra_bytes).is_err() {
            skipped = skipped.saturating_add(1);
            continue;
        }
        out.write_all(&hdr).map_err(|e| e.to_string())?;
        out.write_all(&name_bytes).map_err(|e| e.to_string())?;
        out.write_all(&extra_bytes).map_err(|e| e.to_string())?;
        copy_exact_len(source, out, u64::from(comp_size)).map_err(|e| e.to_string())?;
        out_offset = out_offset
            .saturating_add(30)
            .saturating_add(name_len as u64)
            .saturating_add(extra_len as u64)
            .saturating_add(u64::from(comp_size));
        cd_entries.push(RecoveredZipEntry {
            version_needed,
            flags,
            method,
            mod_time,
            mod_date,
            crc,
            comp_size,
            uncomp_size,
            name_bytes,
            local_offset,
        });
    }

    if cd_entries.is_empty() {
        return Ok((0, skipped, 0));
    }

    let cd_start = out_offset;
    for rec in &cd_entries {
        let name_len = u16::try_from(rec.name_bytes.len()).unwrap_or(0);
        let mut cd = Vec::with_capacity(46usize.saturating_add(rec.name_bytes.len()));
        cd.extend_from_slice(b"PK\x01\x02");
        cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
        cd.extend_from_slice(&rec.version_needed.to_le_bytes());
        cd.extend_from_slice(&rec.flags.to_le_bytes());
        cd.extend_from_slice(&rec.method.to_le_bytes());
        cd.extend_from_slice(&rec.mod_time.to_le_bytes());
        cd.extend_from_slice(&rec.mod_date.to_le_bytes());
        cd.extend_from_slice(&rec.crc.to_le_bytes());
        cd.extend_from_slice(&rec.comp_size.to_le_bytes());
        cd.extend_from_slice(&rec.uncomp_size.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // extra len
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        cd.extend_from_slice(&rec.local_offset.to_le_bytes());
        cd.extend_from_slice(&rec.name_bytes);
        out.write_all(&cd).map_err(|e| e.to_string())?;
        out_offset = out_offset.saturating_add(cd.len() as u64);
    }

    let cd_size = u32::try_from(out_offset.saturating_sub(cd_start)).unwrap_or(u32::MAX);
    let cd_offset_u32 = u32::try_from(cd_start).unwrap_or(u32::MAX);
    let entry_count = u16::try_from(cd_entries.len()).unwrap_or(u16::MAX);
    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(b"PK\x05\x06");
    eocd.extend_from_slice(&0u16.to_le_bytes()); // disk number
    eocd.extend_from_slice(&0u16.to_le_bytes()); // disk with cd
    eocd.extend_from_slice(&entry_count.to_le_bytes());
    eocd.extend_from_slice(&entry_count.to_le_bytes());
    eocd.extend_from_slice(&cd_size.to_le_bytes());
    eocd.extend_from_slice(&cd_offset_u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out.write_all(&eocd).map_err(|e| e.to_string())?;
    out_offset = out_offset.saturating_add(eocd.len() as u64);

    Ok((cd_entries.len(), skipped, out_offset))
}

fn recover_tar(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    let mut pos = 0u64;
    let mut recovered = 0usize;
    let mut skipped = 0usize;
    let mut written = 0u64;

    while pos.saturating_add(512) <= gaps.file_size() {
        if !gaps.is_present(pos, 512) {
            break;
        }
        source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut hdr = [0u8; 512];
        if source.read_exact(&mut hdr).is_err() {
            break;
        }
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let size = parse_tar_octal(hdr.get(124..136).unwrap_or_default());
        let padded_data = size.saturating_add(511) & !511u64;
        let total = 512u64.saturating_add(padded_data);
        if !gaps.is_present(pos, total) {
            skipped = skipped.saturating_add(1);
            pos = pos.saturating_add(total);
            continue;
        }
        out.write_all(&hdr).map_err(|e| e.to_string())?;
        copy_exact_len(source, out, padded_data).map_err(|e| e.to_string())?;
        written = written.saturating_add(total);
        recovered = recovered.saturating_add(1);
        pos = pos.saturating_add(total);
    }

    if recovered > 0 {
        let eof = [0u8; 1024];
        out.write_all(&eof).map_err(|e| e.to_string())?;
        written = written.saturating_add(1024);
    }
    Ok((recovered, skipped, written))
}

fn parse_tar_octal(field: &[u8]) -> u64 {
    let mut val = 0u64;
    for &b in field {
        if b == 0 || b == b' ' {
            if val > 0 {
                break;
            }
            continue;
        }
        if (b'0'..=b'7').contains(&b) {
            val = val.saturating_mul(8).saturating_add(u64::from(b.saturating_sub(b'0')));
        }
    }
    val
}

fn recover_rar(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    if !gaps.is_present(0, 8) {
        return Ok((0, 0, 0));
    }
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut sig = [0u8; 8];
    source.read_exact(&mut sig).map_err(|e| e.to_string())?;
    if sig.starts_with(b"Rar!\x1A\x07\x01\x00") {
        recover_rar5(source, gaps, out)
    } else if sig.starts_with(b"Rar!\x1A\x07\x00") {
        recover_rar4(source, gaps, out)
    } else {
        Ok((0, 0, 0))
    }
}

fn recover_rar4(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    let sig = b"Rar!\x1A\x07\x00";
    out.write_all(sig).map_err(|e| e.to_string())?;
    let mut written = sig.len() as u64;
    let mut pos = 7u64;
    let mut recovered = 0usize;
    let mut skipped = 0usize;

    while pos.saturating_add(7) <= gaps.file_size() {
        if !gaps.is_present(pos, 7) {
            break;
        }
        source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut base = [0u8; 7];
        if source.read_exact(&mut base).is_err() {
            break;
        }
        let head_type = base[2];
        let flags = read_u16_le(&base, 3);
        let head_size = u64::from(read_u16_le(&base, 5));
        if head_size < 7 || !gaps.is_present(pos, head_size) {
            break;
        }
        let mut add_size = 0u64;
        if ((flags & 0x8000) != 0 || head_type == 0x74) && head_size >= 11 {
            let mut sz = [0u8; 4];
            if source.read_exact(&mut sz).is_ok() {
                add_size = u64::from(u32::from_le_bytes(sz));
            }
        }
        let span = head_size.saturating_add(add_size);
        if head_type == 0x7B {
            source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
            copy_exact_len(source, out, head_size).map_err(|e| e.to_string())?;
            written = written.saturating_add(head_size);
            break;
        }
        if head_type == 0x73 {
            // Main archive header.
            source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
            copy_exact_len(source, out, span).map_err(|e| e.to_string())?;
            written = written.saturating_add(span);
        } else if head_type == 0x74 {
            if gaps.is_present(pos, span) {
                source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
                copy_exact_len(source, out, span).map_err(|e| e.to_string())?;
                written = written.saturating_add(span);
                recovered = recovered.saturating_add(1);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
        if span == 0 {
            break;
        }
        pos = pos.saturating_add(span);
    }

    if recovered == 0 {
        return Ok((0, skipped, 0));
    }
    Ok((recovered, skipped, written))
}

fn recover_rar5(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    let sig = b"Rar!\x1A\x07\x01\x00";
    out.write_all(sig).map_err(|e| e.to_string())?;
    let mut written = sig.len() as u64;
    let mut pos = 8u64;
    let mut recovered = 0usize;
    let mut skipped = 0usize;

    while pos.saturating_add(6) <= gaps.file_size() {
        let avail = gaps.contiguous_from(pos);
        if avail < 6 {
            break;
        }
        source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let probe_len = usize::try_from(avail.min(64)).unwrap_or(64);
        let mut probe = vec![0u8; probe_len];
        if source.read_exact(&mut probe).is_err() {
            break;
        }
        let Some((header_size, size_bytes)) = read_vint(probe.get(4..).unwrap_or_default()) else {
            break;
        };
        let total_header = 4u64.saturating_add(size_bytes as u64).saturating_add(header_size);
        if header_size == 0 || header_size > 1024 * 1024 || !gaps.is_present(pos, total_header) {
            break;
        }
        let mut cur = 4usize.saturating_add(size_bytes);
        let (header_type, u1) = match read_vint(probe.get(cur..).unwrap_or_default()) {
            Some(v) => v,
            None => break,
        };
        cur = cur.saturating_add(u1);
        let (header_flags, u2) = match read_vint(probe.get(cur..).unwrap_or_default()) {
            Some(v) => v,
            None => break,
        };
        cur = cur.saturating_add(u2);
        if (header_flags & 0x0001) != 0
            && let Some((_, u3)) = read_vint(probe.get(cur..).unwrap_or_default())
        {
            cur = cur.saturating_add(u3);
        }
        let data_size = if (header_flags & 0x0002) != 0 {
            read_vint(probe.get(cur..).unwrap_or_default()).map_or(0, |(v, _)| v)
        } else {
            0
        };
        let span = total_header.saturating_add(data_size);
        if header_type == 1 || header_type == 5 {
            source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
            copy_exact_len(source, out, span).map_err(|e| e.to_string())?;
            written = written.saturating_add(span);
            if header_type == 5 {
                break;
            }
        } else if header_type == 2 {
            if gaps.is_present(pos, span) {
                source.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
                copy_exact_len(source, out, span).map_err(|e| e.to_string())?;
                written = written.saturating_add(span);
                recovered = recovered.saturating_add(1);
            } else {
                skipped = skipped.saturating_add(1);
            }
        }
        if span == 0 {
            break;
        }
        pos = pos.saturating_add(span);
    }

    if recovered == 0 {
        return Ok((0, skipped, 0));
    }
    Ok((recovered, skipped, written))
}

fn recover_iso(source: &mut File, gaps: &GapMap, out: &mut File) -> Result<(usize, usize, u64), String> {
    // Copy downloaded regions up to the highest downloaded byte, zero-filling any missing gaps,
    // so ISO tools can extract every intact file without touching the `.part` file.
    let present = gaps.present_ranges();
    let Some(&(_, highest)) = present.last() else {
        return Ok((0, 0, 0));
    };
    let mut cursor = 0u64;
    let zeros = [0u8; 65_536];
    for &(start, end) in &present {
        while cursor < start {
            let gap_chunk = usize::try_from(start.saturating_sub(cursor).min(zeros.len() as u64)).unwrap_or(0);
            if let Some(z) = zeros.get(..gap_chunk) {
                out.write_all(z).map_err(|e| e.to_string())?;
            }
            cursor = cursor.saturating_add(gap_chunk as u64);
        }
        source.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
        copy_exact_len(source, out, end.saturating_sub(start)).map_err(|e| e.to_string())?;
        cursor = end;
    }
    Ok((present.len(), 0, highest))
}

fn copy_exact_len(source: &mut File, out: &mut File, mut remaining: u64) -> io::Result<()> {
    let mut buf = [0u8; 65_536];
    while remaining > 0 {
        let want = usize::try_from(remaining.min(buf.len() as u64)).unwrap_or(0);
        let Some(slice) = buf.get_mut(..want) else {
            break;
        };
        source.read_exact(slice)?;
        out.write_all(slice)?;
        remaining = remaining.saturating_sub(want as u64);
    }
    Ok(())
}
