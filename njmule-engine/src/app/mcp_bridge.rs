// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Stdio-to-HTTP bridge for MCP clients (such as desktop AI assistants) that spawn a local command.
//!
//! Reads one JSON-RPC 2.0 message per line from standard input, forwards it via `POST <url>/mcp`
//! with `Authorization: Bearer <token>`, and writes each JSON-RPC response as a single line on
//! standard output (skipping `202 Accepted` notification acknowledgements).

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde_json::{Value, json};

use crate::config::app_directories::AppDirectories;
use crate::net::http_route;

const BRIDGE_TIMEOUT: Duration = Duration::from_secs(60);

/// Resolves the MCP endpoint URL from an optional `--remote-url` (which may end with `/api/v1` or `/mcp`)
/// or falls back to `http://127.0.0.1:<port>/mcp`.
pub fn resolve_mcp_url(remote_url: Option<&str>, web_port: u16) -> String {
    match remote_url.map(str::trim).filter(|s| !s.is_empty()) {
        Some(url) => {
            let trimmed = url.trim_end_matches('/');
            if trimmed.ends_with("/mcp") {
                trimmed.to_owned()
            } else if let Some(base) = trimmed.strip_suffix("/api/v1") {
                format!("{base}/mcp")
            } else {
                format!("{trimmed}/mcp")
            }
        }
        None => format!("http://127.0.0.1:{web_port}/mcp"),
    }
}

/// The command an MCP client of this computer starts to reach the njMule whose profile is `dirs`: the executable and its
/// arguments, naming the profile unless the command finds it by itself.
pub fn local_command(
    executable: &Path,
    dirs: &AppDirectories,
    found_alone: Option<&AppDirectories>,
) -> (String, Vec<String>) {
    let mut arguments = vec!["--mcp-bridge".to_owned()];
    let profile = dirs.config.parent().filter(|_| found_alone.is_none_or(|found| found.config != dirs.config));
    if let Some(profile) = profile {
        arguments.push("--config-dir".to_owned());
        arguments.push(profile.display().to_string());
    }
    (executable.display().to_string(), arguments)
}

/// Runs the stdio bridge loop over arbitrary `reader` and `writer` streams (used by CLI and tests).
pub async fn run_bridge<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    mcp_url: &str,
    token: &str,
) -> io::Result<()> {
    let client = http_route::lan_client(BRIDGE_TIMEOUT)?;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            return Ok(());
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(val) => val,
            Err(_) => {
                let err = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}});
                writeln!(writer, "{err}")?;
                writer.flush()?;
                continue;
            }
        };
        let id = parsed.get("id").cloned();
        let response = client
            .post(mcp_url)
            .header(CONTENT_TYPE, "application/json")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .body(trimmed.to_owned())
            .send()
            .await;
        match response {
            Ok(resp) if resp.status() == StatusCode::ACCEPTED => {
                // Notification accepted with no response body.
            }
            Ok(resp) => {
                let status = resp.status();
                let bytes = resp.bytes().await.unwrap_or_default();
                if let Ok(json_reply) = serde_json::from_slice::<Value>(&bytes) {
                    writeln!(writer, "{json_reply}")?;
                    writer.flush()?;
                } else if let Some(req_id) = id {
                    let err = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": {"code": -32000, "message": format!("MCP server returned HTTP {}", status.as_u16())},
                    });
                    writeln!(writer, "{err}")?;
                    writer.flush()?;
                }
            }
            Err(_) => {
                if let Some(req_id) = id {
                    let err = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": {"code": -32000, "message": "Could not reach njMule MCP endpoint"},
                    });
                    writeln!(writer, "{err}")?;
                    writer.flush()?;
                }
            }
        }
    }
}
