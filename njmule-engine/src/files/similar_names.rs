// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Trigram Dice + containment similarity matching across shared files and downloads.

use std::collections::HashSet;

/// Default minimum combined similarity score in `[0.0, 1.0]`.
pub const DEFAULT_MIN_SCORE: f32 = 0.35;
/// Default maximum matches returned.
pub const DEFAULT_LIMIT: usize = 15;
/// Hard ceiling on matches returned by one query.
pub const MAX_LIMIT: usize = 50;

/// Origin of a candidate file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateSource {
    Shared,
    Download,
}

impl CandidateSource {
    pub fn name(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Download => "download",
        }
    }
}

/// Input candidate inspected for name similarity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub source: CandidateSource,
}

/// One ranked similar file match.
#[derive(Debug, Clone, PartialEq)]
pub struct SimilarMatch {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub source: CandidateSource,
    /// Combined Dice (65%) + containment (35%) similarity in `[0.0, 1.0]`.
    pub score: f32,
}

/// Normalizes a file name by stripping a trailing extension, lowercasing, and collapsing
/// punctuation/separators into single spaces.
pub fn normalize(name: &str) -> String {
    let trimmed = name.trim();
    let stem = match trimmed.rfind('.').filter(|&dot| dot > 0 && trimmed.len().saturating_sub(dot) <= 8) {
        Some(dot) => trimmed.get(..dot).unwrap_or(trimmed),
        None => trimmed,
    };
    let mut out = String::with_capacity(stem.len());
    let mut prev_space = true;
    for ch in stem.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim_end().to_owned()
}

/// Extracts unique character trigrams from a normalized string (padded with leading/trailing space).
pub fn trigrams(normalized: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    if normalized.is_empty() {
        return set;
    }
    let chars: Vec<char> = std::iter::once(' ').chain(normalized.chars()).chain(std::iter::once(' ')).collect();
    if chars.len() < 3 {
        set.insert(chars.into_iter().collect());
        return set;
    }
    for win in chars.windows(3) {
        set.insert(win.iter().collect());
    }
    set
}

/// Computes the combined trigram Dice (65%) + containment (35%) similarity in `[0.0, 1.0]`.
pub fn similarity(a: &str, b: &str) -> f32 {
    let na = normalize(a);
    let nb = normalize(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ta = trigrams(&na);
    let tb = trigrams(&nb);
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let intersection = ta.intersection(&tb).count() as f32;
    let total = ta.len().saturating_add(tb.len()) as f32;
    let min_len = ta.len().min(tb.len()) as f32;
    let dice = if total > 0.0 { (2.0 * intersection) / total } else { 0.0 };
    let containment = if min_len > 0.0 { intersection / min_len } else { 0.0 };
    (0.65 * dice + 0.35 * containment).clamp(0.0, 1.0)
}

/// Finds up to `limit` candidates whose similarity to `query` is at least `min_score`, excluding
/// `exclude_hash` when provided, sorted by score descending (then name ascending).
pub fn find_similar(
    query: &str,
    candidates: &[Candidate],
    exclude_hash: Option<[u8; 16]>,
    min_score: f32,
    limit: usize,
) -> Vec<SimilarMatch> {
    let capped = limit.clamp(1, MAX_LIMIT);
    let threshold = min_score.clamp(0.0, 1.0);
    let mut ranked: Vec<SimilarMatch> = candidates
        .iter()
        .filter(|c| exclude_hash != Some(c.hash))
        .filter_map(|c| {
            let score = similarity(query, &c.name);
            (score >= threshold).then(|| SimilarMatch {
                hash: c.hash,
                name: c.name.clone(),
                size: c.size,
                source: c.source,
                score,
            })
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    ranked.truncate(capped);
    ranked
}
