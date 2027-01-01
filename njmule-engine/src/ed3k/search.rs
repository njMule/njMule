// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyword searches on Kad (`Protocol.md` §10.3): a search of the engine looked up under its longest word, whose
//! answers are then held against the whole expression.

use std::collections::{HashMap, HashSet};

use crate::api::search_result::SearchResult;
use crate::ed3k::dht::{Member, Outcome, unix_now};
use crate::ed3k::kad::{TokenisedName, keyword_target, tokenise_name};
use crate::ed3k::records::{Checking, checked};
use crate::ed3k::wire::{FileInfo, KadKind, Query};
use crate::files::file_types;
use crate::protocol::tag::file_tag;
use crate::search::search_expr::{Comparison, SearchExpr};

const MAX_TERMS: usize = 64;

/// A file some publishers say has both hashes.
#[derive(Debug, Clone, PartialEq)]
pub struct FoundFile {
    pub root: [u8; 32],
    pub ed2k: [u8; 16],
    pub info: FileInfo,
    /// Nodes that published it.
    pub publishers: u32,
}

/// The target a search is looked up under and what its records must match; none without a word to look up.
pub fn query(expression: &SearchExpr) -> Option<([u8; 16], Query)> {
    let (mut all, mut none) = (Vec::new(), Vec::new());
    gather(expression, &mut all, &mut none);
    // The longest word lands on the least crowded target; the first of equally long ones.
    let longest = all.iter().filter(|word| word.len() >= 2).max_by_key(|word| word.len()).map(String::len)?;
    let at = all.iter().position(|word| word.len() == longest)?;
    let word = all.remove(at);
    all.retain(|other| *other != word);
    all.truncate(MAX_TERMS);
    none.truncate(MAX_TERMS.saturating_sub(all.len()));
    Some((keyword_target(0, &word), Query { all, none, ..Query::default() }))
}

// The words every result has, and those none has.
fn gather(expression: &SearchExpr, all: &mut Vec<String>, none: &mut Vec<String>) {
    match expression {
        SearchExpr::And(left, right) => {
            gather(left, all, none);
            gather(right, all, none);
        }
        SearchExpr::Keyword(text) => {
            for word in tokenise_name(text).words {
                if !all.contains(&word) {
                    all.push(word);
                }
            }
        }
        SearchExpr::Not(left, right) => {
            gather(left, all, none);
            if let SearchExpr::Keyword(text) = right.as_ref()
                && let [only] = tokenise_name(text).words.as_slice()
            {
                none.push(only.clone());
            }
        }
        // Either side may be the one that matches: checked on the results alone.
        SearchExpr::Or(..) | SearchExpr::StringAttr { .. } | SearchExpr::NumericAttr { .. } => {}
    }
}

/// Whether a file matches the whole expression.
pub fn accepts(expression: &SearchExpr, file: &FileInfo) -> bool {
    holds(expression, file, &tokenise_name(&file.name))
}

fn holds(expression: &SearchExpr, file: &FileInfo, name: &TokenisedName) -> bool {
    match expression {
        SearchExpr::And(left, right) => holds(left, file, name) && holds(right, file, name),
        SearchExpr::Or(left, right) => holds(left, file, name) || holds(right, file, name),
        SearchExpr::Not(left, right) => holds(left, file, name) && !holds(right, file, name),
        SearchExpr::Keyword(text) => {
            let words = tokenise_name(text).words;
            if text.starts_with('"') {
                // A phrase: its words one after the other.
                let length = words.len().max(1);
                return name.words.windows(length).any(|run| run == words);
            }
            words.iter().all(|word| name.words.contains(word))
        }
        SearchExpr::StringAttr { tag, value } => match *tag {
            file_tag::FILETYPE => file_types::is_a(value, &file.name),
            file_tag::FILEFORMAT => name.extension.as_deref().is_some_and(|ext| ext.eq_ignore_ascii_case(value)),
            _ => true,
        },
        SearchExpr::NumericAttr { tag, comparison, value } => match *tag {
            file_tag::FILESIZE => compares(file.size, *comparison, *value),
            file_tag::SOURCES => compares(u64::from(file.sources), *comparison, *value),
            _ => true,
        },
    }
}

fn compares(left: u64, comparison: Comparison, right: u64) -> bool {
    match comparison {
        Comparison::Equal => left == right,
        Comparison::Greater => left > right,
        Comparison::Less => left < right,
        Comparison::GreaterEqual => left >= right,
        Comparison::LessEqual => left <= right,
        Comparison::NotEqual => left != right,
    }
}

// The root and the eD2K hash of a file, and the keys it was published with.
type Hashes = ([u8; 32], [u8; 16]);
type Publishers = HashSet<[u8; 32]>;

/// The files in the answers of a search under `target` that match `expression` and can be downloaded: those whose
/// publishers gave their eD2K hash too.
pub fn files(outcomes: &[Outcome], target: &[u8; 16], expression: &SearchExpr) -> Vec<FoundFile> {
    let now = unix_now();
    let mut found: HashMap<Hashes, (FileInfo, Publishers)> = HashMap::new();
    for Member { answer, .. } in outcomes.iter().flat_map(|outcome| &outcome.members) {
        for signed in &answer.files {
            let key = usize::try_from(signed.key).ok().and_then(|at| answer.keys.get(at));
            let Some(key) = key.and_then(|key| <[u8; 32]>::try_from(key.as_slice()).ok()) else {
                continue;
            };
            let record = checked(signed, &key, KadKind::Keyword, target, now, Checking::Searching);
            let Some(info) = record.and_then(|record| record.file).filter(|info| accepts(expression, info)) else {
                continue;
            };
            let (Ok(root), Ok(ed2k)) = (info.root.as_slice().try_into(), info.ed2k.as_slice().try_into()) else {
                continue;
            };
            let (known, publishers) = found.entry((root, ed2k)).or_insert_with(|| (info.clone(), HashSet::new()));
            known.sources = known.sources.max(info.sources);
            publishers.insert(key);
        }
    }
    let count = |publishers: Publishers| u32::try_from(publishers.len()).unwrap_or(u32::MAX);
    found
        .into_iter()
        .map(|((root, ed2k), (info, publishers))| FoundFile { root, ed2k, info, publishers: count(publishers) })
        .collect()
}

/// A file as the engine's searches show it.
pub fn result(file: &FoundFile) -> SearchResult {
    let sources = file.info.sources.max(file.publishers);
    SearchResult::new(
        file.ed2k,
        &file.info.name,
        file.info.size,
        sources,
        Some(sources),
        file_types::of(&file.info.name),
    )
}
