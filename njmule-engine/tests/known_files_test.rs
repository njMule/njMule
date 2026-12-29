// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `known.met` and `known2_64.met` keep of shared files.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use njmule_engine::api::upload_priority::UploadPriority;
use njmule_engine::files::hash::file_hasher::{self, FileHashes};
use njmule_engine::files::shared_files::{self, AfterHash, Changes, Finished, Found, SharedFiles};
use njmule_engine::persist::atomic_files;
use njmule_engine::persist::format::known_met::{self, KnownFile};
use njmule_engine::persist::format::known2_met::{self, Entry};
use njmule_engine::protocol::tag::{Tag, TagName, file_tag};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

#[test]
fn should_read_a_damaged_known2_from_its_backup() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_known_met_records(&["a.bin"]);
    lab.given_the_backup_of_known2_holds_the_tree_of("a.bin");
    lab.given_known2_is(&[9, 9, 9]);

    lab.when_the_shares_open_and_close_at_once();

    lab.then_known2_holds_only_the_trees_of(&["a.bin"]);
}

#[test]
fn should_keep_the_trees_before_the_cut_of_a_known2_cut_short() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin", "b.bin"]);
    lab.given_known_met_records(&["a.bin", "b.bin"]);
    lab.given_known2_holds_the_trees_of_cut_short(&["a.bin", "b.bin"]);

    lab.when_the_shares_open_and_close_at_once();

    lab.then_known2_holds_only_the_trees_of(&["a.bin"]);
}

#[test]
fn should_keep_the_records_before_the_cut_of_a_known_met_cut_short() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin", "b.bin"]);
    lab.given_known_met_cut_short_records(&["a.bin", "b.bin"]);

    lab.when_the_shares_open_and_close_at_once();

    lab.then_known_met_records(&["a.bin"]);
}

#[test]
fn should_keep_one_record_for_a_file_whose_date_changes() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_the_files_are_shared_and_recorded();

    lab.when_the_date_of_changes_and_it_is_hashed_again("a.bin");

    lab.then_known_met_holds_one_record_of_at_the_date_it_has_now("a.bin");
}

#[test]
fn should_drop_a_tree_no_record_needs() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_known_met_records(&["a.bin"]);
    lab.given_known2_holds_the_trees_of(&["a.bin"]);
    lab.given_known2_holds_a_tree_no_record_needs();

    lab.when_the_files_are_shared_and_saved();

    lab.then_known2_holds_only_the_trees_of(&["a.bin"]);
}

#[test]
fn should_keep_the_record_but_not_the_tree_of_a_file_unshared_for_over_a_month() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&[]);
    lab.given_known_met_records_a_file_last_shared_days_ago("old.bin", 40);
    lab.given_known_met_records_a_file_last_shared_days_ago("recent.bin", 10);

    lab.when_the_files_are_shared_and_saved();

    lab.then_known_met_records(&["old.bin", "recent.bin"]);
    lab.then_known2_holds_only_the_trees_of(&["recent.bin"]);
}

#[test]
fn should_hash_for_its_tree_a_known_file_shared_without_it() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_known_met_records(&["a.bin"]);

    lab.when_the_files_are_shared();

    lab.then_the_aich_tree_of_is_known("a.bin");
}

#[test]
fn should_write_the_trees_only_when_they_change() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_the_files_are_shared_and_recorded();
    lab.given_known2_was_last_written_long_ago();

    lab.when_only_the_upload_priority_of_changes("a.bin");

    lab.then_known2_was_not_written_again();
}

#[test]
fn should_not_record_a_finished_download_with_the_aich_hash_of_its_link_before_its_own_tree_is_built() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["done.bin"]);
    lab.given_a_download_of_whose_link_gave_another_aich_hash("done.bin");

    lab.when_it_finishes_and_the_shares_close_at_once("done.bin");

    lab.then_known_met_records_without_an_aich_hash("done.bin");
}

#[test]
fn should_mark_a_damaged_known_met_unsaved_on_load() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin", "b.bin"]);
    lab.given_known_met_cut_short_records(&["a.bin", "b.bin"]);

    lab.when_the_shares_are_loaded();

    lab.then_the_known_files_are_unsaved();
}

#[test]
fn should_rescan_a_file_whose_size_changed_with_the_same_date_while_hashing() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["growing.bin"]);
    lab.given_the_shares_are_loaded();

    lab.when_the_file_grows_without_changing_its_date_before_hashing_finishes("growing.bin");

    lab.then_a_rescan_is_requested_and_nothing_is_shared();
}

#[test]
fn should_log_loaded_counts_and_why_files_are_queued_for_hashing() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["fresh.bin", "moved.bin", "resized.bin", "notree.bin"]);
    lab.given_known_met_records(&["moved.bin", "resized.bin", "notree.bin"]);
    lab.given_an_unusable_record_is_appended_to_known_met();
    lab.given_the_file_is_dated_two_hours_later("moved.bin");
    lab.given_the_file_grows_on_disk("resized.bin");

    lab.when_the_shares_load_and_scan_capturing_debug_logs();

    lab.then_the_debug_log_contains("Loaded 3 known files (1 unusable skipped) and 0 AICH trees");
    lab.then_the_debug_log_contains("not in known.met");
    lab.then_the_debug_log_contains("mtime changed by +7200 s");
    lab.then_the_debug_log_contains("size changed");
    lab.then_the_debug_log_contains("missing AICH tree");
}

#[test]
fn should_append_new_aich_trees_to_known2_without_rewriting_existing_entries() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_the_files_are_shared_and_recorded();
    lab.given_the_known2_index_is_noted();

    lab.when_another_file_is_added_shared_and_saved("b.bin");

    lab.then_known2_keeps_the_earlier_offset_of("a.bin");
    lab.then_known2_holds_only_the_trees_of(&["a.bin", "b.bin"]);
    lab.then_the_aich_trees_load_on_demand_after_reopening(&["a.bin", "b.bin"]);
}

#[test]
fn should_keep_in_flight_aich_trees_available_and_restore_them_if_a_save_fails() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin"]);
    lab.given_the_files_are_shared_without_saving();

    lab.when_a_background_save_fails_and_is_retried();

    lab.then_the_aich_tree_was_available_while_in_flight();
    lab.then_known2_holds_only_the_trees_of(&["a.bin"]);
}

#[test]
fn should_stream_known_met_identically_to_buffered_write() {
    let mut lab = Lab::new();
    lab.given_the_incoming_directory_holds(&["a.bin", "b.bin"]);
    lab.given_known_met_records(&["a.bin", "b.bin"]);

    lab.when_known_met_is_written_both_ways();

    lab.then_both_known_met_encodings_are_identical();
}

struct Lab {
    dir: tempfile::TempDir,
    config: PathBuf,
    incoming: PathBuf,
    hashes: HashMap<String, FileHashes>,
    records: Vec<KnownFile>,
    trees: Vec<Entry>,
    shares: Option<SharedFiles>,
    waiting: VecDeque<Found>,
    trees_date: Option<SystemTime>,
    finished: Option<Finished>,
    last_changes: Changes,
    debug_log: String,
    noted_offsets: HashMap<[u8; 20], u64>,
    in_flight_tree_available: bool,
    buffered_known_met: Vec<u8>,
    streamed_known_met: Vec<u8>,
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let incoming = dir.path().join("incoming");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&incoming).unwrap();
        Self {
            dir,
            config,
            incoming,
            hashes: HashMap::new(),
            records: Vec::new(),
            trees: Vec::new(),
            shares: None,
            waiting: VecDeque::new(),
            trees_date: None,
            finished: None,
            last_changes: Changes::default(),
            debug_log: String::new(),
            noted_offsets: HashMap::new(),
            in_flight_tree_available: false,
            buffered_known_met: Vec::new(),
            streamed_known_met: Vec::new(),
        }
    }

    fn given_the_incoming_directory_holds(&mut self, names: &[&str]) {
        for (i, name) in names.iter().enumerate() {
            let file = self.incoming.join(name);
            fs::write(&file, bytes(400_000, i as u64 + 1)).unwrap();
            let result = file_hasher::hash_file(&file).unwrap();
            self.hashes.insert((*name).to_owned(), result);
        }
    }

    fn given_known_met_records(&mut self, names: &[&str]) {
        let now = now_secs();
        for name in names {
            let hash = self.hashes[*name].ed2k.file_hash();
            self.records.push(self.record_for_disk(name, hash, now));
        }
        fs::write(self.config.join(shared_files::KNOWN_FILE_NAME), known_met::write(&self.records).unwrap()).unwrap();
    }

    fn given_known_met_cut_short_records(&mut self, names: &[&str]) {
        let now = now_secs();
        for name in names {
            let hash = self.hashes[*name].ed2k.file_hash();
            self.records.push(self.record_for_disk(name, hash, now));
        }
        let data = known_met::write(&self.records).unwrap();
        fs::write(self.config.join(shared_files::KNOWN_FILE_NAME), &data[..data.len() - 5]).unwrap();
    }

    fn given_known_met_records_a_file_last_shared_days_ago(&mut self, name: &str, days: u64) {
        let seed: u64 = name.bytes().fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(u64::from(b)));
        let content = bytes(300_000, seed);
        let result =
            file_hasher::hash(&mut content.as_slice(), content.len() as u64, |_| ControlFlow::Continue(())).unwrap();
        let last_shared = now_secs() - days * 86_400;
        let record = KnownFile {
            mtime: 1_700_000_000,
            file_hash: result.ed2k.file_hash(),
            part_hashes: result.ed2k.part_hashes().to_vec(),
            tags: vec![
                Tag::String { name: TagName::id(file_tag::FILENAME), value: name.to_owned() },
                Tag::Int { name: TagName::id(file_tag::FILESIZE), value: result.ed2k.size() },
                Tag::String {
                    name: TagName::id(file_tag::AICH_HASH),
                    value: data_encoding::BASE32_NOPAD.encode(&result.aich.as_ref().unwrap().master_hash()),
                },
                Tag::Int { name: TagName::id(file_tag::LASTSHARED), value: last_shared },
            ],
        };
        self.trees.push(entry_of(&result));
        self.records.push(record);
        self.hashes.insert(name.to_owned(), result);
        fs::write(self.config.join(shared_files::KNOWN_FILE_NAME), known_met::write(&self.records).unwrap()).unwrap();
        fs::write(self.config.join(shared_files::KNOWN2_FILE_NAME), known2_met::write(&self.trees).unwrap()).unwrap();
    }

    fn given_a_download_of_whose_link_gave_another_aich_hash(&mut self, name: &str) {
        let result = &self.hashes[name];
        self.finished = Some(Finished {
            hash: result.ed2k.file_hash(),
            size: result.ed2k.size(),
            part_hashes: result.ed2k.part_hashes().to_vec(),
            aich_hash: Some(tree('L')),
        });
    }

    fn given_the_backup_of_known2_holds_the_tree_of(&self, name: &str) {
        let known2 = self.config.join(shared_files::KNOWN2_FILE_NAME);
        let bak = atomic_files::bak_path(&known2);
        fs::write(bak, known2_met::write(&[entry_of(&self.hashes[name])]).unwrap()).unwrap();
    }

    fn given_known2_is(&self, content: &[u8]) {
        fs::write(self.config.join(shared_files::KNOWN2_FILE_NAME), content).unwrap();
    }

    fn given_known2_holds_the_trees_of(&mut self, names: &[&str]) {
        for name in names {
            self.trees.push(entry_of(&self.hashes[*name]));
        }
        fs::write(self.config.join(shared_files::KNOWN2_FILE_NAME), known2_met::write(&self.trees).unwrap()).unwrap();
    }

    fn given_known2_holds_the_trees_of_cut_short(&mut self, names: &[&str]) {
        for name in names {
            self.trees.push(entry_of(&self.hashes[*name]));
        }
        let data = known2_met::write(&self.trees).unwrap();
        fs::write(self.config.join(shared_files::KNOWN2_FILE_NAME), &data[..data.len() - 7]).unwrap();
    }

    fn given_known2_holds_a_tree_no_record_needs(&mut self) {
        self.trees.push(Entry { master_hash: tree('Q'), block_hashes: vec![tree('R')] });
        fs::write(self.config.join(shared_files::KNOWN2_FILE_NAME), known2_met::write(&self.trees).unwrap()).unwrap();
    }

    fn given_the_files_are_shared_and_recorded(&mut self) {
        self.open_and_scan();
        self.close();
        self.open_and_scan();
    }

    fn given_known2_was_last_written_long_ago(&mut self) {
        let old = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        set_modified(&self.config.join(shared_files::KNOWN2_FILE_NAME), old);
        self.trees_date =
            Some(fs::metadata(self.config.join(shared_files::KNOWN2_FILE_NAME)).unwrap().modified().unwrap());
    }

    fn given_the_shares_are_loaded(&mut self) {
        self.load();
    }

    fn given_an_unusable_record_is_appended_to_known_met(&mut self) {
        self.records.push(KnownFile {
            mtime: 1_700_000_000,
            file_hash: [0xAB; 16],
            part_hashes: Vec::new(),
            tags: vec![Tag::Int { name: TagName::id(file_tag::FILESIZE), value: 123 }],
        });
        fs::write(self.config.join(shared_files::KNOWN_FILE_NAME), known_met::write(&self.records).unwrap()).unwrap();
    }

    fn given_the_file_is_dated_two_hours_later(&self, name: &str) {
        let file = self.incoming.join(name);
        let current = fs::metadata(&file).unwrap().modified().unwrap();
        set_modified(&file, current + Duration::from_secs(7_200));
    }

    fn given_the_file_grows_on_disk(&self, name: &str) {
        let file = self.incoming.join(name);
        fs::write(&file, bytes(450_000, 99)).unwrap();
    }

    fn given_the_known2_index_is_noted(&mut self) {
        let mut file = fs::File::open(self.config.join(shared_files::KNOWN2_FILE_NAME)).unwrap();
        self.noted_offsets =
            known2_met::index_from(&mut file).unwrap().into_iter().map(|e| (e.master_hash, e.offset)).collect();
    }

    fn given_the_files_are_shared_without_saving(&mut self) {
        self.open_and_scan();
    }

    fn when_another_file_is_added_shared_and_saved(&mut self, name: &str) {
        let file = self.incoming.join(name);
        fs::write(&file, bytes(400_000, 77)).unwrap();
        self.hashes.insert(name.to_owned(), file_hasher::hash_file(&file).unwrap());
        self.scan();
        self.close();
    }

    fn when_a_background_save_fails_and_is_retried(&mut self) {
        let hash = self.hashes["a.bin"].ed2k.file_hash();
        let shares = self.shares.as_mut().unwrap();
        let snapshot = shares.take_save();
        let need_compact = snapshot.needs_compact();
        self.in_flight_tree_available = shares.aich_tree(&hash).is_some();
        drop(snapshot);
        shares.restore_unsaved(need_compact);
        shares.save().unwrap();
    }

    fn when_known_met_is_written_both_ways(&mut self) {
        self.buffered_known_met = known_met::write(&self.records).unwrap();
        known_met::write_to(&mut self.streamed_known_met, &self.records).unwrap();
    }

    fn when_the_shares_are_loaded(&mut self) {
        self.load();
    }

    fn when_the_file_grows_without_changing_its_date_before_hashing_finishes(&mut self, name: &str) {
        let path = self.incoming.join(name);
        let date = mtime_secs(&path);
        let found = Found { path, name: name.to_owned(), size: 300_000, mtime: date };
        let hashed = self.hashes[name].clone();
        let after = AfterHash::Present { size: hashed.ed2k.size(), mtime: date };
        self.last_changes = self.shares.as_mut().unwrap().hashed_with(found, Ok(hashed), after);
    }

    fn when_the_shares_load_and_scan_capturing_debug_logs(&mut self) {
        let buffer = LogBuffer::default();
        let writer = buffer.clone();
        let _ = tracing::subscriber::set_global_default(AlwaysCheck);
        tracing::callsite::rebuild_interest_cache();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            self.load();
            let listing = shared_files::list(&self.shares.as_ref().unwrap().places());
            self.last_changes = self.shares.as_mut().unwrap().scanned(listing);
        });
        self.debug_log = buffer.text();
    }

    fn when_the_shares_open_and_close_at_once(&mut self) {
        self.load();
        self.close();
    }

    fn when_it_finishes_and_the_shares_close_at_once(&mut self, name: &str) {
        self.load();
        let file = self.incoming.join(name);
        let finished = self.finished.take().unwrap();
        let _ = self.shares.as_mut().unwrap().finished(&file, finished);
        self.close();
    }

    fn when_the_files_are_shared(&mut self) {
        self.open_and_scan();
    }

    fn when_the_files_are_shared_and_saved(&mut self) {
        self.open_and_scan();
        self.close();
    }

    fn when_the_date_of_changes_and_it_is_hashed_again(&mut self, name: &str) {
        let file = self.incoming.join(name);
        let current = fs::metadata(&file).unwrap().modified().unwrap();
        let moved = current + Duration::from_secs(100);
        set_modified(&file, moved);
        self.scan();
        self.close();
    }

    fn when_only_the_upload_priority_of_changes(&mut self, name: &str) {
        let hash = self.hashes[name].ed2k.file_hash();
        assert!(self.shares.as_mut().unwrap().set_priority(&hash, UploadPriority::High));
        self.close();
    }

    fn then_the_aich_tree_of_is_known(&mut self, name: &str) {
        let hash = self.hashes[name].ed2k.file_hash();
        assert!(self.shares.as_mut().unwrap().aich_tree(&hash).is_some());
    }

    fn then_known_met_holds_one_record_of_at_the_date_it_has_now(&self, name: &str) {
        let date = mtime_secs(&self.incoming.join(name));
        let matching: Vec<_> = self.known_met().into_iter().filter(|r| r.name() == Some(name)).collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].mtime, date);
    }

    fn then_known_met_records_without_an_aich_hash(&self, name: &str) {
        let matching: Vec<_> = self.known_met().into_iter().filter(|r| r.name() == Some(name)).collect();
        assert_eq!(matching.len(), 1);
        assert!(matching[0].aich_hash().is_none());
    }

    fn then_known_met_records(&self, names: &[&str]) {
        let mut actual: Vec<String> = self.known_met().into_iter().map(|r| r.name().unwrap().to_owned()).collect();
        let mut expected: Vec<String> = names.iter().map(|s| (*s).to_owned()).collect();
        actual.sort();
        expected.sort();
        assert_eq!(actual, expected);
    }

    fn then_known2_holds_only_the_trees_of(&self, names: &[&str]) {
        let mut expected: Vec<[u8; 20]> =
            names.iter().map(|name| self.hashes[*name].aich.as_ref().unwrap().master_hash()).collect();
        let mut actual: Vec<[u8; 20]> =
            known2_met::read(&fs::read(self.config.join(shared_files::KNOWN2_FILE_NAME)).unwrap())
                .unwrap()
                .into_iter()
                .map(|e| e.master_hash)
                .collect();
        expected.sort();
        actual.sort();
        assert_eq!(actual, expected);
    }

    fn then_known2_was_not_written_again(&self) {
        let now = fs::metadata(self.config.join(shared_files::KNOWN2_FILE_NAME)).unwrap().modified().unwrap();
        assert_eq!(now, self.trees_date.unwrap());
        let records = self.known_met();
        assert_eq!(records.len(), 1);
        assert!(records[0].upload_priority().is_some());
    }

    fn then_the_known_files_are_unsaved(&self) {
        assert!(self.shares.as_ref().unwrap().is_unsaved());
    }

    fn then_a_rescan_is_requested_and_nothing_is_shared(&self) {
        assert!(self.last_changes.rescan);
        assert!(self.last_changes.sharing.is_empty());
        assert_eq!(self.shares.as_ref().unwrap().files().count(), 0);
    }

    fn then_the_debug_log_contains(&self, snippet: &str) {
        assert!(self.debug_log.contains(snippet), "missing {snippet:?} in:\n{}", self.debug_log);
    }

    fn then_known2_keeps_the_earlier_offset_of(&self, name: &str) {
        let master = self.hashes[name].aich.as_ref().unwrap().master_hash();
        let mut file = fs::File::open(self.config.join(shared_files::KNOWN2_FILE_NAME)).unwrap();
        let offsets: HashMap<[u8; 20], u64> =
            known2_met::index_from(&mut file).unwrap().into_iter().map(|e| (e.master_hash, e.offset)).collect();
        assert_eq!(offsets.get(&master), self.noted_offsets.get(&master));
    }

    fn then_the_aich_trees_load_on_demand_after_reopening(&mut self, names: &[&str]) {
        self.open_and_scan();
        for name in names {
            let hash = self.hashes[*name].ed2k.file_hash();
            let expected = self.hashes[*name].aich.as_ref().unwrap().master_hash();
            let loaded = self.shares.as_mut().unwrap().aich_tree(&hash).unwrap();
            assert_eq!(loaded.master_hash(), expected);
        }
    }

    fn then_the_aich_tree_was_available_while_in_flight(&self) {
        assert!(self.in_flight_tree_available);
    }

    fn then_both_known_met_encodings_are_identical(&self) {
        assert_eq!(self.streamed_known_met, self.buffered_known_met);
    }

    fn load(&mut self) {
        let mut shares = SharedFiles::load(&self.config);
        shares.set_folders(vec![self.incoming.clone()], vec![self.dir.path().join("temp")]);
        self.shares = Some(shares);
    }

    fn open_and_scan(&mut self) {
        self.load();
        self.scan();
    }

    fn scan(&mut self) {
        let listing = shared_files::list(&self.shares.as_ref().unwrap().places());
        let changes = self.shares.as_mut().unwrap().scanned(listing);
        self.drain_hashes(changes);
    }

    fn drain_hashes(&mut self, changes: Changes) {
        self.waiting.extend(changes.to_hash);
        while let Some(found) = self.waiting.pop_front() {
            let hashed = shared_files::hash(&found).map_err(|e| e.to_string());
            let more = self.shares.as_mut().unwrap().hashed(found, hashed);
            self.waiting.extend(more.to_hash);
        }
    }

    fn close(&mut self) {
        if let Some(mut shares) = self.shares.take() {
            shares.close().unwrap();
        }
    }

    fn known_met(&self) -> Vec<KnownFile> {
        known_met::read(&fs::read(self.config.join(shared_files::KNOWN_FILE_NAME)).unwrap()).unwrap()
    }

    fn record_for_disk(&self, name: &str, hash: [u8; 16], last_shared: u64) -> KnownFile {
        let file = self.incoming.join(name);
        let mut tags = vec![
            Tag::String { name: TagName::id(file_tag::FILENAME), value: name.to_owned() },
            Tag::Int { name: TagName::id(file_tag::FILESIZE), value: fs::metadata(&file).unwrap().len() },
        ];
        if let Some(aich) = &self.hashes[name].aich {
            tags.push(Tag::String {
                name: TagName::id(file_tag::AICH_HASH),
                value: data_encoding::BASE32_NOPAD.encode(&aich.master_hash()),
            });
        }
        tags.push(Tag::Int { name: TagName::id(file_tag::LASTSHARED), value: last_shared });
        KnownFile { mtime: mtime_secs(&file), file_hash: hash, part_hashes: Vec::new(), tags }
    }
}

fn entry_of(result: &FileHashes) -> Entry {
    let aich = result.aich.as_ref().unwrap();
    Entry { master_hash: aich.master_hash(), block_hashes: aich.block_hashes().to_vec() }
}

fn tree(letter: char) -> [u8; 20] {
    data_encoding::BASE32_NOPAD.decode(letter.to_string().repeat(32).as_bytes()).unwrap().try_into().unwrap()
}

fn bytes(size: usize, seed: u64) -> Vec<u8> {
    let mut data = vec![0u8; size];
    StdRng::seed_from_u64(seed).fill(&mut data[..]);
    data
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn mtime_secs(file: &Path) -> u32 {
    fs::metadata(file).unwrap().modified().unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs() as u32
}

fn set_modified(file: &Path, time: SystemTime) {
    fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
}

// Keeps callsite interest at `sometimes` so parallel tests never cache `Interest::never()`.
struct AlwaysCheck;

impl tracing::Subscriber for AlwaysCheck {
    fn register_callsite(&self, _metadata: &'static tracing::Metadata<'static>) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }

    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        false
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, _event: &tracing::Event<'_>) {}

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl LogBuffer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
