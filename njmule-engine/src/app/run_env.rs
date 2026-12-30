// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Environment variables applied when running the engine (`Action::Run`, non-one-shot): web interface settings,
//! passwords, API token and log level. Command-line options always win over environment variables, which win over
//! values previously saved on disk.

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::app::launch_options::{LaunchOptions, UsageError};
use crate::app::web_ui_password::{self, PasswordError};
use crate::config::preferences::LOG_LEVELS;
use crate::remote::web_ui_settings::{self, WebUiSettings};
use crate::remote::{api_token, passwords, trusted_proxies};
use crate::update::installation;

/// Overrides the log level for the run when `--log-level` is not given.
pub const ENV_LOG_LEVEL: &str = "NJMULE_LOG_LEVEL";
/// Web interface password read directly from the environment.
pub const ENV_WEBUI_PASSWORD: &str = "NJMULE_WEBUI_PASSWORD";
/// Path to a file whose first line is the web interface password.
pub const ENV_WEBUI_PASSWORD_FILE: &str = "NJMULE_WEBUI_PASSWORD_FILE";
/// Web interface guest password read directly from the environment.
pub const ENV_WEBUI_GUEST_PASSWORD: &str = "NJMULE_WEBUI_GUEST_PASSWORD";
/// Path to a file whose first line is the web interface guest password.
pub const ENV_WEBUI_GUEST_PASSWORD_FILE: &str = "NJMULE_WEBUI_GUEST_PASSWORD_FILE";
/// Disables guest access when set to a truthy boolean (`true`, `1`, `yes`, `on`).
pub const ENV_WEBUI_NO_GUEST: &str = "NJMULE_WEBUI_NO_GUEST";
/// Port of the web interface (`1..=65535`).
pub const ENV_WEBUI_PORT: &str = "NJMULE_WEBUI_PORT";
/// Whether the web interface listens on all addresses (`true` / `false`).
pub const ENV_WEBUI_LAN: &str = "NJMULE_WEBUI_LAN";
/// Whether the remote-control API answers token holders (`true` / `false`).
pub const ENV_WEBUI_API: &str = "NJMULE_WEBUI_API";
/// Comma-separated host names the web interface answers to besides localhost.
pub const ENV_WEBUI_HOST: &str = "NJMULE_WEBUI_HOST";
/// Comma-separated trusted reverse proxy addresses, CIDR blocks or ranges.
pub const ENV_WEBUI_PROXY: &str = "NJMULE_WEBUI_PROXY";
/// Pre-configured API token written to `api-token` on start (32..=128 URL-safe ASCII characters).
pub const ENV_WEBUI_API_TOKEN: &str = "NJMULE_WEBUI_API_TOKEN";
/// Path to a file whose first line is the pre-configured API token.
pub const ENV_WEBUI_API_TOKEN_FILE: &str = "NJMULE_WEBUI_API_TOKEN_FILE";

/// Default Docker secret path for the web interface password.
pub const DEFAULT_DOCKER_PASSWORD_FILE: &str = "/run/secrets/njmule_webui_password";
/// Default Docker secret path for an optional guest password.
pub const DEFAULT_DOCKER_GUEST_PASSWORD_FILE: &str = "/run/secrets/njmule_webui_guest_password";
/// Default Docker secret path for an optional pre-configured API token.
pub const DEFAULT_DOCKER_API_TOKEN_FILE: &str = "/run/secrets/njmule_api_token";

/// Default secret paths checked automatically when running in Docker (`NJMULE_INSTALL_KIND=docker`).
#[derive(Debug, Clone, Copy)]
pub struct DockerSecrets<'a> {
    pub password: &'a Path,
    pub guest_password: &'a Path,
    pub api_token: &'a Path,
}

impl DockerSecrets<'static> {
    pub fn standard() -> Self {
        Self {
            password: Path::new(DEFAULT_DOCKER_PASSWORD_FILE),
            guest_password: Path::new(DEFAULT_DOCKER_GUEST_PASSWORD_FILE),
            api_token: Path::new(DEFAULT_DOCKER_API_TOKEN_FILE),
        }
    }
}

/// Summary of startup overrides resolved from the command line and environment.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct StartupOverrides {
    /// Effective log level override from `--log-level` or [`ENV_LOG_LEVEL`].
    pub log_level: Option<String>,
    /// Whether `webui.properties` was updated.
    pub web_ui_saved: bool,
    /// Whether `api-token` was written.
    pub api_token_saved: bool,
}

enum PasswordInput {
    None,
    File(PathBuf),
    Direct(Zeroizing<String>),
}

enum GuestInput {
    Keep,
    Clear,
    File(PathBuf),
    Direct(Zeroizing<String>),
}

enum TokenInput {
    None,
    File(PathBuf),
    Direct(Zeroizing<String>),
}

/// Resolves `--log-level` or [`ENV_LOG_LEVEL`] using the current process environment.
pub fn log_level_current(cli_log_level: Option<&str>) -> Result<Option<String>, UsageError> {
    resolve_log_level(cli_log_level, |name| std::env::var(name).ok())
}

/// Resolves `--log-level` or [`ENV_LOG_LEVEL`] using `env`.
pub fn resolve_log_level(
    cli_log_level: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Option<String>, UsageError> {
    if let Some(level) = cli_log_level {
        return Ok(Some(level.to_owned()));
    }
    let Some(raw) = non_empty_trimmed(env(ENV_LOG_LEVEL)) else {
        return Ok(None);
    };
    let level = raw.to_ascii_uppercase();
    if !LOG_LEVELS.contains(&level.as_str()) {
        return Err(UsageError(format!("Invalid log level for {ENV_LOG_LEVEL}: {raw}")));
    }
    Ok(Some(level))
}

/// Applies command-line and environment startup settings to `config` using the current process environment.
pub fn apply_current(cli: &LaunchOptions, config: &Path) -> Result<StartupOverrides, PasswordError> {
    apply_with_defaults(cli, config, |name| std::env::var(name).ok(), DockerSecrets::standard())
}

/// Applies command-line and environment startup settings to `config` using `env` and explicit default secret paths.
pub fn apply_with_defaults(
    cli: &LaunchOptions,
    config: &Path,
    env: impl Fn(&str) -> Option<String>,
    docker_secrets: DockerSecrets<'_>,
) -> Result<StartupOverrides, PasswordError> {
    let log_level = resolve_log_level(cli.log_level.as_deref(), &env)?;
    let is_docker = env(installation::KIND_VARIABLE).is_some_and(|v| v.trim().eq_ignore_ascii_case("docker"));
    let cli_setup = cli.web_ui.as_ref();

    let password =
        resolve_password(cli_setup.and_then(|s| s.password_file.as_deref()), &env, is_docker, docker_secrets.password)?;
    let guest = resolve_guest(
        cli_setup.is_some_and(|s| s.no_guest),
        cli_setup.and_then(|s| s.guest_password_file.as_deref()),
        &env,
        is_docker,
        docker_secrets.guest_password,
    )?;
    let port = resolve_port(cli_setup.and_then(|s| s.port), &env)?;
    let lan =
        if cli_setup.is_some_and(|s| s.lan) { Some(true) } else { parse_opt_bool(env(ENV_WEBUI_LAN), ENV_WEBUI_LAN)? };
    let api =
        if cli_setup.is_some_and(|s| s.api) { Some(true) } else { parse_opt_bool(env(ENV_WEBUI_API), ENV_WEBUI_API)? };
    let hosts = resolve_hosts(cli_setup.map_or(&[], |s| s.hosts.as_slice()), &env)?;
    let proxies = resolve_proxies(cli_setup.map_or(&[], |s| s.proxies.as_slice()), &env)?;
    let token = resolve_token(&env, is_docker, docker_secrets.api_token)?;

    // Validate and prepare every secret before touching disk so an invalid setting leaves nothing half-written.
    let prepared_token = prepare_token(&token)?;

    let any_web_ui = !matches!(password, PasswordInput::None)
        || !matches!(guest, GuestInput::Keep)
        || port.is_some()
        || lan.is_some()
        || api.is_some()
        || hosts.is_some()
        || proxies.is_some();

    let prepared_web_ui = if any_web_ui {
        let old = WebUiSettings::load(config);
        if matches!(password, PasswordInput::None) && old.password_hash.is_empty() {
            return Err(missing_password_error(is_docker, docker_secrets.password).into());
        }
        let (admin_hash, password_log) = prepare_admin_password(&password, &old)?;
        let (guest_hash, guest_log) = prepare_guest_password(&guest, &admin_hash, &old)?;
        let settings = WebUiSettings {
            enabled: true,
            port: port.unwrap_or(old.port),
            lan: lan.unwrap_or(old.lan),
            password_hash: admin_hash,
            api: api.unwrap_or(old.api),
            hosts: hosts.unwrap_or(old.hosts),
            proxies: proxies.unwrap_or(old.proxies),
            guest_password_hash: guest_hash,
        };
        Some((settings, password_log, guest_log))
    } else {
        None
    };

    let mut web_ui_saved = false;
    if let Some((settings, password_log, guest_log)) = prepared_web_ui {
        settings.save(config)?;
        if let Some(msg) = password_log {
            tracing::info!("{msg}");
        }
        if let Some(msg) = guest_log {
            tracing::info!("{msg}");
        }
        web_ui_saved = true;
    }

    let mut api_token_saved = false;
    if let Some((value, token_log)) = prepared_token {
        api_token::save(config, &value)?;
        tracing::info!("{token_log}");
        api_token_saved = true;
    }

    Ok(StartupOverrides { log_level, web_ui_saved, api_token_saved })
}

fn missing_password_error(is_docker: bool, docker_password_file: &Path) -> UsageError {
    if is_docker {
        UsageError(format!(
            "The web interface password file {} does not exist (mount it as a Docker secret, or set \
             {ENV_WEBUI_PASSWORD_FILE} or {ENV_WEBUI_PASSWORD}).",
            docker_password_file.display()
        ))
    } else {
        UsageError(format!(
            "Web interface environment variables require a saved password, {ENV_WEBUI_PASSWORD_FILE}, \
             {ENV_WEBUI_PASSWORD} or --webui-password-file."
        ))
    }
}

fn resolve_password(
    cli_file: Option<&Path>,
    env: &impl Fn(&str) -> Option<String>,
    is_docker: bool,
    docker_password_file: &Path,
) -> Result<PasswordInput, UsageError> {
    if let Some(file) = cli_file {
        return Ok(PasswordInput::File(file.to_path_buf()));
    }
    let env_password = env(ENV_WEBUI_PASSWORD).filter(|value| !value.is_empty()).map(Zeroizing::new);
    let env_file = non_empty_trimmed(env(ENV_WEBUI_PASSWORD_FILE));
    if env_password.is_some() && env_file.is_some() {
        return Err(UsageError(format!("{ENV_WEBUI_PASSWORD} cannot be combined with {ENV_WEBUI_PASSWORD_FILE}")));
    }
    if let Some(path) = env_file {
        return Ok(PasswordInput::File(to_file(&path, ENV_WEBUI_PASSWORD_FILE)?));
    }
    if let Some(password) = env_password {
        return Ok(PasswordInput::Direct(password));
    }
    if is_docker && docker_password_file.exists() {
        return Ok(PasswordInput::File(docker_password_file.to_path_buf()));
    }
    Ok(PasswordInput::None)
}

fn resolve_guest(
    cli_no_guest: bool,
    cli_guest_file: Option<&Path>,
    env: &impl Fn(&str) -> Option<String>,
    is_docker: bool,
    docker_guest_password_file: &Path,
) -> Result<GuestInput, UsageError> {
    if cli_no_guest {
        return Ok(GuestInput::Clear);
    }
    if let Some(file) = cli_guest_file {
        return Ok(GuestInput::File(file.to_path_buf()));
    }
    let env_no_guest = parse_opt_bool(env(ENV_WEBUI_NO_GUEST), ENV_WEBUI_NO_GUEST)?;
    let env_password = env(ENV_WEBUI_GUEST_PASSWORD).filter(|value| !value.is_empty()).map(Zeroizing::new);
    let env_file = non_empty_trimmed(env(ENV_WEBUI_GUEST_PASSWORD_FILE));
    if env_password.is_some() && env_file.is_some() {
        return Err(UsageError(format!(
            "{ENV_WEBUI_GUEST_PASSWORD} cannot be combined with {ENV_WEBUI_GUEST_PASSWORD_FILE}"
        )));
    }
    if env_no_guest == Some(true) && (env_password.is_some() || env_file.is_some()) {
        return Err(UsageError(format!(
            "{ENV_WEBUI_NO_GUEST} cannot be combined with {ENV_WEBUI_GUEST_PASSWORD} or {ENV_WEBUI_GUEST_PASSWORD_FILE}"
        )));
    }
    if env_no_guest == Some(true) {
        return Ok(GuestInput::Clear);
    }
    if let Some(path) = env_file {
        return Ok(GuestInput::File(to_file(&path, ENV_WEBUI_GUEST_PASSWORD_FILE)?));
    }
    if let Some(password) = env_password {
        return Ok(GuestInput::Direct(password));
    }
    if is_docker && docker_guest_password_file.exists() {
        return Ok(GuestInput::File(docker_guest_password_file.to_path_buf()));
    }
    Ok(GuestInput::Keep)
}

fn resolve_port(cli_port: Option<u16>, env: &impl Fn(&str) -> Option<String>) -> Result<Option<u16>, UsageError> {
    if cli_port.is_some() {
        return Ok(cli_port);
    }
    let Some(raw) = non_empty_trimmed(env(ENV_WEBUI_PORT)) else {
        return Ok(None);
    };
    let port = raw
        .parse::<u16>()
        .ok()
        .filter(|&port| port >= 1)
        .ok_or_else(|| UsageError(format!("Invalid port for {ENV_WEBUI_PORT}: {raw}")))?;
    Ok(Some(port))
}

fn resolve_hosts(
    cli_hosts: &[String],
    env: &impl Fn(&str) -> Option<String>,
) -> Result<Option<Vec<String>>, UsageError> {
    if !cli_hosts.is_empty() {
        return Ok(Some(cli_hosts.to_vec()));
    }
    let Some(raw) = non_empty_trimmed(env(ENV_WEBUI_HOST)) else {
        return Ok(None);
    };
    let mut hosts = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let normalized = web_ui_settings::host_name(part)
            .map_err(|_| UsageError(format!("Invalid host name for {ENV_WEBUI_HOST}: {part}")))?;
        hosts.push(normalized);
    }
    Ok((!hosts.is_empty()).then_some(hosts))
}

fn resolve_proxies(
    cli_proxies: &[String],
    env: &impl Fn(&str) -> Option<String>,
) -> Result<Option<Vec<String>>, UsageError> {
    if !cli_proxies.is_empty() {
        return Ok(Some(cli_proxies.to_vec()));
    }
    let Some(raw) = non_empty_trimmed(env(ENV_WEBUI_PROXY)) else {
        return Ok(None);
    };
    let mut proxies = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|part| !part.is_empty()) {
        let normalized = trusted_proxies::entry(part)
            .map_err(|_| UsageError(format!("Invalid proxy for {ENV_WEBUI_PROXY}: {part}")))?;
        proxies.push(normalized);
    }
    Ok((!proxies.is_empty()).then_some(proxies))
}

fn resolve_token(
    env: &impl Fn(&str) -> Option<String>,
    is_docker: bool,
    docker_api_token_file: &Path,
) -> Result<TokenInput, UsageError> {
    let env_token = non_empty_trimmed(env(ENV_WEBUI_API_TOKEN)).map(Zeroizing::new);
    let env_file = non_empty_trimmed(env(ENV_WEBUI_API_TOKEN_FILE));
    if env_token.is_some() && env_file.is_some() {
        return Err(UsageError(format!("{ENV_WEBUI_API_TOKEN} cannot be combined with {ENV_WEBUI_API_TOKEN_FILE}")));
    }
    if let Some(path) = env_file {
        return Ok(TokenInput::File(to_file(&path, ENV_WEBUI_API_TOKEN_FILE)?));
    }
    if let Some(token) = env_token {
        return Ok(TokenInput::Direct(token));
    }
    if is_docker && docker_api_token_file.exists() {
        return Ok(TokenInput::File(docker_api_token_file.to_path_buf()));
    }
    Ok(TokenInput::None)
}

fn prepare_admin_password(input: &PasswordInput, old: &WebUiSettings) -> Result<(String, Option<String>), UsageError> {
    match input {
        PasswordInput::None => Ok((old.password_hash.clone(), None)),
        PasswordInput::File(path) => {
            let pw = web_ui_password::read(path)?;
            Ok((passwords::hash(&pw), Some(format!("Web interface password set from {}", path.display()))))
        }
        PasswordInput::Direct(pw) => {
            web_ui_password::validate_password(pw, ENV_WEBUI_PASSWORD)?;
            Ok((passwords::hash(pw), Some(format!("Web interface password set from {ENV_WEBUI_PASSWORD}"))))
        }
    }
}

fn prepare_guest_password(
    input: &GuestInput,
    admin_hash: &str,
    old: &WebUiSettings,
) -> Result<(String, Option<String>), UsageError> {
    match input {
        GuestInput::Keep => Ok((old.guest_password_hash.clone(), None)),
        GuestInput::Clear => Ok((String::new(), None)),
        GuestInput::File(path) => {
            let guest = web_ui_password::read_guest(path)?;
            if !admin_hash.is_empty() && passwords::matches(&guest, admin_hash) {
                return Err(UsageError(format!(
                    "The guest password in {} is the web interface password: choose another one.",
                    path.display()
                )));
            }
            Ok((passwords::hash(&guest), Some(format!("Web interface guest password set from {}", path.display()))))
        }
        GuestInput::Direct(guest) => {
            web_ui_password::validate_password(guest, ENV_WEBUI_GUEST_PASSWORD)?;
            if !admin_hash.is_empty() && passwords::matches(guest, admin_hash) {
                return Err(UsageError(format!(
                    "The guest password in {ENV_WEBUI_GUEST_PASSWORD} is the web interface password: choose another one."
                )));
            }
            Ok((
                passwords::hash(guest),
                Some(format!("Web interface guest password set from {ENV_WEBUI_GUEST_PASSWORD}")),
            ))
        }
    }
}

fn prepare_token(input: &TokenInput) -> Result<Option<(Zeroizing<String>, String)>, UsageError> {
    match input {
        TokenInput::None => Ok(None),
        TokenInput::File(path) => {
            let raw = web_ui_password::read_first_line(path, "API token")?;
            let token = Zeroizing::new(raw.trim().to_owned());
            if !api_token::is_valid(&token) {
                return Err(UsageError(format!(
                    "The API token in {} must be {} to {} characters of A-Z, a-z, 0-9, '-' or '_'.",
                    path.display(),
                    api_token::MIN_LENGTH,
                    api_token::MAX_LENGTH
                )));
            }
            Ok(Some((token, format!("API token set from {}", path.display()))))
        }
        TokenInput::Direct(token) => {
            if !api_token::is_valid(token) {
                return Err(UsageError(format!(
                    "The API token in {ENV_WEBUI_API_TOKEN} must be {} to {} characters of A-Z, a-z, 0-9, '-' or '_'.",
                    api_token::MIN_LENGTH,
                    api_token::MAX_LENGTH
                )));
            }
            Ok(Some((token.clone(), format!("API token set from {ENV_WEBUI_API_TOKEN}"))))
        }
    }
}

fn non_empty_trimmed(value: Option<String>) -> Option<String> {
    value.and_then(|v| {
        let trimmed = v.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn to_file(value: &str, name: &str) -> Result<PathBuf, UsageError> {
    if value.contains('\0') {
        return Err(UsageError(format!("Invalid file for {name}")));
    }
    Ok(PathBuf::from(value))
}

fn parse_opt_bool(raw: Option<String>, name: &str) -> Result<Option<bool>, UsageError> {
    let Some(value) = non_empty_trimmed(raw) else {
        return Ok(None);
    };
    match value.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(Some(true)),
        "false" | "0" | "no" | "off" => Ok(Some(false)),
        _ => Err(UsageError(format!("Invalid value for {name}: {value} (use true or false)"))),
    }
}
