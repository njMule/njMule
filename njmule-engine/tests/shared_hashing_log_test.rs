// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! User log entries and live hashing status when scanning and hashing shared files.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use njmule_engine::api::engine_event::EngineEvent;
use njmule_engine::api::log_line::{Level, LogLine};
use njmule_engine::api::nj_mule_engine::Subscription;
use njmule_engine::config::app_directories::AppDirectories;
use njmule_engine::engine::Engine;
use njmule_engine::files::shared_files;
use tokio::sync::broadcast::error::RecvError;

const WAIT: Duration = Duration::from_secs(10);

#[tokio::test]
async fn should_log_scan_hashing_and_completion_when_sharing_a_directory() {
    let mut test = SharingLogs::new();
    test.given_a_running_engine().await;
    test.given_a_folder_with_files("share", &[("alpha.bin", b"alpha data"), ("beta.bin", b"beta data")]);

    test.when_the_folder_is_shared("share").await;
    test.when_hashing_finishes(2).await;

    test.then_a_log_line_matches(Level::Info, "hashing 2 new files");
    test.then_a_log_line_matches(Level::Info, "1 of 2");
    test.then_a_log_line_matches(Level::Info, "2 of 2");
    test.then_a_log_line_matches(Level::Success, "Finished hashing 2 files");
    test.then_the_hashing_status_is_idle().await;
}

#[tokio::test]
async fn should_log_known_shared_files_at_restart_without_rehashing() {
    let mut test = SharingLogs::new();
    test.given_a_running_engine().await;
    test.given_a_folder_with_files("share", &[("solo.bin", b"solo content")]);
    test.given_the_folder_was_shared_and_hashed("share", 1).await;

    test.when_the_engine_restarts().await;

    test.then_a_log_line_matches(Level::Info, "Found 1 shared file");
    test.then_no_log_line_contains("Hashing ");
    test.then_the_hashing_status_is_idle().await;
}

#[test]
fn should_report_a_warning_when_listing_a_private_folder() {
    let mut test = ListingWarnings::new();
    test.given_the_config_folder_is_listed_as_shared();

    test.when_the_shared_folders_are_listed();

    test.then_the_warnings_contain("Not sharing the private folder");
}

struct SharingLogs {
    root: tempfile::TempDir,
    dirs: AppDirectories,
    engine: Option<Engine>,
    subscription: Option<Subscription>,
    logs: Vec<LogLine>,
}

impl SharingLogs {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirectories::under_root(&root.path().join("profile")).unwrap();
        Self { root, dirs, engine: None, subscription: None, logs: Vec::new() }
    }

    async fn given_a_running_engine(&mut self) {
        let engine = within(Engine::start(self.dirs.clone())).await.unwrap();
        self.subscribe(&engine);
        self.engine = Some(engine);
        self.wait_for_log("Found 0 shared files").await;
        self.logs.clear();
    }

    fn given_a_folder_with_files(&self, name: &str, files: &[(&str, &[u8])]) {
        let folder = self.folder(name);
        fs::create_dir_all(&folder).unwrap();
        for (file, content) in files {
            fs::write(folder.join(file), content).unwrap();
        }
    }

    async fn given_the_folder_was_shared_and_hashed(&mut self, name: &str, count: usize) {
        self.when_the_folder_is_shared(name).await;
        self.when_hashing_finishes(count).await;
    }

    async fn when_the_folder_is_shared(&self, name: &str) {
        within(self.engine().share_directory(self.folder(name), true)).await.unwrap();
    }

    async fn when_hashing_finishes(&mut self, expected_shared: usize) {
        let deadline = tokio::time::Instant::now().checked_add(WAIT).unwrap();
        loop {
            let status = within(self.engine().status()).await.unwrap();
            self.drain_logs();
            let finished = self.logs.iter().any(|line| line.message.starts_with("Finished hashing"));
            if status.shared_files == expected_shared && status.hashing.is_none() && finished {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for hashing (shared={}, hashing={:?}, logs={:?})",
                status.shared_files,
                status.hashing,
                self.logs
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    async fn when_the_engine_restarts(&mut self) {
        if let Some(engine) = self.engine.take() {
            within(engine.stop()).await;
        }
        self.subscription = None;
        self.logs.clear();
        let engine = within(Engine::start(self.dirs.clone())).await.unwrap();
        self.subscribe(&engine);
        self.engine = Some(engine);
        self.wait_for_log("Found 1 shared file").await;
    }

    fn then_a_log_line_matches(&self, level: Level, fragment: &str) {
        assert!(
            self.logs.iter().any(|line| line.level == level && line.message.contains(fragment)),
            "expected {:?} log containing {:?} in {:?}",
            level,
            fragment,
            self.logs
        );
    }

    fn then_no_log_line_contains(&self, fragment: &str) {
        assert!(
            !self.logs.iter().any(|line| line.message.contains(fragment)),
            "unexpected log containing {:?} in {:?}",
            fragment,
            self.logs
        );
    }

    async fn then_the_hashing_status_is_idle(&self) {
        let status = within(self.engine().status()).await.unwrap();
        assert_eq!(status.hashing, None);
    }

    async fn wait_for_log(&mut self, fragment: &str) {
        let deadline = tokio::time::Instant::now().checked_add(WAIT).unwrap();
        loop {
            self.drain_logs();
            if self.logs.iter().any(|line| line.message.contains(fragment)) {
                return;
            }
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            assert!(!left.is_zero(), "timed out waiting for log {:?}; saw {:?}", fragment, self.logs);
            let sub = self.subscription.as_mut().unwrap();
            match tokio::time::timeout(left.min(Duration::from_millis(100)), sub.live.recv()).await {
                Ok(Ok(EngineEvent::Log(line))) => self.logs.push(line),
                Ok(Ok(_)) | Ok(Err(RecvError::Lagged(_))) | Err(_) => {}
                Ok(Err(RecvError::Closed)) => panic!("event stream closed before log {:?}", fragment),
            }
        }
    }

    fn subscribe(&mut self, engine: &Engine) {
        let sub = engine.subscribe();
        for event in &sub.missed {
            if let EngineEvent::Log(line) = event {
                self.logs.push(line.clone());
            }
        }
        self.subscription = Some(sub);
    }

    fn drain_logs(&mut self) {
        let Some(sub) = self.subscription.as_mut() else {
            return;
        };
        while let Ok(event) = sub.live.try_recv() {
            if let EngineEvent::Log(line) = event {
                self.logs.push(line);
            }
        }
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn engine(&self) -> Engine {
        self.engine.clone().expect("a running engine")
    }
}

impl Drop for SharingLogs {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.take() {
            tokio::spawn(async move { engine.stop().await });
        }
    }
}

struct ListingWarnings {
    _root: tempfile::TempDir,
    config: PathBuf,
    warnings: Vec<String>,
}

impl ListingWarnings {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        fs::create_dir_all(&config).unwrap();
        Self { _root: root, config, warnings: Vec::new() }
    }

    fn given_the_config_folder_is_listed_as_shared(&self) {
        fs::write(self.config.join(shared_files::SHARED_DIRS), format!("{}\n", self.config.display())).unwrap();
    }

    fn when_the_shared_folders_are_listed(&mut self) {
        let shares = shared_files::SharedFiles::load(&self.config);
        self.warnings = shared_files::list(&shares.places()).warnings;
    }

    fn then_the_warnings_contain(&self, fragment: &str) {
        assert!(
            self.warnings.iter().any(|warning| warning.contains(fragment)),
            "expected warning containing {:?} in {:?}",
            fragment,
            self.warnings
        );
    }
}

async fn within<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(WAIT, work).await.expect("answered in time")
}
