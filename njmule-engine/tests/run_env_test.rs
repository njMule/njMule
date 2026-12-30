// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for startup environment variables (`app::run_env`) and custom API tokens.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use njmule_engine::app::launch_options::LaunchOptions;
use njmule_engine::app::run_env::{
    self, DockerSecrets, ENV_LOG_LEVEL, ENV_WEBUI_API, ENV_WEBUI_API_TOKEN, ENV_WEBUI_API_TOKEN_FILE,
    ENV_WEBUI_GUEST_PASSWORD, ENV_WEBUI_GUEST_PASSWORD_FILE, ENV_WEBUI_HOST, ENV_WEBUI_LAN, ENV_WEBUI_NO_GUEST,
    ENV_WEBUI_PASSWORD, ENV_WEBUI_PASSWORD_FILE, ENV_WEBUI_PORT, ENV_WEBUI_PROXY, StartupOverrides,
};
use njmule_engine::app::web_ui_password::PasswordError;
use njmule_engine::remote::web_ui_settings::{self, WebUiSettings};
use njmule_engine::remote::{api_token, passwords};
use njmule_engine::update::installation;
use tempfile::TempDir;

const PASSWORD: &str = "long enough admin";
const GUEST_PASSWORD: &str = "long enough guest";
const CUSTOM_TOKEN: &str = "custom_api_token_0123456789abcdef_XYZ";

#[test]
fn should_apply_all_web_interface_and_api_token_environment_variables() {
    let mut test = Scenario::new();
    test.given_env(ENV_WEBUI_PASSWORD, PASSWORD);
    test.given_env(ENV_WEBUI_GUEST_PASSWORD, GUEST_PASSWORD);
    test.given_env(ENV_WEBUI_PORT, "8443");
    test.given_env(ENV_WEBUI_LAN, "true");
    test.given_env(ENV_WEBUI_API, "1");
    test.given_env(ENV_WEBUI_HOST, "NAS.local, njmule.example.com");
    test.given_env(ENV_WEBUI_PROXY, "10.10.1.1, 172.30.0.0/24");
    test.given_env(ENV_WEBUI_API_TOKEN, CUSTOM_TOKEN);
    test.given_env(ENV_LOG_LEVEL, "debug");

    test.when_applied(&[]);

    test.then_overrides_are(StartupOverrides {
        log_level: Some("DEBUG".to_owned()),
        web_ui_saved: true,
        api_token_saved: true,
    });
    test.then_web_ui_password_matches(PASSWORD);
    test.then_guest_password_matches(GUEST_PASSWORD);
    test.then_saved_settings_are(8443, true, true);
    test.then_saved_hosts_are(&["nas.local", "njmule.example.com"]);
    test.then_saved_proxies_are(&["10.10.1.1", "172.30.0.0/24"]);
    test.then_saved_api_token_is(Some(CUSTOM_TOKEN));
}

#[test]
fn should_read_secrets_from_file_environment_variables() {
    let mut test = Scenario::new();
    let pw_file = test.given_secret_file("pw.txt", &format!("{PASSWORD}\n"));
    let guest_file = test.given_secret_file("guest.txt", &format!("{GUEST_PASSWORD}\r\n"));
    let token_file = test.given_secret_file("token.txt", &format!("\u{FEFF}{CUSTOM_TOKEN}\nignored line"));
    test.given_env(ENV_WEBUI_PASSWORD_FILE, &pw_file);
    test.given_env(ENV_WEBUI_GUEST_PASSWORD_FILE, &guest_file);
    test.given_env(ENV_WEBUI_API_TOKEN_FILE, &token_file);

    test.when_applied(&[]);

    test.then_web_ui_password_matches(PASSWORD);
    test.then_guest_password_matches(GUEST_PASSWORD);
    test.then_saved_api_token_is(Some(CUSTOM_TOKEN));
}

#[test]
fn should_use_docker_default_secret_files_when_present() {
    let mut test = Scenario::new();
    test.given_env(installation::KIND_VARIABLE, "docker");
    test.given_env(ENV_WEBUI_LAN, "true");
    test.given_docker_password_secret(PASSWORD);
    test.given_docker_guest_secret(GUEST_PASSWORD);
    test.given_docker_api_token_secret(CUSTOM_TOKEN);

    test.when_applied(&[]);

    test.then_web_ui_password_matches(PASSWORD);
    test.then_guest_password_matches(GUEST_PASSWORD);
    test.then_saved_settings_are(web_ui_settings::DEFAULT_PORT, true, false);
    test.then_saved_api_token_is(Some(CUSTOM_TOKEN));
}

#[test]
fn should_fail_fast_in_docker_when_no_password_is_configured() {
    let mut test = Scenario::new();
    test.given_env(installation::KIND_VARIABLE, "docker");
    test.given_env(ENV_WEBUI_LAN, "true");

    test.when_applied(&[]);

    test.then_usage_error_contains("does not exist");
    test.then_usage_error_contains(ENV_WEBUI_PASSWORD_FILE);
    test.then_usage_error_contains(ENV_WEBUI_PASSWORD);
    test.then_no_settings_file_exists();
}

#[test]
fn should_let_cli_options_override_environment_variables() {
    let mut test = Scenario::new();
    let cli_pw = test.given_secret_file("cli-pw.txt", "cli password wins\n");
    test.given_env(ENV_WEBUI_PASSWORD, "env password loses");
    test.given_env(ENV_WEBUI_GUEST_PASSWORD, GUEST_PASSWORD);
    test.given_env(ENV_WEBUI_PORT, "8080");
    test.given_env(ENV_WEBUI_LAN, "false");
    test.given_env(ENV_WEBUI_API, "false");
    test.given_env(ENV_WEBUI_HOST, "env.example");
    test.given_env(ENV_WEBUI_PROXY, "10.0.0.1");
    test.given_env(ENV_LOG_LEVEL, "ERROR");

    test.when_applied(&[
        "--webui-password-file",
        &cli_pw,
        "--webui-port",
        "9090",
        "--webui-lan",
        "--webui-api",
        "--webui-host",
        "cli.example",
        "--webui-proxy",
        "192.0.2.1",
        "--webui-no-guest",
        "--log-level",
        "TRACE",
    ]);

    test.then_overrides_are(StartupOverrides {
        log_level: Some("TRACE".to_owned()),
        web_ui_saved: true,
        api_token_saved: false,
    });
    test.then_web_ui_password_matches("cli password wins");
    test.then_guest_is_disabled();
    test.then_saved_settings_are(9090, true, true);
    test.then_saved_hosts_are(&["cli.example"]);
    test.then_saved_proxies_are(&["192.0.2.1"]);
}

#[test]
fn should_allow_disabling_saved_lan_api_and_guest_via_environment() {
    let mut test = Scenario::new();
    test.given_saved_settings(WebUiSettings {
        enabled: true,
        port: 8080,
        lan: true,
        password_hash: passwords::hash(PASSWORD),
        api: true,
        hosts: vec!["kept.example".to_owned()],
        proxies: vec!["10.0.0.2".to_owned()],
        guest_password_hash: passwords::hash(GUEST_PASSWORD),
    });
    test.given_env(ENV_WEBUI_LAN, "false");
    test.given_env(ENV_WEBUI_API, "0");
    test.given_env(ENV_WEBUI_NO_GUEST, "yes");

    test.when_applied(&[]);

    test.then_web_ui_password_matches(PASSWORD);
    test.then_saved_settings_are(8080, false, false);
    test.then_saved_hosts_are(&["kept.example"]);
    test.then_saved_proxies_are(&["10.0.0.2"]);
    test.then_guest_is_disabled();
}

#[test]
fn should_disable_guest_even_when_docker_guest_secret_exists() {
    let mut test = Scenario::new();
    test.given_env(installation::KIND_VARIABLE, "docker");
    test.given_docker_password_secret(PASSWORD);
    test.given_docker_guest_secret(GUEST_PASSWORD);
    test.given_env(ENV_WEBUI_NO_GUEST, "true");

    test.when_applied(&[]);

    test.then_web_ui_password_matches(PASSWORD);
    test.then_guest_is_disabled();
}

#[test]
fn should_treat_empty_environment_variables_as_unset() {
    let mut test = Scenario::new();
    for var in [
        ENV_LOG_LEVEL,
        ENV_WEBUI_PASSWORD,
        ENV_WEBUI_PASSWORD_FILE,
        ENV_WEBUI_GUEST_PASSWORD,
        ENV_WEBUI_GUEST_PASSWORD_FILE,
        ENV_WEBUI_NO_GUEST,
        ENV_WEBUI_PORT,
        ENV_WEBUI_LAN,
        ENV_WEBUI_API,
        ENV_WEBUI_HOST,
        ENV_WEBUI_PROXY,
        ENV_WEBUI_API_TOKEN,
        ENV_WEBUI_API_TOKEN_FILE,
    ] {
        test.given_env(var, "");
    }

    test.when_applied(&[]);

    test.then_overrides_are(StartupOverrides::default());
    test.then_no_settings_file_exists();
    test.then_saved_api_token_is(None);
}

#[test]
fn should_refuse_conflicting_direct_and_file_secret_variables() {
    let cases = [
        (vec![(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_PASSWORD_FILE, "pw.txt")], "cannot be combined"),
        (
            vec![
                (ENV_WEBUI_PASSWORD, PASSWORD),
                (ENV_WEBUI_GUEST_PASSWORD, GUEST_PASSWORD),
                (ENV_WEBUI_GUEST_PASSWORD_FILE, "guest.txt"),
            ],
            "cannot be combined",
        ),
        (
            vec![
                (ENV_WEBUI_PASSWORD, PASSWORD),
                (ENV_WEBUI_NO_GUEST, "true"),
                (ENV_WEBUI_GUEST_PASSWORD, GUEST_PASSWORD),
            ],
            "cannot be combined",
        ),
        (vec![(ENV_WEBUI_API_TOKEN, CUSTOM_TOKEN), (ENV_WEBUI_API_TOKEN_FILE, "tok.txt")], "cannot be combined"),
    ];
    for (vars, expected) in cases {
        let mut test = Scenario::new();
        for (name, value) in vars {
            test.given_env(name, value);
        }

        test.when_applied(&[]);

        test.then_usage_error_contains(expected);
        test.then_no_settings_file_exists();
        test.then_saved_api_token_is(None);
    }
}

#[test]
fn should_refuse_invalid_values_without_echoing_secrets_or_writing_files() {
    struct InvalidCase<'a> {
        vars: &'a [(&'a str, &'a str)],
        expected_error: &'a str,
        secret_not_echoed: Option<&'a str>,
    }
    let short_pw = "tiny_pw";
    let short_token = "too_short_secret_token";
    let cases = [
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, short_pw)],
            expected_error: "at least 8 characters",
            secret_not_echoed: Some(short_pw),
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, "line one\nline two")],
            expected_error: "single line",
            secret_not_echoed: Some("line one"),
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_GUEST_PASSWORD, PASSWORD)],
            expected_error: "is the web interface password",
            secret_not_echoed: Some(PASSWORD),
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_PORT, "0")],
            expected_error: ENV_WEBUI_PORT,
            secret_not_echoed: None,
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_LAN, "maybe")],
            expected_error: ENV_WEBUI_LAN,
            secret_not_echoed: None,
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_HOST, "bad host")],
            expected_error: ENV_WEBUI_HOST,
            secret_not_echoed: None,
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_PROXY, "proxy.example")],
            expected_error: ENV_WEBUI_PROXY,
            secret_not_echoed: None,
        },
        InvalidCase { vars: &[(ENV_LOG_LEVEL, "VERBOSE")], expected_error: ENV_LOG_LEVEL, secret_not_echoed: None },
        InvalidCase {
            vars: &[(ENV_WEBUI_PASSWORD, PASSWORD), (ENV_WEBUI_API_TOKEN, short_token)],
            expected_error: "32 to 128",
            secret_not_echoed: Some(short_token),
        },
        InvalidCase {
            vars: &[(ENV_WEBUI_LAN, "true")],
            expected_error: ENV_WEBUI_PASSWORD_FILE,
            secret_not_echoed: None,
        },
    ];
    for case in cases {
        let mut test = Scenario::new();
        for &(name, value) in case.vars {
            test.given_env(name, value);
        }

        test.when_applied(&[]);

        test.then_usage_error_contains(case.expected_error);
        if let Some(secret) = case.secret_not_echoed {
            test.then_usage_error_does_not_contain(secret);
        }
        test.then_no_settings_file_exists();
        test.then_saved_api_token_is(None);
    }
}

#[test]
fn should_never_log_secret_values_when_applying_environment_variables() {
    let mut test = Scenario::new();
    test.given_env(ENV_WEBUI_PASSWORD, PASSWORD);
    test.given_env(ENV_WEBUI_GUEST_PASSWORD, GUEST_PASSWORD);
    test.given_env(ENV_WEBUI_API_TOKEN, CUSTOM_TOKEN);
    test.given_log_capture();

    test.when_applied(&[]);

    test.then_log_contains(ENV_WEBUI_PASSWORD);
    test.then_log_contains(ENV_WEBUI_GUEST_PASSWORD);
    test.then_log_contains(ENV_WEBUI_API_TOKEN);
    test.then_log_does_not_contain(PASSWORD);
    test.then_log_does_not_contain(GUEST_PASSWORD);
    test.then_log_does_not_contain(CUSTOM_TOKEN);
}

#[test]
fn should_validate_and_save_custom_api_tokens_within_allowed_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let min_tok = "a".repeat(api_token::MIN_LENGTH);
    let max_tok = "Z".repeat(api_token::MAX_LENGTH);

    for valid in [&min_tok, &max_tok, &CUSTOM_TOKEN.to_owned()] {
        api_token::save(dir.path(), valid).unwrap();
        assert_eq!(api_token::load(dir.path()).unwrap().as_deref(), Some(valid.as_str()));
    }

    let too_short = "a".repeat(api_token::MIN_LENGTH - 1);
    let too_long = "a".repeat(api_token::MAX_LENGTH + 1);
    let bad_chars = format!("{} bad!", "a".repeat(api_token::MIN_LENGTH));
    for invalid in [too_short, too_long, bad_chars] {
        assert!(!api_token::is_valid(&invalid));
        assert!(api_token::save(dir.path(), &invalid).is_err());
    }
}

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

struct Scenario {
    dir: TempDir,
    env: HashMap<String, String>,
    docker_pw: PathBuf,
    docker_guest: PathBuf,
    docker_token: PathBuf,
    overrides: Option<StartupOverrides>,
    usage_error: Option<String>,
    io_error: Option<String>,
    capture_log: bool,
    log: LogBuffer,
}

impl Scenario {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let secrets = dir.path().join("docker-secrets");
        Self {
            docker_pw: secrets.join("njmule_webui_password"),
            docker_guest: secrets.join("njmule_webui_guest_password"),
            docker_token: secrets.join("njmule_api_token"),
            dir,
            env: HashMap::new(),
            overrides: None,
            usage_error: None,
            io_error: None,
            capture_log: false,
            log: LogBuffer::default(),
        }
    }

    fn config(&self) -> PathBuf {
        self.dir.path().join("config")
    }

    fn given_env(&mut self, name: &str, value: &str) {
        self.env.insert(name.to_owned(), value.to_owned());
    }

    fn given_secret_file(&self, name: &str, content: &str) -> String {
        let path = self.dir.path().join(name);
        fs::write(&path, content).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn given_docker_password_secret(&self, content: &str) {
        fs::create_dir_all(self.docker_pw.parent().unwrap()).unwrap();
        fs::write(&self.docker_pw, format!("{content}\n")).unwrap();
    }

    fn given_docker_guest_secret(&self, content: &str) {
        fs::create_dir_all(self.docker_guest.parent().unwrap()).unwrap();
        fs::write(&self.docker_guest, format!("{content}\n")).unwrap();
    }

    fn given_docker_api_token_secret(&self, content: &str) {
        fs::create_dir_all(self.docker_token.parent().unwrap()).unwrap();
        fs::write(&self.docker_token, format!("{content}\n")).unwrap();
    }

    fn given_saved_settings(&self, settings: WebUiSettings) {
        settings.save(&self.config()).unwrap();
    }

    fn given_log_capture(&mut self) {
        self.capture_log = true;
    }

    fn when_applied(&mut self, args: &[&str]) {
        let cli = LaunchOptions::parse(args).unwrap();
        let config = self.config();
        let secrets = DockerSecrets {
            password: &self.docker_pw,
            guest_password: &self.docker_guest,
            api_token: &self.docker_token,
        };
        let env = |name: &str| self.env.get(name).cloned();
        let run = || run_env::apply_with_defaults(&cli, &config, env, secrets);
        let result = if self.capture_log {
            let _ = tracing::subscriber::set_global_default(AlwaysCheck);
            tracing::callsite::rebuild_interest_cache();
            let log = self.log.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_max_level(tracing::Level::INFO)
                .with_writer(move || log.clone())
                .finish();
            tracing::subscriber::with_default(subscriber, run)
        } else {
            run()
        };
        match result {
            Ok(overrides) => self.overrides = Some(overrides),
            Err(PasswordError::Usage(e)) => self.usage_error = Some(e.to_string()),
            Err(PasswordError::Io(e)) => self.io_error = Some(e.to_string()),
        }
    }

    fn then_overrides_are(&self, expected: StartupOverrides) {
        assert!(self.usage_error.is_none(), "unexpected usage error: {:?}", self.usage_error);
        assert!(self.io_error.is_none(), "unexpected io error: {:?}", self.io_error);
        assert_eq!(self.overrides, Some(expected));
    }

    fn then_web_ui_password_matches(&self, expected: &str) {
        assert!(self.usage_error.is_none(), "unexpected usage error: {:?}", self.usage_error);
        assert!(self.io_error.is_none(), "unexpected io error: {:?}", self.io_error);
        let settings = WebUiSettings::load(&self.config());
        assert!(settings.usable());
        assert!(passwords::matches(expected, &settings.password_hash));
    }

    fn then_guest_password_matches(&self, expected: &str) {
        let settings = WebUiSettings::load(&self.config());
        assert!(passwords::matches(expected, &settings.guest_password_hash));
    }

    fn then_guest_is_disabled(&self) {
        assert!(WebUiSettings::load(&self.config()).guest_password_hash.is_empty());
    }

    fn then_saved_settings_are(&self, port: u16, lan: bool, api: bool) {
        let settings = WebUiSettings::load(&self.config());
        assert_eq!(settings.port, port);
        assert_eq!(settings.lan, lan);
        assert_eq!(settings.api, api);
    }

    fn then_saved_hosts_are(&self, expected: &[&str]) {
        assert_eq!(WebUiSettings::load(&self.config()).hosts, expected);
    }

    fn then_saved_proxies_are(&self, expected: &[&str]) {
        assert_eq!(WebUiSettings::load(&self.config()).proxies, expected);
    }

    fn then_saved_api_token_is(&self, expected: Option<&str>) {
        assert_eq!(api_token::load(&self.config()).unwrap().as_deref(), expected);
    }

    fn then_no_settings_file_exists(&self) {
        assert!(!self.config().join(web_ui_settings::FILE_NAME).exists());
    }

    fn then_usage_error_contains(&self, part: &str) {
        let message = self.usage_error.as_deref().expect("expected usage error");
        assert!(message.contains(part), "missing {part:?} in {message:?}");
    }

    fn then_usage_error_does_not_contain(&self, text: &str) {
        let message = self.usage_error.as_deref().expect("expected usage error");
        assert!(!message.contains(text), "secret {text:?} leaked into error {message:?}");
    }

    fn then_log_contains(&self, part: &str) {
        let text = self.log.text();
        assert!(text.contains(part), "missing {part:?} in log:\n{text}");
    }

    fn then_log_does_not_contain(&self, text: &str) {
        let log = self.log.text();
        assert!(!log.contains(text), "secret {text:?} leaked into log:\n{log}");
    }
}
