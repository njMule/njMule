// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Searches: the search box's syntax, its expressions and the trees servers and Kad nodes receive.

pub mod fake_file_detector;
pub mod levenshtein;
pub mod result_names;
pub mod search_expr;
pub mod search_manager;
pub mod search_parser;
pub mod search_syntax_error;
pub mod search_tree_codec;
pub mod seen_file_index;
pub mod spam_filter;
pub mod stored_searches;
