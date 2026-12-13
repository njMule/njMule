// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exclusion patterns for shared files: syntax, preferences persistence, scanning, rename/finished guards, and live
//! updates through the engine.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::config::preferences::{self, Preferences};
use njmule_engine::engine::Engine;
use njmule_engine::files::hash::ed2k;
use njmule_engine::files::share_exclude::ShareExcludeFilter;
use njmule_engine::files::shared_files::{self, Changes, Finished, Found, RenameError, SharedFiles};
use njmule_engine::persist::preferences_codec;

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn should_exclude_extensions_with_wildcard_or_leading_dot() {
    let mut lab = FilterLab::default();
    lab.given_the_patterns("*.srt\n.nfo\n.tar.gz");

    lab.when_names_are_checked(&[
        ("movie.srt", true),
        ("MOVIE.SRT", true),
        ("notes.nfo", true),
        ("backup.TAR.GZ", true),
        ("moviesrt", false),
        ("movie.srt.mkv", false),
        ("movie.mkv", false),
    ]);

    lab.then_each_matches_as_expected();
}

#[test]
fn should_match_wildcard_and_exact_patterns_case_insensitively() {
    let mut lab = FilterLab::default();
    lab.given_the_patterns("sample*\n*trailer*\ntrack?.mp3\nREADME");

    lab.when_names_are_checked(&[
        ("sample.mkv", true),
        ("SAMPLE-01.avi", true),
        ("mysample.mkv", false),
        ("Movie.Trailer.HD.mp4", true),
        ("track1.mp3", true),
        ("trackA.mp3", true),
        ("track10.mp3", false),
        ("readme", true),
        ("README.txt", false),
    ]);

    lab.then_each_matches_as_expected();
}

#[test]
fn should_treat_regex_metacharacters_as_literals() {
    let mut lab = FilterLab::default();
    lab.given_the_patterns("[Release]*\nclip (1).mp4\na+b.txt");

    lab.when_names_are_checked(&[
        ("[Release] Film.mkv", true),
        ("R Film.mkv", false),
        ("clip (1).mp4", true),
        ("clip 1.mp4", false),
        ("a+b.txt", true),
        ("aab.txt", false),
    ]);

    lab.then_each_matches_as_expected();
}

#[test]
fn should_ignore_blank_lines_and_comments() {
    let mut lab = FilterLab::default();
    lab.given_the_patterns("# subtitles\n\n  *.srt  \r\n# more comments\n");

    lab.when_names_are_checked(&[("film.srt", true), ("# subtitles", false), ("film.mkv", false)]);

    lab.then_each_matches_as_expected();
}

#[test]
fn should_refuse_invalid_patterns_in_preferences() {
    for invalid in ["sub/*.srt", "dir\\*.nfo", ".", "..", "bad\u{0007}.srt"] {
        let mut lab = PreferencesLab::default();
        lab.given_the_share_exclude(&format!("# ok\n*.srt\n{invalid}\n.nfo"));

        lab.when_preferences_are_validated();

        lab.then_validation_fails_mentioning(invalid);
        lab.then_first_invalid_entry_is(invalid);
    }
}

#[test]
fn should_refuse_share_exclude_above_maximum_length() {
    let mut lab = PreferencesLab::default();
    lab.given_the_share_exclude(&"*.srt\n".repeat(preferences::MAX_SHARE_EXCLUDE / 6 + 1));

    lab.when_preferences_are_validated();

    lab.then_validation_fails_mentioning(&format!("at most {}", preferences::MAX_SHARE_EXCLUDE));
}

#[test]
fn should_round_trip_multiline_share_exclude_through_preferences_file() {
    let mut lab = PreferencesLab::default();
    lab.given_the_share_exclude("# subtitles and info\n*.srt\n.nfo\nsample*");

    lab.when_saved_and_reloaded();

    lab.then_loaded_share_exclude_is("# subtitles and info\n*.srt\n.nfo\nsample*");
}

#[test]
fn should_revert_only_share_exclude_when_file_holds_an_invalid_entry() {
    let mut lab = PreferencesLab::default();
    lab.given_a_file_with("share.exclude=*.srt\\nsub/*.nfo\nnet.tcpPort=5555\n");

    lab.when_file_is_loaded();

    lab.then_loaded_share_exclude_is("");
    lab.then_loaded_tcp_port_is(5555);
}

#[test]
fn should_exclude_matching_files_in_incoming_and_shared_folders() {
    let mut lab = ScanLab::new();
    lab.given_incoming_holds(&["episode.mkv", "episode.srt", "notes.NFO"]);
    lab.given_shared_folder_holds(&["movie.mkv", "movie.sub", "sample_clip.avi", "sub/extra.srt", "sub/bonus.mkv"]);
    lab.given_the_exclusion_filter("*.srt\n.sub\n.nfo\nsample*");

    lab.when_scanned_and_hashed();

    lab.then_only_these_are_shared(&["bonus.mkv", "episode.mkv", "movie.mkv"]);
}

#[test]
fn should_unshare_and_re_share_files_when_exclusion_filter_changes() {
    let mut lab = ScanLab::new();
    lab.given_incoming_holds(&["movie.mkv", "movie.srt"]);
    lab.when_scanned_and_hashed();
    lab.then_only_these_are_shared(&["movie.mkv", "movie.srt"]);

    lab.given_the_exclusion_filter("*.srt");
    lab.when_rescanned();
    lab.then_only_these_are_shared(&["movie.mkv"]);

    lab.given_the_exclusion_filter("");
    lab.when_rescanned();
    lab.then_only_these_are_shared(&["movie.mkv", "movie.srt"]);
    lab.then_last_scan_queued_no_hashing();
}

#[test]
fn should_not_share_a_file_excluded_while_hashing() {
    let mut lab = ScanLab::new();
    lab.given_incoming_holds(&["movie.mkv", "movie.srt"]);

    lab.when_scanned_then_excluded_before_hashing_finishes("*.srt");

    lab.then_only_these_are_shared(&["movie.mkv"]);
}

#[test]
fn should_not_share_a_finished_download_matching_the_exclusion_filter() {
    let mut lab = ScanLab::new();
    lab.given_incoming_holds(&["subtitles.srt"]);
    lab.given_the_exclusion_filter(".srt");

    lab.when_download_finishes("subtitles.srt");

    lab.then_only_these_are_shared(&[]);
}

#[test]
fn should_refuse_renaming_a_shared_file_to_an_excluded_name() {
    let mut lab = ScanLab::new();
    lab.given_incoming_holds(&["movie.mkv"]);
    lab.given_the_exclusion_filter("*.srt");
    lab.when_scanned_and_hashed();

    lab.when_shared_file_is_renamed("movie.mkv", "movie.srt");

    lab.then_rename_was_refused_as_never_shared("movie.srt");
}

#[tokio::test]
async fn should_apply_share_exclude_live_when_preferences_change() {
    let mut lab = EngineLab::new();
    lab.given_a_running_engine().await;
    lab.given_a_shared_folder_with(&[
        ("movie.mkv", b"video bytes"),
        ("movie.srt", b"sub bytes"),
        ("info.nfo", b"info"),
    ])
    .await;
    lab.then_engine_shares(&["info.nfo", "movie.mkv", "movie.srt"]).await;

    lab.when_share_exclude_preference_is_set("*.srt\n.nfo");
    lab.then_engine_shares(&["movie.mkv"]).await;

    lab.when_share_exclude_preference_is_set("");
    lab.then_engine_shares(&["info.nfo", "movie.mkv", "movie.srt"]).await;
}

#[derive(Default)]
struct FilterLab {
    filter: ShareExcludeFilter,
    checks: Vec<(String, bool, bool)>,
}

impl FilterLab {
    fn given_the_patterns(&mut self, patterns: &str) {
        self.filter = ShareExcludeFilter::parse(patterns).unwrap();
    }

    fn when_names_are_checked(&mut self, cases: &[(&str, bool)]) {
        self.checks = cases
            .iter()
            .map(|(name, expected)| ((*name).to_owned(), self.filter.is_excluded(name), *expected))
            .collect();
    }

    fn then_each_matches_as_expected(&self) {
        for (name, actual, expected) in &self.checks {
            assert_eq!(actual, expected, "pattern match for {name:?}");
        }
    }
}

#[derive(Default)]
struct PreferencesLab {
    raw: String,
    file_text: String,
    validated: Option<Result<Preferences, String>>,
    loaded: Option<Preferences>,
}

impl PreferencesLab {
    fn given_the_share_exclude(&mut self, text: &str) {
        self.raw = text.to_owned();
    }

    fn given_a_file_with(&mut self, text: &str) {
        self.file_text = text.to_owned();
    }

    fn when_preferences_are_validated(&mut self) {
        self.validated = Some(Preferences { share_exclude: self.raw.clone(), ..Preferences::default() }.validated());
    }

    fn when_saved_and_reloaded(&mut self) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(preferences_codec::FILE_NAME);
        let prefs = Preferences { share_exclude: self.raw.clone(), ..Preferences::default() }.validated().unwrap();
        preferences_codec::save(&file, &prefs).unwrap();
        self.loaded = Some(preferences_codec::load(&file).unwrap());
    }

    fn when_file_is_loaded(&mut self) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(preferences_codec::FILE_NAME);
        fs::write(&file, &self.file_text).unwrap();
        self.loaded = Some(preferences_codec::load(&file).unwrap());
    }

    fn then_validation_fails_mentioning(&self, fragment: &str) {
        let err = self.validated.as_ref().unwrap().as_ref().unwrap_err();
        assert!(err.contains(fragment), "expected {fragment:?} in {err:?}");
    }

    fn then_first_invalid_entry_is(&self, expected: &str) {
        assert_eq!(preferences::invalid_share_exclude_entry(&self.raw).as_deref(), Some(expected));
    }

    fn then_loaded_share_exclude_is(&self, expected: &str) {
        assert_eq!(self.loaded.as_ref().unwrap().share_exclude, expected);
    }

    fn then_loaded_tcp_port_is(&self, expected: u16) {
        assert_eq!(self.loaded.as_ref().unwrap().tcp_port, expected);
    }
}

struct ScanLab {
    dir: tempfile::TempDir,
    incoming: PathBuf,
    shared: PathBuf,
    shares: SharedFiles,
    last_queued: usize,
    rename_result: Option<Result<(), RenameError>>,
}

impl ScanLab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let incoming = dir.path().join("incoming");
        let shared = dir.path().join("shared");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&incoming).unwrap();
        fs::create_dir_all(&shared).unwrap();
        let mut shares = SharedFiles::load(&config);
        shares.set_folders(vec![incoming.clone()], vec![dir.path().join("temp")]);
        Self { dir, incoming, shared, shares, last_queued: 0, rename_result: None }
    }

    fn given_incoming_holds(&self, names: &[&str]) {
        for (i, name) in names.iter().enumerate() {
            fs::write(self.incoming.join(name), format!("incoming-{i}-{name}")).unwrap();
        }
    }

    fn given_shared_folder_holds(&mut self, rel_paths: &[&str]) {
        for (i, rel) in rel_paths.iter().enumerate() {
            let full = self.shared.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(full, format!("shared-{i}-{rel}")).unwrap();
        }
        self.shares.add_directory(&self.shared, true).unwrap();
    }

    fn given_the_exclusion_filter(&mut self, patterns: &str) {
        self.shares.set_exclude(ShareExcludeFilter::parse(patterns).unwrap());
    }

    fn when_scanned_and_hashed(&mut self) {
        let changes = self.scan();
        self.hash_all(changes);
    }

    fn when_rescanned(&mut self) {
        let changes = self.scan();
        self.hash_all(changes);
    }

    fn when_scanned_then_excluded_before_hashing_finishes(&mut self, patterns: &str) {
        let changes = self.scan();
        self.shares.set_exclude(ShareExcludeFilter::parse(patterns).unwrap());
        self.hash_all(changes);
    }

    fn when_download_finishes(&mut self, name: &str) {
        let path = self.incoming.join(name);
        let data = fs::read(&path).unwrap();
        let finished =
            Finished { hash: ed2k::md4(&data), size: data.len() as u64, part_hashes: Vec::new(), aich_hash: None };
        let changes = self.shares.finished(&path, finished);
        self.hash_all(changes);
    }

    fn when_shared_file_is_renamed(&mut self, current: &str, new_name: &str) {
        let hash = self.shares.files().find(|f| f.name == current).unwrap().hash;
        self.rename_result = Some(self.shares.rename(&hash, new_name).map(|_| ()));
    }

    fn scan(&mut self) -> Changes {
        let _ = &self.dir;
        let listing = shared_files::list(&self.shares.places());
        let changes = self.shares.scanned(listing);
        self.last_queued = changes.to_hash.len();
        changes
    }

    fn hash_all(&mut self, changes: Changes) {
        let mut queue: VecDeque<Found> = changes.to_hash.into();
        while let Some(found) = queue.pop_front() {
            let hashed = shared_files::hash(&found).map_err(|e| e.to_string());
            let more = self.shares.hashed(found, hashed);
            queue.extend(more.to_hash);
        }
    }

    fn then_only_these_are_shared(&self, expected: &[&str]) {
        let mut actual: Vec<String> = self.shares.files().map(|f| f.name.clone()).collect();
        actual.sort();
        let mut wanted: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        wanted.sort();
        assert_eq!(actual, wanted);
    }

    fn then_last_scan_queued_no_hashing(&self) {
        assert_eq!(self.last_queued, 0);
    }

    fn then_rename_was_refused_as_never_shared(&self, expected_name: &str) {
        match self.rename_result.as_ref().unwrap() {
            Err(RenameError::NeverShared(name)) => assert_eq!(name, expected_name),
            other => panic!("expected NeverShared({expected_name:?}), got {other:?}"),
        }
    }
}

struct EngineLab {
    root: tempfile::TempDir,
    dirs: AppDirectories,
    engine: Option<Engine>,
}

impl EngineLab {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirectories::under_root(&root.path().join("profile")).unwrap();
        Self { root, dirs, engine: None }
    }

    async fn given_a_running_engine(&mut self) {
        let engine = within(Engine::start(self.dirs.clone())).await.unwrap();
        self.engine = Some(engine);
    }

    async fn given_a_shared_folder_with(&self, files: &[(&str, &[u8])]) {
        let folder = self.root.path().join("share");
        fs::create_dir_all(&folder).unwrap();
        for (name, bytes) in files {
            fs::write(folder.join(name), bytes).unwrap();
        }
        within(self.engine().share_directory(folder, true)).await.unwrap();
    }

    fn when_share_exclude_preference_is_set(&self, patterns: &str) {
        let changes = BTreeMap::from([("share.exclude".to_owned(), patterns.to_owned())]);
        self.engine().update_preferences(&changes).unwrap();
    }

    async fn then_engine_shares(&self, expected: &[&str]) {
        let mut wanted: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        wanted.sort();
        let deadline = tokio::time::Instant::now().checked_add(WAIT).unwrap();
        loop {
            let mut actual: Vec<String> =
                within(self.engine().shared_files()).await.into_iter().map(|f| f.name).collect();
            actual.sort();
            if actual == wanted {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for shared files {wanted:?}, saw {actual:?}"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    fn engine(&self) -> Engine {
        self.engine.clone().expect("a running engine")
    }
}

impl Drop for EngineLab {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.take() {
            tokio::spawn(async move { engine.stop().await });
        }
    }
}

async fn within<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, work).await.expect("answered in time")
}
