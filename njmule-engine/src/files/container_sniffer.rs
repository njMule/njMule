// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Lightweight magic-byte container inspection for shared files and partial downloads.
//!
//! Reads at most 512 bytes from the start of a file to identify common audio, video, archive,
//! document and executable formats and flag obvious mismatches or masquerading executables.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Maximum number of leading bytes inspected.
pub const SNIFF_PREFIX: usize = 512;
/// Minimum prefix bytes before trying container identification.
pub const MIN_SNIFF_BYTES: usize = 12;

/// Container format detected from magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DetectedContainer {
    Unknown,
    Mp4,
    Mkv,
    Avi,
    Asf,
    Flv,
    MpegPs,
    MpegTs,
    Ogg,
    Flac,
    Mp3,
    Wav,
    Zip,
    Rar,
    SevenZip,
    Pdf,
    Html,
    PeExecutable,
    ElfExecutable,
    MachO,
}

impl DetectedContainer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Avi => "avi",
            Self::Asf => "asf",
            Self::Flv => "flv",
            Self::MpegPs => "mpeg_ps",
            Self::MpegTs => "mpeg_ts",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Zip => "zip",
            Self::Rar => "rar",
            Self::SevenZip => "7z",
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::PeExecutable => "pe_executable",
            Self::ElfExecutable => "elf_executable",
            Self::MachO => "macho_executable",
        }
    }

    pub fn is_executable(self) -> bool {
        matches!(self, Self::PeExecutable | Self::ElfExecutable | Self::MachO)
    }

    pub fn is_media(self) -> bool {
        matches!(
            self,
            Self::Mp4
                | Self::Mkv
                | Self::Avi
                | Self::Asf
                | Self::Flv
                | Self::MpegPs
                | Self::MpegTs
                | Self::Ogg
                | Self::Flac
                | Self::Mp3
                | Self::Wav
        )
    }

    pub fn is_archive(self) -> bool {
        matches!(self, Self::Zip | Self::Rar | Self::SevenZip)
    }
}

/// Consistency verdict comparing the detected container with the file name extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContainerVerdict {
    #[default]
    Unknown,
    Matches,
    Mislabelled,
    Fake,
}

impl ContainerVerdict {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Matches => "matches",
            Self::Mislabelled => "mislabelled",
            Self::Fake => "fake",
        }
    }
}

/// Outcome of sniffing a file's leading bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SniffResult {
    pub container: DetectedContainer,
    pub verdict: ContainerVerdict,
}

/// Detects the container format from leading bytes (at least [`MIN_SNIFF_BYTES`] recommended).
pub fn detect_container(prefix: &[u8]) -> DetectedContainer {
    if prefix.len() < MIN_SNIFF_BYTES {
        return DetectedContainer::Unknown;
    }
    if prefix.starts_with(b"MZ") {
        return DetectedContainer::PeExecutable;
    }
    if prefix.starts_with(b"\x7FELF") {
        return DetectedContainer::ElfExecutable;
    }
    if prefix.starts_with(&[0xFE, 0xED, 0xFA, 0xCE])
        || prefix.starts_with(&[0xFE, 0xED, 0xFA, 0xCF])
        || prefix.starts_with(&[0xCE, 0xFA, 0xED, 0xFE])
        || prefix.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
        || prefix.starts_with(&[0xCA, 0xFE, 0xBA, 0xBE])
    {
        return DetectedContainer::MachO;
    }
    if prefix.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return DetectedContainer::Mkv;
    }
    if prefix.get(4..8) == Some(b"ftyp") {
        return DetectedContainer::Mp4;
    }
    if prefix.starts_with(b"RIFF") {
        if prefix.get(8..12) == Some(b"AVI ") {
            return DetectedContainer::Avi;
        }
        if prefix.get(8..12) == Some(b"WAVE") {
            return DetectedContainer::Wav;
        }
    }
    if prefix.starts_with(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA]) {
        return DetectedContainer::Asf;
    }
    if prefix.starts_with(b"FLV\x01") {
        return DetectedContainer::Flv;
    }
    if prefix.starts_with(b"OggS") {
        return DetectedContainer::Ogg;
    }
    if prefix.starts_with(b"fLaC") {
        return DetectedContainer::Flac;
    }
    if prefix.starts_with(b"ID3") || is_mp3_frame_sync(prefix) {
        return DetectedContainer::Mp3;
    }
    if prefix.starts_with(&[0x00, 0x00, 0x01, 0xBA]) || prefix.starts_with(&[0x00, 0x00, 0x01, 0xB3]) {
        return DetectedContainer::MpegPs;
    }
    if prefix.first() == Some(&0x47) && prefix.get(188) == Some(&0x47) {
        return DetectedContainer::MpegTs;
    }
    if prefix.starts_with(b"PK\x03\x04") || prefix.starts_with(b"PK\x05\x06") || prefix.starts_with(b"PK\x07\x08") {
        return DetectedContainer::Zip;
    }
    if prefix.starts_with(b"Rar!\x1A\x07") {
        return DetectedContainer::Rar;
    }
    if prefix.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return DetectedContainer::SevenZip;
    }
    if prefix.starts_with(b"%PDF-") {
        return DetectedContainer::Pdf;
    }
    if looks_like_html(prefix) {
        return DetectedContainer::Html;
    }
    DetectedContainer::Unknown
}

/// Compares a file name's extension with its detected container magic bytes.
pub fn sniff_bytes(file_name: &str, prefix: &[u8]) -> SniffResult {
    let container = detect_container(prefix);
    let verdict = classify(file_name, container);
    SniffResult { container, verdict }
}

/// Reads up to [`SNIFF_PREFIX`] bytes from `path` and sniffs its container against the file name.
pub fn sniff_file(path: &Path) -> io::Result<SniffResult> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    sniff_file_as(name, path)
}

/// Reads up to [`SNIFF_PREFIX`] bytes from `path` and sniffs its container against an explicit
/// `file_name` (for example a `.part` file whose real name is `movie.mp4`).
pub fn sniff_file_as(file_name: &str, path: &Path) -> io::Result<SniffResult> {
    let mut file = File::open(path)?;
    let mut buf = [0u8; SNIFF_PREFIX];
    let mut read = 0usize;
    while read < buf.len() {
        let Some(slice) = buf.get_mut(read..) else {
            break;
        };
        let n = file.read(slice)?;
        if n == 0 {
            break;
        }
        read = read.saturating_add(n);
    }
    Ok(sniff_bytes(file_name, buf.get(..read).unwrap_or_default()))
}

fn classify(file_name: &str, container: DetectedContainer) -> ContainerVerdict {
    if container == DetectedContainer::Unknown {
        return ContainerVerdict::Unknown;
    }
    let Some(ext) = extension_lower(file_name) else {
        return ContainerVerdict::Unknown;
    };
    let expected = expected_containers(&ext);
    if expected.is_empty() {
        return ContainerVerdict::Unknown;
    }
    if expected.contains(&container) {
        return ContainerVerdict::Matches;
    }
    if container.is_executable() || container == DetectedContainer::Html {
        return ContainerVerdict::Fake;
    }
    let expects_media = expected.iter().any(|c| c.is_media());
    if expects_media {
        if container.is_media() {
            return ContainerVerdict::Mislabelled;
        }
        return ContainerVerdict::Fake;
    }
    let expects_archive = expected.iter().any(|c| c.is_archive());
    if expects_archive && container.is_archive() {
        return ContainerVerdict::Mislabelled;
    }
    ContainerVerdict::Mislabelled
}

fn extension_lower(file_name: &str) -> Option<String> {
    let ext = Path::new(file_name).extension()?.to_str()?;
    let trimmed = ext.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_ascii_lowercase())
}

fn expected_containers(ext: &str) -> &'static [DetectedContainer] {
    match ext {
        "mp4" | "m4v" | "m4a" | "mov" | "3gp" => &[DetectedContainer::Mp4],
        "mkv" | "mka" | "webm" => &[DetectedContainer::Mkv],
        "avi" => &[DetectedContainer::Avi],
        "wmv" | "wma" | "asf" => &[DetectedContainer::Asf],
        "flv" => &[DetectedContainer::Flv],
        "mpg" | "mpeg" | "vob" => &[DetectedContainer::MpegPs, DetectedContainer::MpegTs],
        "ts" | "m2ts" => &[DetectedContainer::MpegTs],
        "ogg" | "ogv" | "oga" | "opus" => &[DetectedContainer::Ogg],
        "flac" => &[DetectedContainer::Flac],
        "mp3" => &[DetectedContainer::Mp3],
        "wav" => &[DetectedContainer::Wav],
        "zip" | "epub" | "docx" | "xlsx" | "pptx" | "odt" | "jar" | "cbz" => &[DetectedContainer::Zip],
        "rar" | "cbr" => &[DetectedContainer::Rar],
        "7z" => &[DetectedContainer::SevenZip],
        "pdf" => &[DetectedContainer::Pdf],
        "exe" | "dll" | "msi" | "scr" => &[DetectedContainer::PeExecutable],
        _ => &[],
    }
}

fn is_mp3_frame_sync(prefix: &[u8]) -> bool {
    let Some(&b0) = prefix.first() else {
        return false;
    };
    let Some(&b1) = prefix.get(1) else {
        return false;
    };
    b0 == 0xFF && matches!(b1, 0xFB | 0xFA | 0xF3 | 0xF2 | 0xE3 | 0xE2)
}

fn looks_like_html(prefix: &[u8]) -> bool {
    let text = String::from_utf8_lossy(prefix);
    let trimmed = text.trim_start().to_ascii_lowercase();
    trimmed.starts_with("<!doctype html") || trimmed.starts_with("<html") || trimmed.starts_with("<script")
}
