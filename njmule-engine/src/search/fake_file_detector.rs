// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Transparent, warning-only fake-file assessment combining naming heuristics, container sniffing,
//! previously seen names, media metadata consistency, ratings, and optional user rules
//! (`FakeFileFilter.dat`).

use std::collections::{HashSet, VecDeque};
use std::path::Path;

use crate::api::search_result::{Media, Name, SPAM_THRESHOLD};
use crate::files::container_sniffer::ContainerVerdict;
use crate::persist::atomic_files;

/// User-maintained filter rules file name inside the configuration folder.
pub const RULES_FILE_NAME: &str = "FakeFileFilter.dat";
/// Minimum video file size (512 KiB) below which a video extension looks suspicious.
const TINY_VIDEO_BYTES: u64 = 512 * 1024;

const EXECUTABLE_EXTENSIONS: [&str; 12] =
    ["exe", "scr", "bat", "cmd", "com", "pif", "vbs", "vbe", "js", "jse", "ps1", "msi"];
const MEDIA_OR_DOC_EXTENSIONS: [&str; 18] = [
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "mpg", "mpeg", "mp3", "flac", "ogg", "wav", "pdf", "epub", "zip",
    "rar", "iso",
];
const VIDEO_EXTENSIONS: [&str; 9] = ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "mpg", "mpeg"];

/// Overall warning-only trust band for a search result or download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Confidence {
    Genuine,
    #[default]
    Clean,
    Suspicious,
    LikelyFake,
    Fake,
    Spam,
}

impl Confidence {
    pub fn name(self) -> &'static str {
        match self {
            Self::Genuine => "genuine",
            Self::Clean => "clean",
            Self::Suspicious => "suspicious",
            Self::LikelyFake => "likely_fake",
            Self::Fake => "fake",
            Self::Spam => "spam",
        }
    }

    pub fn is_warning(self) -> bool {
        !matches!(self, Self::Genuine | Self::Clean)
    }
}

/// Specific machine-readable reason contributing to an assessment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    DoubleExtension,
    ContainerFake,
    ContainerMislabelled,
    ConflictingNames,
    SeenUnderOtherNames,
    DurationBitrateMismatch,
    TinyVideo,
    MultipleAich,
    SpamRated,
    NegativeRatings,
    CustomFilterRule,
}

impl Reason {
    pub fn code(self) -> &'static str {
        match self {
            Self::DoubleExtension => "double_extension",
            Self::ContainerFake => "container_fake",
            Self::ContainerMislabelled => "container_mislabelled",
            Self::ConflictingNames => "conflicting_names",
            Self::SeenUnderOtherNames => "seen_under_other_names",
            Self::DurationBitrateMismatch => "duration_bitrate_mismatch",
            Self::TinyVideo => "tiny_video",
            Self::MultipleAich => "multiple_aich",
            Self::SpamRated => "spam_rated",
            Self::NegativeRatings => "negative_ratings",
            Self::CustomFilterRule => "custom_filter_rule",
        }
    }
}

/// Result of evaluating a file or search hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assessment {
    pub confidence: Confidence,
    pub score: u32,
    pub reasons: Vec<Reason>,
}

/// Optional user-defined fake-file rules loaded from `FakeFileFilter.dat`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct FakeRules {
    hashes: HashSet<[u8; 16]>,
    name_substrings: Vec<String>,
    size_ranges: Vec<(u64, u64)>,
}

impl FakeRules {
    /// Loads rules from `path`; returns an empty rule set if the file does not exist or cannot be read.
    pub fn load(path: &Path) -> Self {
        atomic_files::read(path, |bytes| Ok(String::from_utf8_lossy(bytes).into_owned()))
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Parses line-oriented rules (`hash:<32hex>`, `name:<substring>`, `size:<exact|min..max>`).
    pub fn parse(text: &str) -> Self {
        let mut rules = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(hex_part) = line.strip_prefix("hash:") {
                let trimmed = hex_part.trim();
                if trimmed.len() == 32
                    && let Ok(bytes) = data_encoding::HEXLOWER_PERMISSIVE.decode(trimmed.as_bytes())
                    && let Ok(hash) = <[u8; 16]>::try_from(bytes)
                {
                    rules.hashes.insert(hash);
                }
            } else if let Some(sub) = line.strip_prefix("name:") {
                let lower = sub.trim().to_ascii_lowercase();
                if !lower.is_empty() {
                    rules.name_substrings.push(lower);
                }
            } else if let Some(size_spec) = line.strip_prefix("size:") {
                let spec = size_spec.trim();
                if let Some((min_s, max_s)) = spec.split_once("..") {
                    if let (Ok(min), Ok(max)) = (min_s.trim().parse::<u64>(), max_s.trim().parse::<u64>())
                        && min <= max
                    {
                        rules.size_ranges.push((min, max));
                    }
                } else if let Ok(exact) = spec.parse::<u64>() {
                    rules.size_ranges.push((exact, exact));
                }
            }
        }
        rules
    }

    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty() && self.name_substrings.is_empty() && self.size_ranges.is_empty()
    }

    pub fn matches(&self, hash: &[u8; 16], name: &str, size: u64) -> bool {
        if self.hashes.contains(hash) {
            return true;
        }
        if !self.name_substrings.is_empty() {
            let lower = name.to_ascii_lowercase();
            if self.name_substrings.iter().any(|sub| lower.contains(sub)) {
                return true;
            }
        }
        self.size_ranges.iter().any(|&(min, max)| size >= min && size <= max)
    }
}

/// Inputs fed into [`assess`].
#[derive(Debug, Clone)]
pub struct AssessmentInput<'a> {
    pub hash: [u8; 16],
    pub name: &'a str,
    pub size: u64,
    pub complete_sources: Option<u32>,
    pub has_aich: bool,
    pub aich_variants: usize,
    pub spam_rating: u32,
    pub media: &'a Media,
    pub alt_names: &'a [Name],
    pub seen_conflicting_names: usize,
    pub container_verdict: ContainerVerdict,
    pub fake_ratings: u32,
}

/// Evaluates all available signals into a transparent warning-only [`Assessment`].
pub fn assess(input: &AssessmentInput<'_>, rules: &FakeRules) -> Assessment {
    let mut score = 0u32;
    let mut reasons = Vec::new();

    if has_double_executable_extension(input.name) {
        score = score.saturating_add(80);
        reasons.push(Reason::DoubleExtension);
    }
    match input.container_verdict {
        ContainerVerdict::Fake => {
            score = score.saturating_add(90);
            reasons.push(Reason::ContainerFake);
        }
        ContainerVerdict::Mislabelled => {
            score = score.saturating_add(25);
            reasons.push(Reason::ContainerMislabelled);
        }
        ContainerVerdict::Matches | ContainerVerdict::Unknown => {}
    }
    if has_conflicting_alt_names(input.name, input.alt_names) {
        score = score.saturating_add(35);
        reasons.push(Reason::ConflictingNames);
    }
    if input.seen_conflicting_names > 0 {
        score = score.saturating_add(35);
        reasons.push(Reason::SeenUnderOtherNames);
    }
    if has_duration_bitrate_mismatch(input.size, input.media) {
        score = score.saturating_add(30);
        reasons.push(Reason::DurationBitrateMismatch);
    }
    if is_tiny_video(input.name, input.size) {
        score = score.saturating_add(25);
        reasons.push(Reason::TinyVideo);
    }
    if input.aich_variants > 1 {
        score = score.saturating_add(45);
        reasons.push(Reason::MultipleAich);
    }
    if input.fake_ratings > 0 {
        score = score.saturating_add(40);
        reasons.push(Reason::NegativeRatings);
    }
    if rules.matches(&input.hash, input.name, input.size) {
        score = score.saturating_add(70);
        reasons.push(Reason::CustomFilterRule);
    }
    let is_spam = input.spam_rating >= SPAM_THRESHOLD;
    if is_spam {
        reasons.push(Reason::SpamRated);
    }

    let confidence = if is_spam {
        Confidence::Spam
    } else if score >= 80 {
        Confidence::Fake
    } else if score >= 50 {
        Confidence::LikelyFake
    } else if score >= 25 {
        Confidence::Suspicious
    } else if score == 0 && input.has_aich && input.complete_sources.unwrap_or(0) >= 3 {
        Confidence::Genuine
    } else {
        Confidence::Clean
    };

    Assessment { confidence, score, reasons }
}

/// Returns true when a file name ends with `<media/doc>.<executable>` (for example `film.mp4.exe`).
pub fn has_double_executable_extension(name: &str) -> bool {
    let parts: Vec<&str> = name.trim().rsplit('.').take(3).collect();
    let (Some(&last), Some(&prev)) = (parts.first(), parts.get(1)) else {
        return false;
    };
    let last_l = last.to_ascii_lowercase();
    let prev_l = prev.to_ascii_lowercase();
    EXECUTABLE_EXTENSIONS.contains(&last_l.as_str()) && MEDIA_OR_DOC_EXTENSIONS.contains(&prev_l.as_str())
}

/// Tokenizes a file name into significant lowercase alphanumeric words (dropping the extension).
pub fn significant_tokens(name: &str) -> HashSet<String> {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    stem.split(|c: char| !c.is_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|tok| tok.len() >= 3)
        .collect()
}

/// Returns true when two file names have almost no overlapping significant words (Jaccard < 0.25).
pub fn names_conflict(first: &str, second: &str) -> bool {
    let a = significant_tokens(first);
    let b = significant_tokens(second);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let inter = a.intersection(&b).count();
    let union = a.union(&b).count();
    // inter / union < 0.25  <=>  inter * 4 < union
    inter.saturating_mul(4) < union
}

fn has_conflicting_alt_names(primary: &str, alt_names: &[Name]) -> bool {
    if alt_names.len() < 2 {
        return false;
    }
    let mut queue: VecDeque<&Name> = alt_names.iter().collect();
    let mut conflicts = 0usize;
    while let Some(alt) = queue.pop_front() {
        if alt.name != primary && alt.sources >= 1 && names_conflict(primary, &alt.name) {
            conflicts = conflicts.saturating_add(1);
            if conflicts >= 1 {
                return true;
            }
        }
    }
    false
}

fn has_duration_bitrate_mismatch(size: u64, media: &Media) -> bool {
    if size == 0 || media.length < 60 || media.bitrate < 32 {
        return false;
    }
    // bitrate is in kbit/s => bytes/sec = bitrate * 125.
    let expected = u128::from(media.length).saturating_mul(u128::from(media.bitrate)).saturating_mul(125);
    let actual = u128::from(size);
    actual.saturating_mul(4) < expected || actual > expected.saturating_mul(4)
}

fn is_tiny_video(name: &str, size: u64) -> bool {
    if size == 0 || size >= TINY_VIDEO_BYTES {
        return false;
    }
    let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
}
