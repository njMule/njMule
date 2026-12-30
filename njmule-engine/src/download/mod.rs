// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Downloads: their part files, the sessions with their sources and the sources themselves.

pub mod block_inflater;
pub mod corruption_black_box;
pub mod download_manager;
pub mod download_queue;
pub mod download_session;
pub mod endgame_trim;
pub mod finished_downloads;
pub mod fruitless_ledger;
pub mod import_parts;
pub mod known_sources;
pub mod local_copy_scan;
