// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Port forwarding synchronisation with a Gluetun VPN sidecar control server.
//!
//! Polls Gluetun's HTTP API every 60 seconds for the dynamically forwarded port (`/v1/portforward`,
//! falling back to legacy `/v1/openvpn/portforwarded` on HTTP 404), along with best-effort VPN
//! status (`/v1/vpn/status` with fallback `/v1/openvpn/status`) and public VPN IP (`/v1/publicip/ip`).
//! Authentication uses the optional `X-API-Key` header, kept as a secret and never logged.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use url::Url;

use crate::config::preferences::Preferences;
use crate::net::http_route;

/// Default Gluetun control server address when running in a shared container network namespace.
pub const DEFAULT_URL: &str = "http://127.0.0.1:8000";
/// Default polling cadence.
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);
/// The longest time between two polls of a Gluetun that does not answer.
pub const MAX_PAUSE: Duration = Duration::from_secs(10 * 60);
/// Per-request HTTP timeout.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Environment variable overriding the Gluetun control server URL (and enabling sync when set).
pub const ENV_URL: &str = "NJMULE_GLUETUN_URL";
/// Environment variable providing the Gluetun API key.
pub const ENV_API_KEY: &str = "NJMULE_GLUETUN_API_KEY";
/// Environment variable naming a file whose first line is the Gluetun API key.
pub const ENV_API_KEY_FILE: &str = "NJMULE_GLUETUN_API_KEY_FILE";
/// Default Docker secret path for the Gluetun API key.
pub const DEFAULT_SECRET_FILE: &str = "/run/secrets/njmule_gluetun_api_key";

const HEADER_API_KEY: &str = "X-API-Key";
const ROUTE_PORT_FORWARD: &str = "/v1/portforward";
const ROUTE_PORT_FORWARD_LEGACY: &str = "/v1/openvpn/portforwarded";
const ROUTE_VPN_STATUS: &str = "/v1/vpn/status";
const ROUTE_VPN_STATUS_LEGACY: &str = "/v1/openvpn/status";
const ROUTE_PUBLIC_IP: &str = "/v1/publicip/ip";

/// Resolved runtime configuration for Gluetun port sync.
#[derive(Clone, PartialEq, Eq)]
pub struct GluetunConfig {
    pub enabled: bool,
    pub url: String,
    pub api_key: String,
}

impl fmt::Debug for GluetunConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GluetunConfig")
            .field("enabled", &self.enabled)
            .field("url", &self.url)
            .field("api_key", if self.api_key.is_empty() { &"" } else { &"<redacted>" })
            .finish()
    }
}

/// Latest values observed from Gluetun.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GluetunUpdate {
    pub port: Option<u16>,
    pub vpn_status: Option<String>,
    pub public_ip: Option<String>,
    pub error: Option<String>,
}

/// Callback invoked when the observed Gluetun state changes (and once on the first poll).
pub type Report = Arc<dyn Fn(GluetunUpdate) + Send + Sync>;

/// Running Gluetun polling loop. Stops cleanly on [`GluetunPortSync::stop`] or drop.
pub struct GluetunPortSync {
    stop_tx: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl GluetunPortSync {
    /// Starts polling `url` immediately and then every `poll_interval`.
    pub fn start(url: String, api_key: String, poll_interval: Duration, report: Report) -> Self {
        let (stop_tx, stop_rx) = watch::channel(false);
        let task = tokio::spawn(run_loop(url, api_key, poll_interval, stop_rx, report));
        Self { stop_tx, task: Some(task) }
    }

    /// Stops polling and waits for the background task to exit.
    pub async fn stop(mut self) {
        let _ = self.stop_tx.send(true);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for GluetunPortSync {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// Validates a Gluetun control server URL (`http` or `https`, non-empty host, no embedded credentials).
pub fn validate_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("gluetun.url must not be empty when Gluetun port sync is enabled".to_owned());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "gluetun.url must be a valid http:// or https:// URL".to_owned())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("gluetun.url must use http:// or https://".to_owned());
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("gluetun.url must include a host".to_owned());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("gluetun.url must not contain credentials; use gluetun.apiKey instead".to_owned());
    }
    Ok(parsed)
}

/// Resolves effective Gluetun settings from preferences, environment variables and optional secret file.
pub fn effective_config(preferences: &Preferences) -> GluetunConfig {
    let env_url = std::env::var(ENV_URL).ok();
    let env_key = std::env::var(ENV_API_KEY).ok();
    let key_file_path = std::env::var(ENV_API_KEY_FILE).ok();
    let secret_file_contents = key_file_path
        .as_deref()
        .and_then(|path| read_first_line(Path::new(path)))
        .or_else(|| read_first_line(Path::new(DEFAULT_SECRET_FILE)));
    resolve_config(preferences, env_url.as_deref(), env_key.as_deref(), secret_file_contents.as_deref())
}

/// Pure helper combining preferences with explicit environment/secret overrides.
pub fn resolve_config(
    preferences: &Preferences,
    env_url: Option<&str>,
    env_api_key: Option<&str>,
    secret_file_key: Option<&str>,
) -> GluetunConfig {
    let env_url = env_url.map(str::trim).filter(|value| !value.is_empty());
    let enabled = preferences.gluetun_enabled || env_url.is_some();
    let url = env_url
        .map(str::to_owned)
        .or_else(|| {
            let trimmed = preferences.gluetun_url.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        })
        .unwrap_or_else(|| DEFAULT_URL.to_owned());
    let api_key = env_api_key
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| secret_file_key.map(str::trim).filter(|value| !value.is_empty()))
        .map(str::to_owned)
        .unwrap_or_else(|| preferences.gluetun_api_key.trim().to_owned());
    GluetunConfig { enabled, url, api_key }
}

fn read_first_line(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let line = content.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

/// Queries Gluetun once for the forwarded port, VPN status and public IP.
pub async fn poll_once(client: &reqwest::Client, base_url: &str, api_key: &str) -> GluetunUpdate {
    let base = match validate_url(base_url) {
        Ok(url) => url.as_str().trim_end_matches('/').to_owned(),
        Err(message) => return GluetunUpdate { error: Some(message), ..GluetunUpdate::default() },
    };
    let headers = match build_headers(api_key) {
        Ok(headers) => headers,
        Err(message) => return GluetunUpdate { error: Some(message), ..GluetunUpdate::default() },
    };

    let port = match fetch_forwarded_port(client, &base, &headers).await {
        Ok(port) => port,
        Err(message) => return GluetunUpdate { error: Some(message), ..GluetunUpdate::default() },
    };
    let vpn_status = fetch_vpn_status(client, &base, &headers).await;
    let public_ip = fetch_public_ip(client, &base, &headers).await;
    GluetunUpdate { port, vpn_status, public_ip, error: None }
}

fn build_headers(api_key: &str) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    let trimmed = api_key.trim();
    if !trimmed.is_empty() {
        let value = HeaderValue::from_str(trimmed)
            .map_err(|_| "gluetun.apiKey contains invalid HTTP header characters".to_owned())?;
        headers.insert(HeaderName::from_static("x-api-key"), value);
    }
    Ok(headers)
}

async fn fetch_forwarded_port(
    client: &reqwest::Client,
    base: &str,
    headers: &HeaderMap,
) -> Result<Option<u16>, String> {
    let primary = format!("{base}{ROUTE_PORT_FORWARD}");
    let response = client
        .get(&primary)
        .headers(headers.clone())
        .send()
        .await
        .map_err(|err| format!("Gluetun request failed: {}", sanitize_error(&err)))?;

    let response = if response.status() == reqwest::StatusCode::NOT_FOUND {
        let legacy = format!("{base}{ROUTE_PORT_FORWARD_LEGACY}");
        client
            .get(&legacy)
            .headers(headers.clone())
            .send()
            .await
            .map_err(|err| format!("Gluetun legacy port request failed: {}", sanitize_error(&err)))?
    } else {
        response
    };

    let status = response.status();
    if !status.is_success() {
        return Err(format!("Gluetun port endpoint returned HTTP {}", status.as_u16()));
    }
    let body = response
        .text()
        .await
        .map_err(|err| format!("Could not read Gluetun port response: {}", sanitize_error(&err)))?;
    parse_port_response(&body)
}

async fn fetch_vpn_status(client: &reqwest::Client, base: &str, headers: &HeaderMap) -> Option<String> {
    let primary = format!("{base}{ROUTE_VPN_STATUS}");
    let response = client.get(&primary).headers(headers.clone()).send().await.ok()?;
    let response = if response.status() == reqwest::StatusCode::NOT_FOUND {
        let legacy = format!("{base}{ROUTE_VPN_STATUS_LEGACY}");
        client.get(&legacy).headers(headers.clone()).send().await.ok()?
    } else {
        response
    };
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    parse_vpn_status_response(&body)
}

async fn fetch_public_ip(client: &reqwest::Client, base: &str, headers: &HeaderMap) -> Option<String> {
    let url = format!("{base}{ROUTE_PUBLIC_IP}");
    let response = client.get(&url).headers(headers.clone()).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    parse_public_ip_response(&body)
}

#[derive(Deserialize)]
struct PortPayload {
    port: Option<u32>,
}

/// Parses a Gluetun `/v1/portforward` or `/v1/openvpn/portforwarded` JSON body.
pub fn parse_port_response(body: &str) -> Result<Option<u16>, String> {
    let payload: PortPayload =
        serde_json::from_str(body).map_err(|_| "Gluetun returned invalid JSON for port forward".to_owned())?;
    match payload.port {
        None | Some(0) => Ok(None),
        Some(value) => {
            u16::try_from(value).map(Some).map_err(|_| format!("Gluetun returned out-of-range port {value}"))
        }
    }
}

#[derive(Deserialize)]
struct StatusPayload {
    status: Option<String>,
}

/// Parses a Gluetun `/v1/vpn/status` or `/v1/openvpn/status` JSON body.
pub fn parse_vpn_status_response(body: &str) -> Option<String> {
    let payload: StatusPayload = serde_json::from_str(body).ok()?;
    let trimmed = payload.status?.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

#[derive(Deserialize)]
struct PublicIpPayload {
    public_ip: Option<String>,
}

/// Parses a Gluetun `/v1/publicip/ip` JSON body.
pub fn parse_public_ip_response(body: &str) -> Option<String> {
    let payload: PublicIpPayload = serde_json::from_str(body).ok()?;
    let trimmed = payload.public_ip?.trim().to_owned();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn sanitize_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "request timed out".to_owned()
    } else if err.is_connect() {
        "could not connect".to_owned()
    } else if let Some(status) = err.status() {
        format!("HTTP {}", status.as_u16())
    } else {
        let _ = HEADER_API_KEY;
        "network error".to_owned()
    }
}

/// How long to wait for the next poll after so many failed ones in a row: twice as long after each but the first, up to
/// [`MAX_PAUSE`].
pub fn pause_after(interval: Duration, failures: u32) -> Duration {
    let times = 1u32.checked_shl(failures.saturating_sub(1)).unwrap_or(u32::MAX);
    interval.saturating_mul(times).min(MAX_PAUSE.max(interval))
}

async fn run_loop(
    url: String,
    api_key: String,
    poll_interval: Duration,
    mut stop_rx: watch::Receiver<bool>,
    report: Report,
) {
    let client = match http_route::lan_client(REQUEST_TIMEOUT) {
        Ok(client) => client,
        Err(_) => {
            report(GluetunUpdate {
                error: Some("Could not initialise HTTP client for Gluetun".to_owned()),
                ..GluetunUpdate::default()
            });
            return;
        }
    };

    let interval = poll_interval.max(Duration::from_secs(1));
    let mut last: Option<GluetunUpdate> = None;
    let mut failures = 0u32;

    loop {
        if *stop_rx.borrow() {
            return;
        }
        let update = poll_once(&client, &url, &api_key).await;
        failures = if update.error.is_some() { failures.saturating_add(1) } else { 0 };
        if last.as_ref() != Some(&update) {
            report(update.clone());
            last = Some(update);
        }
        tokio::select! {
            _ = tokio::time::sleep(pause_after(interval, failures)) => {}
            changed = stop_rx.changed() => {
                if changed.is_err() || *stop_rx.borrow() {
                    return;
                }
            }
        }
    }
}
