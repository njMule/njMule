// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure-Rust media metadata extractor gated by [`container_sniffer`] with a strict 2 MiB I/O
//! budget per file and an in-memory cache keyed by `(path, len, modified)`.
//!
//! Extracts container, duration, bitrate, video/audio codecs, resolution, sample rate, channel
//! count, and basic tags (title, artist, album) for MP4/MOV/M4A, Matroska/WebM, AVI, FLAC, WAV,
//! MP3 and Ogg (Vorbis/Opus).

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::api::search_result::Media;
use crate::files::container_sniffer::{self, DetectedContainer, SNIFF_PREFIX};

/// Hard cap on total bytes read from disk while inspecting a single media file (2 MiB).
pub const MAX_READ_BUDGET: usize = 2 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 2048;

/// Extracted media metadata for a shared file or download.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub container: String,
    pub duration_secs: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl MediaInfo {
    fn with_container(container: DetectedContainer) -> Self {
        Self { container: container.name().to_owned(), ..Self::default() }
    }

    /// The details other clients search by: of a film its picture counts.
    pub fn published(&self) -> Media {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        Media::new(
            &text(&self.artist),
            &text(&self.album),
            &text(&self.title),
            self.duration_secs.unwrap_or(0),
            self.bitrate_kbps.unwrap_or(0),
            self.video_codec.as_ref().or(self.audio_codec.as_ref()).map_or("", String::as_str),
        )
    }

    fn fill_average_bitrate(&mut self, file_size: u64) {
        if self.bitrate_kbps.is_none()
            && let Some(secs) = self.duration_secs
            && let Some(kbps) = file_size.saturating_mul(8).checked_div(u64::from(secs).saturating_mul(1000))
            && kbps > 0
        {
            self.bitrate_kbps = u32::try_from(kbps).ok();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

/// Bounded in-memory cache of [`MediaInfo`] extractions keyed by file path, length and mtime.
#[derive(Default)]
pub struct MediaCache {
    entries: Mutex<HashMap<CacheKey, Option<MediaInfo>>>,
}

impl MediaCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns cached metadata or extracts it on disk (respecting [`MAX_READ_BUDGET`]).
    pub fn inspect(&self, path: &Path) -> io::Result<Option<MediaInfo>> {
        let meta = std::fs::metadata(path)?;
        let key = CacheKey { path: path.to_path_buf(), len: meta.len(), modified: meta.modified().ok() };
        if let Ok(guard) = self.entries.lock()
            && let Some(cached) = guard.get(&key)
        {
            return Ok(cached.clone());
        }
        let extracted = extract(path)?;
        if let Ok(mut guard) = self.entries.lock() {
            if guard.len() >= MAX_CACHE_ENTRIES {
                guard.clear();
            }
            guard.insert(key, extracted.clone());
        }
        Ok(extracted)
    }
}

/// Reader wrapper that enforces a hard byte-read budget so malformed files never cause unbounded I/O.
struct BudgetFile {
    file: File,
    file_size: u64,
    remaining_budget: usize,
}

impl BudgetFile {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let file_size = file.metadata()?.len();
        Ok(Self { file, file_size, remaining_budget: MAX_READ_BUDGET })
    }

    fn seek(&mut self, offset: u64) -> io::Result<u64> {
        self.file.seek(SeekFrom::Start(offset))
    }

    fn read_at(&mut self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        if offset >= self.file_size || len == 0 || self.remaining_budget == 0 {
            return Ok(Vec::new());
        }
        let avail = usize::try_from(self.file_size.saturating_sub(offset)).unwrap_or(usize::MAX);
        let want = len.min(avail).min(self.remaining_budget);
        if want == 0 {
            return Ok(Vec::new());
        }
        self.seek(offset)?;
        let mut buf = vec![0u8; want];
        let mut filled = 0usize;
        while filled < want {
            let Some(slot) = buf.get_mut(filled..want) else {
                break;
            };
            let n = self.file.read(slot)?;
            if n == 0 {
                break;
            }
            filled = filled.saturating_add(n);
        }
        buf.truncate(filled);
        self.remaining_budget = self.remaining_budget.saturating_sub(filled);
        Ok(buf)
    }
}

/// Extracts media metadata from `path`, returning `Ok(None)` when [`container_sniffer`] does not
/// classify the leading bytes as a supported media container.
pub fn extract(path: &Path) -> io::Result<Option<MediaInfo>> {
    let mut reader = BudgetFile::open(path)?;
    let prefix = reader.read_at(0, SNIFF_PREFIX)?;
    let container = container_sniffer::detect_container(&prefix);
    if !container.is_media() {
        return Ok(None);
    }

    let mut info = MediaInfo::with_container(container);
    match container {
        DetectedContainer::Mp4 => parse_mp4(&mut reader, &mut info),
        DetectedContainer::Mkv => parse_mkv(&mut reader, &mut info),
        DetectedContainer::Avi => parse_avi(&mut reader, &mut info),
        DetectedContainer::Flac => parse_flac(&mut reader, &mut info),
        DetectedContainer::Wav => parse_wav(&mut reader, &mut info),
        DetectedContainer::Mp3 => parse_mp3(&mut reader, &mut info),
        DetectedContainer::Ogg => parse_ogg(&mut reader, &mut info),
        _ => {}
    }
    info.fill_average_bitrate(reader.file_size);
    Ok(Some(info))
}

// ---------------------------------------------------------------------------
// MP4 / ISO BMFF
// ---------------------------------------------------------------------------

fn parse_mp4(reader: &mut BudgetFile, info: &mut MediaInfo) {
    let mut offset = 0u64;
    let mut steps = 0usize;
    while offset.saturating_add(8) <= reader.file_size && steps < 128 {
        steps = steps.saturating_add(1);
        let Ok(hdr) = reader.read_at(offset, 16) else {
            break;
        };
        if hdr.len() < 8 {
            break;
        }
        let raw_size = u64::from(be_u32(&hdr, 0));
        let box_type = hdr.get(4..8).unwrap_or_default();
        let (box_size, header_len) = if raw_size == 1 && hdr.len() >= 16 {
            (be_u64(&hdr, 8), 16u64)
        } else if raw_size == 0 {
            (reader.file_size.saturating_sub(offset), 8u64)
        } else {
            (raw_size, 8u64)
        };
        if box_size < header_len {
            break;
        }
        if box_type == b"moov" {
            let payload_len = usize::try_from(box_size.saturating_sub(header_len)).unwrap_or(MAX_READ_BUDGET);
            if let Ok(moov) = reader.read_at(offset.saturating_add(header_len), payload_len.min(MAX_READ_BUDGET)) {
                parse_mp4_boxes(&moov, info, 0);
            }
            break;
        }
        offset = offset.saturating_add(box_size);
    }
}

fn parse_mp4_boxes(data: &[u8], info: &mut MediaInfo, depth: usize) {
    if depth > 8 {
        return;
    }
    let mut pos = 0usize;
    while pos.saturating_add(8) <= data.len() {
        let raw_size = usize::try_from(be_u32(data, pos)).unwrap_or(0);
        let box_type = data.get(pos.saturating_add(4)..pos.saturating_add(8)).unwrap_or_default();
        let (box_size, hdr_len) = if raw_size == 0 {
            (data.len().saturating_sub(pos), 8usize)
        } else if raw_size == 1 && pos.saturating_add(16) <= data.len() {
            (usize::try_from(be_u64(data, pos.saturating_add(8))).unwrap_or(0), 16usize)
        } else {
            (raw_size, 8usize)
        };
        if box_size < hdr_len || pos.saturating_add(box_size) > data.len() {
            break;
        }
        let body = data.get(pos.saturating_add(hdr_len)..pos.saturating_add(box_size)).unwrap_or_default();
        match box_type {
            b"mvhd" => parse_mp4_mvhd(body, info),
            b"stsd" => parse_mp4_stsd(body, info),
            b"trak" | b"mdia" | b"minf" | b"stbl" | b"udta" | b"ilst" => {
                parse_mp4_boxes(body, info, depth.saturating_add(1));
            }
            b"meta" => {
                if let Some(inner) = body.get(4..) {
                    parse_mp4_boxes(inner, info, depth.saturating_add(1));
                }
            }
            b"\xA9nam" => set_if_none(&mut info.title, extract_mp4_ilst_text(body)),
            b"\xA9ART" => set_if_none(&mut info.artist, extract_mp4_ilst_text(body)),
            b"\xA9alb" => set_if_none(&mut info.album, extract_mp4_ilst_text(body)),
            _ => {}
        }
        pos = pos.saturating_add(box_size);
    }
}

fn parse_mp4_mvhd(body: &[u8], info: &mut MediaInfo) {
    let version = body.first().copied().unwrap_or(0);
    let (timescale, duration) = if version == 1 && body.len() >= 32 {
        (u64::from(be_u32(body, 20)), be_u64(body, 24))
    } else if body.len() >= 20 {
        (u64::from(be_u32(body, 12)), u64::from(be_u32(body, 16)))
    } else {
        return;
    };
    if let Some(secs) = duration.checked_div(timescale)
        && let Ok(s) = u32::try_from(secs)
    {
        info.duration_secs = Some(s);
    }
}

fn parse_mp4_stsd(body: &[u8], info: &mut MediaInfo) {
    if body.len() < 16 {
        return;
    }
    let entry_size = usize::try_from(be_u32(body, 8)).unwrap_or(0);
    if entry_size < 16 || 8usize.saturating_add(entry_size) > body.len() {
        return;
    }
    let entry = body.get(8..8usize.saturating_add(entry_size)).unwrap_or_default();
    let fourcc = entry.get(4..8).unwrap_or_default();
    match fourcc {
        b"avc1" | b"avc3" => set_video_entry(info, "H.264", entry),
        b"hvc1" | b"hev1" => set_video_entry(info, "HEVC", entry),
        b"av01" => set_video_entry(info, "AV1", entry),
        b"vp09" => set_video_entry(info, "VP9", entry),
        b"mp4v" => set_video_entry(info, "MPEG-4", entry),
        b"mp4a" => set_audio_entry(info, "AAC", entry),
        b"Opus" => set_audio_entry(info, "Opus", entry),
        b"fLaC" => set_audio_entry(info, "FLAC", entry),
        b"ac-3" => set_audio_entry(info, "AC-3", entry),
        b"ec-3" => set_audio_entry(info, "E-AC-3", entry),
        _ => {}
    }
}

fn set_video_entry(info: &mut MediaInfo, codec: &str, entry: &[u8]) {
    if info.video_codec.is_none() {
        info.video_codec = Some(codec.to_owned());
    }
    if entry.len() >= 36 {
        let w = u32::from(be_u16(entry, 32));
        let h = u32::from(be_u16(entry, 34));
        if w > 0 && h > 0 && info.width.is_none() {
            info.width = Some(w);
            info.height = Some(h);
        }
    }
}

fn set_audio_entry(info: &mut MediaInfo, codec: &str, entry: &[u8]) {
    if info.audio_codec.is_none() {
        info.audio_codec = Some(codec.to_owned());
    }
    if entry.len() >= 36 {
        let channels = be_u16(entry, 24);
        let rate = be_u32(entry, 32) >> 16;
        if channels > 0 && info.channels.is_none() {
            info.channels = Some(channels);
        }
        if rate > 0 && info.sample_rate.is_none() {
            info.sample_rate = Some(rate);
        }
    }
}

fn extract_mp4_ilst_text(body: &[u8]) -> Option<String> {
    if body.len() < 16 || body.get(4..8) != Some(b"data") {
        return None;
    }
    let data_size = usize::try_from(be_u32(body, 0)).unwrap_or(0);
    let end = data_size.min(body.len());
    let text_bytes = body.get(16..end)?;
    clean_tag_string(text_bytes)
}

// ---------------------------------------------------------------------------
// Matroska / WebM (EBML)
// ---------------------------------------------------------------------------

fn parse_mkv(reader: &mut BudgetFile, info: &mut MediaInfo) {
    // Matroska Info & Tracks headers normally appear within the first 512 KiB.
    let Ok(buf) = reader.read_at(0, 512 * 1024) else {
        return;
    };
    let mut segment = Segment { timestamp_scale: 1_000_000, ..Segment::default() };
    parse_ebml(&buf, info, &mut segment, 0);
    // Many writers put the tags after the media, and tell where at the start.
    if !segment.has_tags
        && let Some(at) = segment.tags_at
        && let Ok(tail) = reader.read_at(at.saturating_add(segment.start), MAX_MKV_TAGS)
        && let Some((MKV_TAGS, tags)) = ebml_elements(&tail).next()
    {
        parse_mkv_tags(tags, info);
    }
    if let Some(dur) = segment.raw_duration {
        let secs = (dur * (segment.timestamp_scale as f64) / 1_000_000_000.0).round();
        if secs.is_finite() && secs >= 0.0 && secs <= f64::from(u32::MAX) {
            info.duration_secs = Some(secs as u32);
        }
    }
}

const MKV_TAGS: u32 = 0x1254_C367;
/// The most of the tags that is read.
const MAX_MKV_TAGS: usize = 256 * 1024;

// What the start of a Matroska segment tells of the rest.
#[derive(Default)]
struct Segment {
    // Where its content starts in the file, which its positions count from.
    start: u64,
    timestamp_scale: u64,
    raw_duration: Option<f64>,
    tags_at: Option<u64>,
    has_tags: bool,
}

// The elements of `data`, each with its content, cut where the data ends.
fn ebml_elements(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let (id, id_len) = read_ebml_id(rest)?;
        let (size, size_len, unknown) = read_ebml_size(rest.get(id_len..)?)?;
        let content = rest.get(id_len.saturating_add(size_len)..)?;
        let length = if unknown { content.len() } else { usize::try_from(size).unwrap_or(usize::MAX) };
        let (content, after) = content.split_at(length.min(content.len()));
        rest = after;
        Some((id, content))
    })
}

fn element(data: &[u8], wanted: u32) -> Option<&[u8]> {
    ebml_elements(data).find(|(id, _)| *id == wanted).map(|(_, content)| content)
}

// The names tell the artist and the album; a title is the album's where the tags of a track are told apart from it.
fn parse_mkv_tags(data: &[u8], info: &mut MediaInfo) {
    const TAG: u32 = 0x7373;
    const TARGETS: u32 = 0x63C0;
    const TARGET_TYPE_VALUE: u32 = 0x68CA;
    const SIMPLE_TAG: u32 = 0x67C8;
    const TAG_NAME: u32 = 0x45A3;
    const TAG_STRING: u32 = 0x4487;
    const ALBUM: u64 = 50;
    const TRACK: u64 = 30;

    let tags: Vec<(u64, String, &[u8])> = ebml_elements(data)
        .filter(|(id, _)| *id == TAG)
        .flat_map(|(_, tag)| {
            let level = element(tag, TARGETS).and_then(|targets| element(targets, TARGET_TYPE_VALUE));
            let level = level.map_or(ALBUM, read_be_uint);
            ebml_elements(tag).filter(|(id, _)| *id == SIMPLE_TAG).filter_map(move |(_, simple)| {
                let name = String::from_utf8_lossy(element(simple, TAG_NAME)?).to_ascii_uppercase();
                Some((level, name, element(simple, TAG_STRING)?))
            })
        })
        .collect();
    let has_track_title = tags.iter().any(|(level, name, _)| *level == TRACK && name == "TITLE");
    for (level, name, value) in &tags {
        let field = match name.as_str() {
            "ARTIST" => &mut info.artist,
            "ALBUM" => &mut info.album,
            "TITLE" if *level == ALBUM && has_track_title => &mut info.album,
            "TITLE" if *level == ALBUM || *level == TRACK => &mut info.title,
            _ => continue,
        };
        set_if_none(field, clean_tag_string(value));
    }
}

// Where the head of a segment says that its tags are.
fn mkv_tags_position(seek_head: &[u8]) -> Option<u64> {
    const SEEK: u32 = 0x4DBB;
    const SEEK_ID: u32 = 0x53AB;
    const SEEK_POSITION: u32 = 0x53AC;
    ebml_elements(seek_head)
        .filter(|(id, _)| *id == SEEK)
        .find(|(_, seek)| element(seek, SEEK_ID).is_some_and(|id| read_be_uint(id) == u64::from(MKV_TAGS)))
        .and_then(|(_, seek)| element(seek, SEEK_POSITION))
        .map(read_be_uint)
}

fn parse_ebml(data: &[u8], info: &mut MediaInfo, segment: &mut Segment, depth: usize) {
    if depth > 6 {
        return;
    }
    let mut pos = 0usize;
    while pos < data.len() {
        let Some((id, id_len)) = read_ebml_id(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(id_len);
        let Some((size, sz_len, unknown)) = read_ebml_size(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(sz_len);
        let end = if unknown {
            data.len()
        } else {
            let sz = usize::try_from(size).unwrap_or(data.len());
            pos.saturating_add(sz).min(data.len())
        };
        let payload = data.get(pos..end).unwrap_or_default();

        match id {
            // Segment (0x18538067), Info (0x1549A966), Tracks (0x1654AE6B)
            0x1853_8067 | 0x1549_A966 | 0x1654_AE6B => {
                if id == 0x1853_8067 {
                    segment.start = u64::try_from(pos).unwrap_or(0);
                }
                parse_ebml(payload, info, segment, depth.saturating_add(1));
            }
            // SeekHead (0x114D9B74)
            0x114D_9B74 => segment.tags_at = segment.tags_at.or_else(|| mkv_tags_position(payload)),
            MKV_TAGS => {
                segment.has_tags = true;
                parse_mkv_tags(payload, info);
            }
            // TrackEntry (0xAE)
            0xAE => parse_mkv_track(payload, info),
            // TimestampScale (0x2AD7B1)
            0x002A_D7B1 => {
                let scale = read_be_uint(payload);
                if scale > 0 {
                    segment.timestamp_scale = scale;
                }
            }
            // Duration (0x4489)
            0x4489 => {
                segment.raw_duration = read_be_float(payload);
            }
            // Title (0x7BA9)
            0x7BA9 => set_if_none(&mut info.title, clean_tag_string(payload)),
            // Cluster (0x1F43B675) — media payload begins, stop scanning.
            0x1F43_B675 => break,
            _ => {}
        }
        if unknown {
            break;
        }
        pos = end;
    }
}

fn parse_mkv_track(data: &[u8], info: &mut MediaInfo) {
    let mut track_type = 0u64;
    let mut codec_id = String::new();
    let mut width = 0u32;
    let mut height = 0u32;
    let mut sample_rate = 0u32;
    let mut channels = 0u16;

    let mut pos = 0usize;
    while pos < data.len() {
        let Some((id, id_len)) = read_ebml_id(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(id_len);
        let Some((size, sz_len, _)) = read_ebml_size(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(sz_len);
        let end = pos.saturating_add(usize::try_from(size).unwrap_or(0)).min(data.len());
        let payload = data.get(pos..end).unwrap_or_default();
        match id {
            0x83 => track_type = read_be_uint(payload),
            0x86 => codec_id = String::from_utf8_lossy(payload).trim().to_owned(),
            0xE0 => parse_mkv_video(payload, &mut width, &mut height),
            0xE1 => parse_mkv_audio(payload, &mut sample_rate, &mut channels),
            _ => {}
        }
        pos = end;
    }

    let pretty = normalize_mkv_codec(&codec_id);
    if track_type == 1 {
        if info.video_codec.is_none() && !pretty.is_empty() {
            info.video_codec = Some(pretty);
        }
        if width > 0 && height > 0 && info.width.is_none() {
            info.width = Some(width);
            info.height = Some(height);
        }
    } else if track_type == 2 {
        if info.audio_codec.is_none() && !pretty.is_empty() {
            info.audio_codec = Some(pretty);
        }
        if sample_rate > 0 && info.sample_rate.is_none() {
            info.sample_rate = Some(sample_rate);
        }
        if channels > 0 && info.channels.is_none() {
            info.channels = Some(channels);
        }
    }
}

fn parse_mkv_video(data: &[u8], width: &mut u32, height: &mut u32) {
    let mut pos = 0usize;
    while pos < data.len() {
        let Some((id, id_len)) = read_ebml_id(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(id_len);
        let Some((size, sz_len, _)) = read_ebml_size(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(sz_len);
        let end = pos.saturating_add(usize::try_from(size).unwrap_or(0)).min(data.len());
        let payload = data.get(pos..end).unwrap_or_default();
        if id == 0xB0 {
            *width = u32::try_from(read_be_uint(payload)).unwrap_or(0);
        } else if id == 0xBA {
            *height = u32::try_from(read_be_uint(payload)).unwrap_or(0);
        }
        pos = end;
    }
}

fn parse_mkv_audio(data: &[u8], sample_rate: &mut u32, channels: &mut u16) {
    let mut pos = 0usize;
    while pos < data.len() {
        let Some((id, id_len)) = read_ebml_id(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(id_len);
        let Some((size, sz_len, _)) = read_ebml_size(data.get(pos..).unwrap_or_default()) else {
            break;
        };
        pos = pos.saturating_add(sz_len);
        let end = pos.saturating_add(usize::try_from(size).unwrap_or(0)).min(data.len());
        let payload = data.get(pos..end).unwrap_or_default();
        if id == 0xB5
            && let Some(freq) = read_be_float(payload)
            && freq.is_finite()
            && freq > 0.0
            && freq <= f64::from(u32::MAX)
        {
            *sample_rate = freq.round() as u32;
        } else if id == 0x9F {
            *channels = u16::try_from(read_be_uint(payload)).unwrap_or(0);
        }
        pos = end;
    }
}

fn normalize_mkv_codec(id: &str) -> String {
    match id {
        "V_MPEG4/ISO/AVC" => "H.264".to_owned(),
        "V_MPEGH/ISO/HEVC" => "HEVC".to_owned(),
        "V_VP8" => "VP8".to_owned(),
        "V_VP9" => "VP9".to_owned(),
        "V_AV1" => "AV1".to_owned(),
        "A_OPUS" => "Opus".to_owned(),
        "A_VORBIS" => "Vorbis".to_owned(),
        "A_AAC" | "A_AAC/MPEG4/LC" => "AAC".to_owned(),
        "A_AC3" => "AC-3".to_owned(),
        "A_EAC3" => "E-AC-3".to_owned(),
        "A_DTS" => "DTS".to_owned(),
        "A_FLAC" => "FLAC".to_owned(),
        "A_MPEG/L3" => "MP3".to_owned(),
        other => other.to_owned(),
    }
}

fn read_ebml_id(bytes: &[u8]) -> Option<(u32, usize)> {
    let first = *bytes.first()?;
    if first == 0 {
        return None;
    }
    let width = usize::try_from(first.leading_zeros()).ok()?.saturating_add(1);
    if width > 4 || bytes.len() < width {
        return None;
    }
    let mut val = 0u32;
    for &b in bytes.get(..width)? {
        val = (val << 8) | u32::from(b);
    }
    Some((val, width))
}

fn read_ebml_size(bytes: &[u8]) -> Option<(u64, usize, bool)> {
    let first = *bytes.first()?;
    if first == 0 {
        return None;
    }
    let width = usize::try_from(first.leading_zeros()).ok()?.saturating_add(1);
    if width > 8 || bytes.len() < width {
        return None;
    }
    let mask = 0xFFu8.checked_shr(u32::try_from(width).ok()?).unwrap_or(0);
    let mut val = u64::from(first & mask);
    let mut all_ones = (first & mask) == mask;
    for &b in bytes.get(1..width)? {
        val = (val << 8) | u64::from(b);
        if b != 0xFF {
            all_ones = false;
        }
    }
    Some((val, width, all_ones))
}

fn read_be_uint(bytes: &[u8]) -> u64 {
    let mut val = 0u64;
    for &b in bytes.iter().take(8) {
        val = (val << 8) | u64::from(b);
    }
    val
}

fn read_be_float(bytes: &[u8]) -> Option<f64> {
    if bytes.len() == 4 {
        let arr = <[u8; 4]>::try_from(bytes).ok()?;
        Some(f64::from(f32::from_be_bytes(arr)))
    } else if bytes.len() == 8 {
        let arr = <[u8; 8]>::try_from(bytes).ok()?;
        Some(f64::from_be_bytes(arr))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// AVI (RIFF)
// ---------------------------------------------------------------------------

fn parse_avi(reader: &mut BudgetFile, info: &mut MediaInfo) {
    let Ok(buf) = reader.read_at(0, 128 * 1024) else {
        return;
    };
    if buf.len() < 12 || buf.get(0..4) != Some(b"RIFF") || buf.get(8..12) != Some(b"AVI ") {
        return;
    }
    let mut last_stream: Option<[u8; 4]> = None;
    parse_avi_chunks(buf.get(12..).unwrap_or_default(), info, &mut last_stream, 0);
}

fn parse_avi_chunks(data: &[u8], info: &mut MediaInfo, last_stream: &mut Option<[u8; 4]>, depth: usize) {
    if depth > 4 {
        return;
    }
    let mut pos = 0usize;
    while pos.saturating_add(8) <= data.len() {
        let tag = data.get(pos..pos.saturating_add(4)).unwrap_or_default();
        let size = usize::try_from(le_u32(data, pos.saturating_add(4))).unwrap_or(0);
        let body_start = pos.saturating_add(8);
        let body_end = body_start.saturating_add(size).min(data.len());
        let body = data.get(body_start..body_end).unwrap_or_default();
        match tag {
            b"LIST" if body.len() >= 4 => {
                let list_type = body.get(0..4).unwrap_or_default();
                if list_type == b"hdrl" || list_type == b"strl" || list_type == b"INFO" {
                    parse_avi_chunks(body.get(4..).unwrap_or_default(), info, last_stream, depth.saturating_add(1));
                }
            }
            b"avih" if body.len() >= 40 => {
                let us_per_frame = u64::from(le_u32(body, 0));
                let total_frames = u64::from(le_u32(body, 16));
                let w = le_u32(body, 32);
                let h = le_u32(body, 36);
                if us_per_frame > 0 && total_frames > 0 {
                    let secs = us_per_frame.saturating_mul(total_frames).saturating_div(1_000_000);
                    info.duration_secs = u32::try_from(secs).ok();
                }
                if w > 0 && h > 0 {
                    info.width = Some(w);
                    info.height = Some(h);
                }
            }
            b"strh" if body.len() >= 8 => {
                if let Ok(fcc_type) = <[u8; 4]>::try_from(body.get(0..4).unwrap_or_default()) {
                    *last_stream = Some(fcc_type);
                    if &fcc_type == b"vids" && info.video_codec.is_none() {
                        let handler = String::from_utf8_lossy(body.get(4..8).unwrap_or_default()).trim().to_owned();
                        if !handler.is_empty() && handler.bytes().all(|b| b.is_ascii_graphic()) {
                            info.video_codec = Some(handler);
                        }
                    }
                }
            }
            b"strf" => match *last_stream {
                Some(t) if &t == b"vids" && body.len() >= 20 => {
                    let comp = String::from_utf8_lossy(body.get(16..20).unwrap_or_default()).trim().to_owned();
                    if !comp.is_empty() && comp.bytes().all(|b| b.is_ascii_graphic()) {
                        info.video_codec = Some(comp);
                    }
                }
                Some(t) if &t == b"auds" && body.len() >= 12 => {
                    let fmt_tag = le_u16(body, 0);
                    let channels = le_u16(body, 2);
                    let rate = le_u32(body, 4);
                    if info.audio_codec.is_none() {
                        info.audio_codec = Some(wave_format_name(fmt_tag).to_owned());
                    }
                    if channels > 0 && info.channels.is_none() {
                        info.channels = Some(channels);
                    }
                    if rate > 0 && info.sample_rate.is_none() {
                        info.sample_rate = Some(rate);
                    }
                }
                _ => {}
            },
            b"INAM" => set_if_none(&mut info.title, clean_tag_string(body)),
            b"IART" => set_if_none(&mut info.artist, clean_tag_string(body)),
            _ => {}
        }
        let padded = size.saturating_add(size & 1);
        pos = body_start.saturating_add(padded);
    }
}

fn wave_format_name(tag: u16) -> &'static str {
    match tag {
        0x0001 => "PCM",
        0x0003 => "IEEE Float",
        0x0055 => "MP3",
        0x00FF => "AAC",
        0x2000 => "AC-3",
        0x2001 => "DTS",
        _ => "Audio",
    }
}

// ---------------------------------------------------------------------------
// FLAC
// ---------------------------------------------------------------------------

fn parse_flac(reader: &mut BudgetFile, info: &mut MediaInfo) {
    info.audio_codec = Some("FLAC".to_owned());
    let Ok(buf) = reader.read_at(0, 128 * 1024) else {
        return;
    };
    if buf.len() < 8 || !buf.starts_with(b"fLaC") {
        return;
    }
    let mut pos = 4usize;
    while pos.saturating_add(4) <= buf.len() {
        let header_byte = buf.get(pos).copied().unwrap_or(0);
        let is_last = (header_byte & 0x80) != 0;
        let block_type = header_byte & 0x7F;
        let b1 = usize::from(buf.get(pos.saturating_add(1)).copied().unwrap_or(0));
        let b2 = usize::from(buf.get(pos.saturating_add(2)).copied().unwrap_or(0));
        let b3 = usize::from(buf.get(pos.saturating_add(3)).copied().unwrap_or(0));
        let len = (b1 << 16) | (b2 << 8) | b3;
        pos = pos.saturating_add(4);
        let body = buf.get(pos..pos.saturating_add(len)).unwrap_or_default();
        if block_type == 0 && body.len() >= 18 {
            // STREAMINFO: bytes 10..18 pack sample_rate(20) | channels-1(3) | bps-1(5) | total_samples(36)
            let raw = be_u64(body, 10);
            let sample_rate = u32::try_from((raw >> 44) & 0xF_FFFF).unwrap_or(0);
            let channels = u16::try_from(((raw >> 41) & 0x7).saturating_add(1)).unwrap_or(0);
            let total_samples = raw & 0xF_FFFF_FFFF;
            if sample_rate > 0 {
                info.sample_rate = Some(sample_rate);
                if total_samples > 0
                    && let Some(secs) = total_samples.checked_div(u64::from(sample_rate))
                {
                    info.duration_secs = u32::try_from(secs).ok();
                }
            }
            if channels > 0 {
                info.channels = Some(channels);
            }
        } else if block_type == 4 {
            parse_vorbis_comment_block(body, info);
        }
        pos = pos.saturating_add(len);
        if is_last {
            break;
        }
    }
}

fn parse_vorbis_comment_block(body: &[u8], info: &mut MediaInfo) {
    if body.len() < 8 {
        return;
    }
    let vendor_len = usize::try_from(le_u32(body, 0)).unwrap_or(0);
    let mut pos = 4usize.saturating_add(vendor_len);
    if pos.saturating_add(4) > body.len() {
        return;
    }
    let count = usize::try_from(le_u32(body, pos)).unwrap_or(0).min(128);
    pos = pos.saturating_add(4);
    for _ in 0..count {
        if pos.saturating_add(4) > body.len() {
            break;
        }
        let len = usize::try_from(le_u32(body, pos)).unwrap_or(0);
        pos = pos.saturating_add(4);
        let Some(raw) = body.get(pos..pos.saturating_add(len)) else {
            break;
        };
        pos = pos.saturating_add(len);
        let text = String::from_utf8_lossy(raw);
        if let Some((k, v)) = text.split_once('=') {
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            if k.eq_ignore_ascii_case("TITLE") {
                set_if_none(&mut info.title, Some(val.to_owned()));
            } else if k.eq_ignore_ascii_case("ARTIST") {
                set_if_none(&mut info.artist, Some(val.to_owned()));
            } else if k.eq_ignore_ascii_case("ALBUM") {
                set_if_none(&mut info.album, Some(val.to_owned()));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// WAV (RIFF)
// ---------------------------------------------------------------------------

fn parse_wav(reader: &mut BudgetFile, info: &mut MediaInfo) {
    let Ok(buf) = reader.read_at(0, 64 * 1024) else {
        return;
    };
    if buf.len() < 12 || buf.get(0..4) != Some(b"RIFF") || buf.get(8..12) != Some(b"WAVE") {
        return;
    }
    let mut byte_rate = 0u64;
    let mut data_size = 0u64;
    let mut pos = 12usize;
    while pos.saturating_add(8) <= buf.len() {
        let tag = buf.get(pos..pos.saturating_add(4)).unwrap_or_default();
        let size = usize::try_from(le_u32(&buf, pos.saturating_add(4))).unwrap_or(0);
        let body_start = pos.saturating_add(8);
        let body = buf.get(body_start..body_start.saturating_add(size).min(buf.len())).unwrap_or_default();
        if tag == b"fmt " && body.len() >= 16 {
            let fmt_tag = le_u16(body, 0);
            let channels = le_u16(body, 2);
            let sample_rate = le_u32(body, 4);
            byte_rate = u64::from(le_u32(body, 8));
            info.audio_codec = Some(wave_format_name(fmt_tag).to_owned());
            if channels > 0 {
                info.channels = Some(channels);
            }
            if sample_rate > 0 {
                info.sample_rate = Some(sample_rate);
            }
            if byte_rate > 0 {
                info.bitrate_kbps = u32::try_from(byte_rate.saturating_mul(8).saturating_div(1000)).ok();
            }
        } else if tag == b"data" {
            data_size = size as u64;
            break;
        }
        let padded = size.saturating_add(size & 1);
        pos = body_start.saturating_add(padded);
    }
    if let Some(secs) = data_size.checked_div(byte_rate)
        && data_size > 0
    {
        info.duration_secs = u32::try_from(secs).ok();
    }
}

// ---------------------------------------------------------------------------
// MP3 (ID3v2 + MPEG frame header + ID3v1 fallback)
// ---------------------------------------------------------------------------

fn parse_mp3(reader: &mut BudgetFile, info: &mut MediaInfo) {
    info.audio_codec = Some("MP3".to_owned());
    let Ok(head) = reader.read_at(0, 128 * 1024) else {
        return;
    };
    let mut audio_start = 0usize;
    if head.len() >= 10 && head.starts_with(b"ID3") {
        let tag_size = syncsafe_u32(head.get(6..10).unwrap_or_default());
        let id3_end = 10usize.saturating_add(tag_size).min(head.len());
        parse_id3v2(head.get(10..id3_end).unwrap_or_default(), head.get(3).copied().unwrap_or(3), info);
        audio_start = 10usize.saturating_add(tag_size);
    }

    let scan_buf = if audio_start < head.len() {
        head.get(audio_start..).unwrap_or_default().to_vec()
    } else {
        reader.read_at(audio_start as u64, 32 * 1024).unwrap_or_default()
    };
    if let Some((bitrate, rate, channels)) = find_mp3_frame(&scan_buf) {
        if bitrate > 0 {
            info.bitrate_kbps = Some(bitrate);
            let audio_bytes = reader.file_size.saturating_sub(audio_start as u64);
            if let Some(secs) = audio_bytes.saturating_mul(8).checked_div(u64::from(bitrate).saturating_mul(1000)) {
                info.duration_secs = u32::try_from(secs).ok();
            }
        }
        if rate > 0 {
            info.sample_rate = Some(rate);
        }
        if channels > 0 {
            info.channels = Some(channels);
        }
    }

    // ID3v1 fallback from the last 128 bytes when tags are still absent.
    if info.title.is_none()
        && reader.file_size >= 128
        && let Ok(tail) = reader.read_at(reader.file_size.saturating_sub(128), 128)
        && tail.len() == 128
        && tail.starts_with(b"TAG")
    {
        set_if_none(&mut info.title, clean_tag_string(tail.get(3..33).unwrap_or_default()));
        set_if_none(&mut info.artist, clean_tag_string(tail.get(33..63).unwrap_or_default()));
        set_if_none(&mut info.album, clean_tag_string(tail.get(63..93).unwrap_or_default()));
    }
}

fn syncsafe_u32(bytes: &[u8]) -> usize {
    let b0 = usize::from(bytes.first().copied().unwrap_or(0) & 0x7F);
    let b1 = usize::from(bytes.get(1).copied().unwrap_or(0) & 0x7F);
    let b2 = usize::from(bytes.get(2).copied().unwrap_or(0) & 0x7F);
    let b3 = usize::from(bytes.get(3).copied().unwrap_or(0) & 0x7F);
    (b0 << 21) | (b1 << 14) | (b2 << 7) | b3
}

fn parse_id3v2(body: &[u8], version: u8, info: &mut MediaInfo) {
    if version < 3 {
        return;
    }
    let mut pos = 0usize;
    while pos.saturating_add(10) <= body.len() {
        let frame_id = body.get(pos..pos.saturating_add(4)).unwrap_or_default();
        if frame_id.iter().all(|&b| b == 0) {
            break;
        }
        let size = if version == 4 {
            syncsafe_u32(body.get(pos.saturating_add(4)..pos.saturating_add(8)).unwrap_or_default())
        } else {
            usize::try_from(be_u32(body, pos.saturating_add(4))).unwrap_or(0)
        };
        let payload_start = pos.saturating_add(10);
        if size == 0 || payload_start.saturating_add(size) > body.len() {
            break;
        }
        let payload = body.get(payload_start..payload_start.saturating_add(size)).unwrap_or_default();
        match frame_id {
            b"TIT2" => set_if_none(&mut info.title, decode_id3_text(payload)),
            b"TPE1" => set_if_none(&mut info.artist, decode_id3_text(payload)),
            b"TALB" => set_if_none(&mut info.album, decode_id3_text(payload)),
            _ => {}
        }
        pos = payload_start.saturating_add(size);
    }
}

fn decode_id3_text(payload: &[u8]) -> Option<String> {
    let enc = *payload.first()?;
    let rest = payload.get(1..)?;
    match enc {
        0 | 3 => clean_tag_string(rest),
        1 | 2 => {
            let (be, data) = if rest.starts_with(&[0xFF, 0xFE]) {
                (false, rest.get(2..).unwrap_or_default())
            } else if rest.starts_with(&[0xFE, 0xFF]) {
                (true, rest.get(2..).unwrap_or_default())
            } else {
                (enc == 2, rest)
            };
            let mut units = Vec::with_capacity(data.len() / 2);
            let mut i = 0usize;
            while i.saturating_add(1) < data.len() {
                let a = data.get(i).copied().unwrap_or(0);
                let b = data.get(i.saturating_add(1)).copied().unwrap_or(0);
                let u = if be { u16::from_be_bytes([a, b]) } else { u16::from_le_bytes([a, b]) };
                if u == 0 {
                    break;
                }
                units.push(u);
                i = i.saturating_add(2);
            }
            let s = String::from_utf16_lossy(&units).trim().to_owned();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    }
}

fn find_mp3_frame(buf: &[u8]) -> Option<(u32, u32, u16)> {
    const BITRATES_V1_L3: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
    const BITRATES_V2_L3: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
    const RATES_V1: [u32; 4] = [44_100, 48_000, 32_000, 0];
    const RATES_V2: [u32; 4] = [22_050, 24_000, 16_000, 0];

    for i in 0..buf.len().saturating_sub(3) {
        let b0 = buf.get(i).copied().unwrap_or(0);
        let b1 = buf.get(i.saturating_add(1)).copied().unwrap_or(0);
        let b2 = buf.get(i.saturating_add(2)).copied().unwrap_or(0);
        let b3 = buf.get(i.saturating_add(3)).copied().unwrap_or(0);
        if b0 != 0xFF || (b1 & 0xE0) != 0xE0 {
            continue;
        }
        let version = (b1 >> 3) & 0x03;
        let layer = (b1 >> 1) & 0x03;
        let br_idx = usize::from((b2 >> 4) & 0x0F);
        let sr_idx = usize::from((b2 >> 2) & 0x03);
        if version == 1 || layer == 0 || br_idx == 0 || br_idx == 15 || sr_idx == 3 {
            continue;
        }
        let bitrate = if version == 3 {
            BITRATES_V1_L3.get(br_idx).copied().unwrap_or(0)
        } else {
            BITRATES_V2_L3.get(br_idx).copied().unwrap_or(0)
        };
        let sample_rate = if version == 3 {
            RATES_V1.get(sr_idx).copied().unwrap_or(0)
        } else {
            RATES_V2.get(sr_idx).copied().unwrap_or(0)
        };
        let channels = if ((b3 >> 6) & 0x03) == 3 { 1u16 } else { 2u16 };
        if bitrate > 0 && sample_rate > 0 {
            return Some((bitrate, sample_rate, channels));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// OGG (Vorbis / Opus)
// ---------------------------------------------------------------------------

fn parse_ogg(reader: &mut BudgetFile, info: &mut MediaInfo) {
    let Ok(head) = reader.read_at(0, 64 * 1024) else {
        return;
    };
    let mut is_opus = false;
    let mut rate_for_granule = 0u64;

    if let Some(pos) = find_bytes(&head, b"\x01vorbis")
        && let Some(pkt) = head.get(pos..)
        && pkt.len() >= 28
    {
        info.audio_codec = Some("Vorbis".to_owned());
        let channels = u16::from(pkt.get(11).copied().unwrap_or(0));
        let rate = le_u32(pkt, 12);
        let nominal = le_u32(pkt, 20);
        if channels > 0 {
            info.channels = Some(channels);
        }
        if rate > 0 {
            info.sample_rate = Some(rate);
            rate_for_granule = u64::from(rate);
        }
        if nominal > 0 && nominal < u32::MAX {
            info.bitrate_kbps = Some(nominal.saturating_div(1000));
        }
    } else if let Some(pos) = find_bytes(&head, b"OpusHead")
        && let Some(pkt) = head.get(pos..)
        && pkt.len() >= 19
    {
        is_opus = true;
        info.audio_codec = Some("Opus".to_owned());
        let channels = u16::from(pkt.get(9).copied().unwrap_or(0));
        if channels > 0 {
            info.channels = Some(channels);
        }
        info.sample_rate = Some(48_000);
        rate_for_granule = 48_000;
    }

    // Comments packet (\x03vorbis or OpusTags).
    if let Some(pos) = find_bytes(&head, b"\x03vorbis") {
        parse_vorbis_comment_block(head.get(pos.saturating_add(7)..).unwrap_or_default(), info);
    } else if let Some(pos) = find_bytes(&head, b"OpusTags") {
        parse_vorbis_comment_block(head.get(pos.saturating_add(8)..).unwrap_or_default(), info);
    }

    // Last OggS page granule position gives exact duration for Vorbis/Opus.
    if rate_for_granule > 0 {
        let tail_start = reader.file_size.saturating_sub(64 * 1024);
        if let Ok(tail) = reader.read_at(tail_start, 64 * 1024)
            && let Some(pos) = rfind_bytes(&tail, b"OggS")
            && let Some(page) = tail.get(pos..)
            && page.len() >= 14
        {
            let granule = le_u64(page, 6);
            if granule > 0
                && granule != u64::MAX
                && let Some(secs) = granule.checked_div(if is_opus { 48_000 } else { rate_for_granule })
            {
                info.duration_secs = u32::try_from(secs).ok();
            }
        }
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn rfind_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

fn clean_tag_string(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(bytes.get(..end).unwrap_or_default()).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn set_if_none(slot: &mut Option<String>, val: Option<String>) {
    if slot.is_none() {
        *slot = val;
    }
}

fn be_u16(bytes: &[u8], offset: usize) -> u16 {
    let a = bytes.get(offset).copied().unwrap_or(0);
    let b = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    u16::from_be_bytes([a, b])
}

fn be_u32(bytes: &[u8], offset: usize) -> u32 {
    let a = bytes.get(offset).copied().unwrap_or(0);
    let b = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    let c = bytes.get(offset.saturating_add(2)).copied().unwrap_or(0);
    let d = bytes.get(offset.saturating_add(3)).copied().unwrap_or(0);
    u32::from_be_bytes([a, b, c, d])
}

fn be_u64(bytes: &[u8], offset: usize) -> u64 {
    let hi = u64::from(be_u32(bytes, offset));
    let lo = u64::from(be_u32(bytes, offset.saturating_add(4)));
    (hi << 32) | lo
}

fn le_u16(bytes: &[u8], offset: usize) -> u16 {
    let a = bytes.get(offset).copied().unwrap_or(0);
    let b = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    u16::from_le_bytes([a, b])
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    let a = bytes.get(offset).copied().unwrap_or(0);
    let b = bytes.get(offset.saturating_add(1)).copied().unwrap_or(0);
    let c = bytes.get(offset.saturating_add(2)).copied().unwrap_or(0);
    let d = bytes.get(offset.saturating_add(3)).copied().unwrap_or(0);
    u32::from_le_bytes([a, b, c, d])
}

fn le_u64(bytes: &[u8], offset: usize) -> u64 {
    let lo = u64::from(le_u32(bytes, offset));
    let hi = u64::from(le_u32(bytes, offset.saturating_add(4)));
    lo | (hi << 32)
}
