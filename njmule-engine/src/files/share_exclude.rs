// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! File name patterns excluded from sharing: one entry per line, `*` for any characters and `?` for one, case
//! insensitive; a leading `.` such as `.srt` matches `*.srt`. Empty lines and lines starting with `#` are ignored.

use std::sync::Arc;

use regex::{RegexSet, RegexSetBuilder};

use crate::util::white_space::strip;

/// Compiled exclusion filter applied to file names in shared folders.
#[derive(Debug, Clone, Default)]
pub struct ShareExcludeFilter {
    patterns: Option<Arc<RegexSet>>,
}

impl ShareExcludeFilter {
    /// Compiles `text` into a filter, or returns why an entry is invalid.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut regexes = Vec::new();
        for entry in entries(text) {
            if !is_valid_entry(entry) {
                return Err(format!("not a file name pattern: {entry}"));
            }
            regexes.push(to_regex(entry));
        }
        if regexes.is_empty() {
            return Ok(Self { patterns: None });
        }
        let set = RegexSetBuilder::new(&regexes)
            .case_insensitive(true)
            .build()
            .map_err(|e| format!("cannot compile exclusion patterns: {e}"))?;
        Ok(Self { patterns: Some(Arc::new(set)) })
    }

    /// The first entry of `text` that is not a valid file name pattern, if any.
    pub fn first_invalid_entry(text: &str) -> Option<String> {
        entries(text).find(|entry| !is_valid_entry(entry)).map(str::to_owned)
    }

    /// Whether `entry`, already stripped, is a valid file name pattern: non-empty, no path separators, no control
    /// characters, and not made solely of dots.
    pub fn is_valid_entry(entry: &str) -> bool {
        is_valid_entry(entry)
    }

    /// Whether no patterns are active.
    pub fn is_empty(&self) -> bool {
        self.patterns.is_none()
    }

    /// Whether `file_name` matches any exclusion pattern.
    pub fn is_excluded(&self, file_name: &str) -> bool {
        self.patterns.as_ref().is_some_and(|set| set.is_match(file_name))
    }
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\r', '\n']).map(strip).filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn is_valid_entry(entry: &str) -> bool {
    !entry.is_empty()
        && !entry.contains(['/', '\\'])
        && !entry.chars().any(char::is_control)
        && !entry.chars().all(|c| c == '.')
}

// `*` matches any characters, `?` matches one character, and everything else is literal. A leading `.` (e.g. `.srt`)
// acts as shorthand for `*.srt` since dotfiles are already skipped as hidden.
fn to_regex(entry: &str) -> String {
    let mut out = String::from("^(?s:");
    let mut last_star = false;
    if entry.starts_with('.') {
        out.push_str(".*");
        last_star = true;
    }
    let mut literal = String::new();
    for c in entry.chars() {
        match c {
            '*' => {
                if !literal.is_empty() {
                    out.push_str(&regex::escape(&literal));
                    literal.clear();
                }
                if !last_star {
                    out.push_str(".*");
                    last_star = true;
                }
            }
            '?' => {
                if !literal.is_empty() {
                    out.push_str(&regex::escape(&literal));
                    literal.clear();
                }
                out.push('.');
                last_star = false;
            }
            other => {
                literal.push(other);
                last_star = false;
            }
        }
    }
    if !literal.is_empty() {
        out.push_str(&regex::escape(&literal));
    }
    out.push_str(")$");
    out
}
