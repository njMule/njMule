// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opt-in Model Context Protocol (MCP) server over Streamable HTTP (`POST /mcp`).
//!
//! Speaks JSON-RPC 2.0 statelessly (`initialize`, `server/discover`, `ping`, `tools/list`,
//! `tools/call`) with Bearer / `X-API-Key` authentication against `api-token`, Origin checking to
//! prevent cross-site DNS rebinding, paginated list responses, and explicit `confirm: true` guards
//! on destructive actions. With `mcp.readOnly` only the tools that change nothing are offered.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use serde_json::{Value, json};
use url::Url;

use crate::api::ed2k_link::Ed2kLink;
use crate::api::engine_event::EngineEvent;
use crate::api::nj_mule_engine::NjMuleEngine;
use crate::api::nj_mule_info;
use crate::api::search_request::Scope;
use crate::remote::api_json;
use crate::remote::api_token;
use crate::remote::recent_log::RecentLog;
use crate::remote::remote_api::{Client, Guard};
use crate::remote::search_collector::{Asked, SearchCollector};
use crate::server::server_list::Address;

const MAX_MCP_BODY: usize = 512 * 1024;
const DEFAULT_PAGE_SIZE: usize = 50;
const MAX_PAGE_SIZE: usize = 200;
const PROTOCOL_VERSION: &str = "2025-03-26";

const INSTRUCTIONS: &str = "Controls an njMule eD2K and Kad client. Call get_status first to check server and Kad \
    connectivity. Use connect_server or connect_kad if disconnected. To find and download a file: call search_start, \
    poll search_results until done is true, then call add_download with the ed2k link. Lists are paginated via limit \
    and offset. Destructive actions (cancel_download, clear_completed_downloads) require confirm: true — ask the user \
    first.";
const READ_ONLY_INSTRUCTIONS: &str = "Shows what an njMule eD2K and Kad client is doing. Access is read-only: nothing \
    can be changed, downloaded or searched for until the user turns off read-only access in njMule's settings. Lists \
    are paginated via limit and offset.";

/// Shared state for the MCP HTTP router.
#[derive(Clone)]
pub struct McpServer<E: NjMuleEngine> {
    engine: E,
    config_dir: PathBuf,
    guard: Guard,
    searches: Arc<Mutex<SearchCollector>>,
    log: Arc<Mutex<RecentLog>>,
}

impl<E: NjMuleEngine> McpServer<E> {
    /// Creates an MCP server backed by `engine`, collecting search results from its event stream.
    pub fn new(engine: E, config_dir: PathBuf, guard: Guard) -> Self {
        let searches = Arc::new(Mutex::new(SearchCollector::default()));
        let log = Arc::new(Mutex::new(RecentLog::default()));
        let mut subscription = engine.subscribe();
        let collector = Arc::clone(&searches);
        let lines = Arc::clone(&log);
        for event in std::mem::take(&mut subscription.missed) {
            if let EngineEvent::Log(line) = event {
                lines.lock().unwrap_or_else(PoisonError::into_inner).add(line);
            }
        }
        tokio::spawn(async move {
            loop {
                match subscription.live.recv().await {
                    Ok(EngineEvent::SearchResults { search, results }) => {
                        collector.lock().unwrap_or_else(PoisonError::into_inner).add(search, results);
                    }
                    Ok(EngineEvent::SearchEnded { search, .. }) => {
                        collector.lock().unwrap_or_else(PoisonError::into_inner).ended(search);
                    }
                    Ok(EngineEvent::Log(line)) => lines.lock().unwrap_or_else(PoisonError::into_inner).add(line),
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        Self { engine, config_dir, guard, searches, log }
    }

    /// Builds an Axum router serving `/mcp`.
    pub fn router(self) -> Router {
        Router::new().route("/mcp", any(handle_mcp::<E>)).with_state(self)
    }

    fn is_enabled(&self) -> bool {
        self.engine.preferences().mcp_enabled
    }

    fn is_read_only(&self) -> bool {
        self.engine.preferences().mcp_read_only
    }

    fn authorize(&self, headers: &HeaderMap, client: IpAddr) -> bool {
        let Some(expected) = api_token::load(&self.config_dir).ok().flatten() else {
            return false;
        };
        let Some(presented) = extract_token(headers) else {
            return false;
        };
        if api_token::matches(&expected, &presented) {
            return true;
        }
        let _ = (self.guard)(client);
        false
    }
}

async fn handle_mcp<E: NjMuleEngine>(State(server): State<McpServer<E>>, request: Request) -> Response {
    if !server.is_enabled() {
        return json_status(StatusCode::NOT_FOUND, &json!({"error": "MCP server is off."}));
    }
    if request.method() != Method::POST {
        let mut resp = StatusCode::METHOD_NOT_ALLOWED.into_response();
        resp.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
        return resp;
    }
    let headers = request.headers().clone();
    if !origin_allowed(&headers) {
        return json_status(StatusCode::FORBIDDEN, &json!({"error": "Origin not allowed."}));
    }
    let client = request.extensions().get::<Client>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0);
    if !server.authorize(&headers, client) {
        let mut resp = json_status(StatusCode::UNAUTHORIZED, &json!({"error": "Valid API token required."}));
        resp.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return resp;
    }
    let body: Bytes = match axum::body::to_bytes(request.into_body(), MAX_MCP_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return json_status(StatusCode::PAYLOAD_TOO_LARGE, &rpc_error(Value::Null, -32600, "Body too large")),
    };
    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(val) => val,
        Err(_) => return json_status(StatusCode::BAD_REQUEST, &rpc_error(Value::Null, -32700, "Parse error")),
    };
    let Some(obj) = parsed.as_object() else {
        return json_status(
            StatusCode::BAD_REQUEST,
            &rpc_error(Value::Null, -32600, "Invalid request: send one JSON-RPC object per POST"),
        );
    };

    let version_ok = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method = obj.get("method").and_then(Value::as_str).unwrap_or_default();
    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    if !version_ok || method.is_empty() {
        if obj.contains_key("result") || obj.contains_key("error") {
            return StatusCode::ACCEPTED.into_response();
        }
        return json_status(StatusCode::BAD_REQUEST, &rpc_error(id, -32600, "Invalid request"));
    }
    if !has_id {
        // JSON-RPC notifications (e.g. notifications/initialized, notifications/cancelled) return 202 with no body.
        return StatusCode::ACCEPTED.into_response();
    }

    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));
    let reply = dispatch(&server, id, method, &params).await;
    let status = match reply.get("error").and_then(|e| e.get("code")).and_then(Value::as_i64) {
        Some(-32600) => StatusCode::BAD_REQUEST,
        Some(-32601) => StatusCode::NOT_FOUND,
        _ => StatusCode::OK,
    };
    json_status(status, &reply)
}

async fn dispatch<E: NjMuleEngine>(server: &McpServer<E>, id: Value, method: &str, params: &Value) -> Value {
    let server_info = json!({
        "name": "njmule",
        "title": nj_mule_info::NAME,
        "version": nj_mule_info::version(),
    });
    let capabilities = json!({"tools": {"listChanged": false}});
    let instructions = if server.is_read_only() { READ_ONLY_INSTRUCTIONS } else { INSTRUCTIONS };

    match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION);
            let chosen = if matches!(requested, "2024-11-05" | "2025-03-26" | "2025-06-18") {
                requested
            } else {
                PROTOCOL_VERSION
            };
            rpc_result(
                id,
                json!({
                    "protocolVersion": chosen,
                    "capabilities": capabilities,
                    "serverInfo": server_info,
                    "instructions": instructions,
                }),
            )
        }
        "server/discover" => rpc_result(
            id,
            json!({
                "supportedVersions": [PROTOCOL_VERSION],
                "capabilities": capabilities,
                "serverInfo": server_info,
                "instructions": instructions,
            }),
        ),
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, json!({"tools": tool_definitions(server.is_read_only())})),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return rpc_error(id, -32602, "Missing tool name");
            };
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let outcome = call_tool(server, name, &args).await;
            rpc_result(id, outcome)
        }
        _ => rpc_error(id, -32601, &format!("Method not found: {method}")),
    }
}

async fn call_tool<E: NjMuleEngine>(server: &McpServer<E>, name: &str, args: &Value) -> Value {
    if server.is_read_only() && !READING_TOOLS.contains(&name) {
        return tool_err("Access is read-only: the user can allow changes in njMule's settings (mcp.readOnly).");
    }
    match name {
        "get_status" => match server.engine.status().await {
            Some(status) => {
                let prefs = server.engine.preferences();
                let reach = api_json::Reach { upnp: prefs.upnp, router_traversal: prefs.router_traversal() };
                tool_ok(api_json::status(&status, None, None, reach))
            }
            None => tool_err("Engine status is unavailable."),
        },
        "list_downloads" => {
            let items: Vec<Value> =
                server.engine.downloads().await.iter().map(|d| api_json::download(d, false)).collect();
            tool_ok(paginate(&items, args))
        }
        "list_uploads" => {
            let items: Vec<Value> = server.engine.uploads().await.iter().map(api_json::upload).collect();
            tool_ok(paginate(&items, args))
        }
        "list_shared_files" => {
            let items: Vec<Value> = server.engine.shared_files().await.iter().map(api_json::shared_file).collect();
            tool_ok(paginate(&items, args))
        }
        "list_servers" => {
            let items: Vec<Value> = server.engine.servers().await.iter().map(api_json::server).collect();
            tool_ok(paginate(&items, args))
        }
        "get_kad" => tool_ok(json!({"kad": server.engine.kad().await.as_ref().map(api_json::kad)})),
        "list_categories" => {
            let items: Vec<Value> = server.engine.categories().await.iter().map(api_json::category).collect();
            tool_ok(paginate(&items, args))
        }
        "get_limits" => tool_ok(api_json::limits(&server.engine.preferences())),
        "get_log" => {
            let after = args.get("after").and_then(Value::as_u64).unwrap_or(0);
            let lines = server.log.lock().unwrap_or_else(PoisonError::into_inner).after(after);
            let wanted = args.get("limit").and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok());
            let wanted = wanted.filter(|&v| v > 0).map_or(DEFAULT_PAGE_SIZE, |v| v.min(MAX_PAGE_SIZE));
            let latest = lines.len().saturating_sub(wanted);
            tool_ok(json!({"lines": lines.iter().skip(latest).map(api_json::log_entry).collect::<Vec<_>>()}))
        }
        "set_limits" => {
            let mut changes = BTreeMap::new();
            for (name, key) in [("uploadKiBps", "limits.uploadKiBps"), ("downloadKiBps", "limits.downloadKiBps")] {
                if let Some(limit) = args.get(name) {
                    let Some(limit) = limit.as_u64() else {
                        return tool_err(&format!("'{name}' must be a whole number of KiB/s, 0 for no limit."));
                    };
                    changes.insert(key.to_owned(), limit.to_string());
                }
            }
            match server.engine.update_preferences(&changes) {
                Ok(now) => tool_ok(api_json::limits(&now)),
                Err(reason) => tool_err(&reason),
            }
        }
        "set_download_category" => {
            let Some(category) = args.get("category").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok())
            else {
                return tool_err("Missing integer 'category' (0 for none).");
            };
            match parse_hash_arg(args) {
                Ok(hash) if server.engine.set_download_category(hash, category).await => tool_ok(json!({"ok": true})),
                Ok(_) => tool_err("Download or category not found."),
                Err(msg) => tool_err(msg),
            }
        }
        "connect_server" => {
            let address = match args.get("address").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => match Address::parse(raw) {
                    Some(addr) => Some(addr),
                    None => return tool_err(&format!("Invalid server address: {raw}")),
                },
                None => None,
            };
            match server.engine.connect_server(address).await {
                Ok(()) => tool_ok(json!({"ok": true})),
                Err(e) => tool_err(&format!("Could not connect to server: {e:?}")),
            }
        }
        "disconnect_server" => {
            server.engine.disconnect_server().await;
            tool_ok(json!({"ok": true}))
        }
        "connect_kad" => {
            server.engine.connect_kad().await;
            tool_ok(json!({"ok": true}))
        }
        "disconnect_kad" => {
            server.engine.disconnect_kad().await;
            tool_ok(json!({"ok": true}))
        }
        "search_start" => {
            let Some(query) = args.get("query").and_then(Value::as_str).map(str::trim).filter(|q| !q.is_empty()) else {
                return tool_err("Missing non-empty 'query'.");
            };
            let scope = match args.get("scope").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                Some(raw) => match Scope::parse(raw) {
                    Some(scope) => Some(scope),
                    None => return tool_err("Invalid scope: expected 'server', 'global' or 'kad'."),
                },
                None => None,
            };
            match server.engine.start_search(query.to_owned(), scope).await {
                Ok(id) => {
                    let asked = Asked {
                        expression: query.to_owned(),
                        scope: scope.map_or_else(|| "auto".to_owned(), |s| s.name().to_owned()),
                    };
                    server.searches.lock().unwrap_or_else(PoisonError::into_inner).started(id, asked);
                    tool_ok(json!({"searchId": id}))
                }
                Err(e) => tool_err(&format!("Could not start search: {e:?}")),
            }
        }
        "search_results" => {
            let Some(search_id) = args.get("searchId").and_then(Value::as_u64) else {
                return tool_err("Missing integer 'searchId'.");
            };
            let snapshot = {
                let guard = server.searches.lock().unwrap_or_else(PoisonError::into_inner);
                guard.results(search_id).map(|list| {
                    let done = !guard.running(search_id);
                    let results: Vec<Value> = list
                        .iter()
                        .map(|r| {
                            let mut val = api_json::search_result(r);
                            if let (Ok(link), Some(map)) = (r.link(), val.as_object_mut()) {
                                map.insert("link".to_owned(), json!(link.to_uri()));
                            }
                            val
                        })
                        .collect();
                    (done, results)
                })
            };
            match snapshot {
                Some((done, results)) => {
                    let mut page = paginate(&results, args);
                    if let Some(map) = page.as_object_mut() {
                        map.insert("searchId".to_owned(), json!(search_id));
                        map.insert("done".to_owned(), json!(done));
                    }
                    tool_ok(page)
                }
                None => tool_err("Unknown searchId."),
            }
        }
        "add_download" => {
            let Some(link_str) = args.get("link").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            else {
                return tool_err("Missing 'link' (ed2k://|file|...|).");
            };
            let file_link = match Ed2kLink::parse(link_str) {
                Ok(Ed2kLink::File(link)) => link,
                _ => return tool_err("Invalid eD2K file link."),
            };
            let category = args.get("category").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok());
            let paused = args.get("paused").and_then(Value::as_bool);
            match server.engine.add_download_in(file_link, category, paused).await {
                Ok(info) => tool_ok(api_json::download(&info, false)),
                Err(e) => tool_err(&e.to_string()),
            }
        }
        "pause_download" => match parse_hash_arg(args) {
            Ok(hash) => match server.engine.pause_download(hash).await {
                Some(info) => tool_ok(api_json::download(&info, false)),
                None => tool_err("Download not found."),
            },
            Err(msg) => tool_err(msg),
        },
        "resume_download" => match parse_hash_arg(args) {
            Ok(hash) => match server.engine.resume_download(hash).await {
                Some(info) => tool_ok(api_json::download(&info, false)),
                None => tool_err("Download not found or already running."),
            },
            Err(msg) => tool_err(msg),
        },
        "stop_download" => match parse_hash_arg(args) {
            Ok(hash) => {
                if server.engine.stop_download(hash).await {
                    tool_ok(json!({"ok": true}))
                } else {
                    tool_err("Download not found.")
                }
            }
            Err(msg) => tool_err(msg),
        },
        "cancel_download" => {
            if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                return tool_err("Destructive action: pass confirm: true after asking the user.");
            }
            match parse_hash_arg(args) {
                Ok(hash) => {
                    if server.engine.cancel_download(hash).await {
                        tool_ok(json!({"ok": true}))
                    } else {
                        tool_err("Download not found or could not be cancelled.")
                    }
                }
                Err(msg) => tool_err(msg),
            }
        }
        "clear_completed_downloads" => {
            if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                return tool_err("Destructive action: pass confirm: true after asking the user.");
            }
            let cleared = server.engine.clear_completed_downloads().await;
            tool_ok(json!({"cleared": cleared}))
        }
        _ => tool_err(&format!("Unknown tool: {name}")),
    }
}

fn parse_hash_arg(args: &Value) -> Result<[u8; 16], &'static str> {
    let raw = args.get("hash").and_then(Value::as_str).map(str::trim).ok_or("Missing 32-hex 'hash'.")?;
    if raw.len() != 32 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid 32-hex 'hash'.");
    }
    let decoded = data_encoding::HEXLOWER_PERMISSIVE.decode(raw.as_bytes()).map_err(|_| "Invalid hex 'hash'.")?;
    <[u8; 16]>::try_from(decoded).map_err(|_| "Invalid 16-byte 'hash'.")
}

fn paginate(items: &[Value], args: &Value) -> Value {
    let offset = args.get("offset").and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok()).unwrap_or(0);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .filter(|&v| v > 0)
        .map_or(DEFAULT_PAGE_SIZE, |v| v.min(MAX_PAGE_SIZE));
    let total = items.len();
    let end = offset.saturating_add(limit).min(total);
    let slice = if offset < total { items.get(offset..end).unwrap_or_default() } else { &[] };
    json!({
        "total": total,
        "offset": offset,
        "limit": limit,
        "items": slice,
    })
}

// The tools that change nothing, all there are with read-only access.
const READING_TOOLS: [&str; 10] = [
    "get_status",
    "get_kad",
    "get_limits",
    "get_log",
    "list_categories",
    "list_downloads",
    "list_servers",
    "list_shared_files",
    "list_uploads",
    "search_results",
];

/// Tool schemas advertised by `tools/list`, those that change something left out with read-only access.
pub fn tool_definitions(read_only: bool) -> Vec<Value> {
    let mut tools = all_tools();
    tools.retain(|tool| !read_only || READING_TOOLS.contains(&name_of(tool)));
    tools
}

fn name_of(tool: &Value) -> &str {
    tool.get("name").and_then(Value::as_str).unwrap_or_default()
}

fn all_tools() -> Vec<Value> {
    let page_props = json!({
        "limit": {"type": "integer", "minimum": 1, "maximum": MAX_PAGE_SIZE, "default": DEFAULT_PAGE_SIZE},
        "offset": {"type": "integer", "minimum": 0, "default": 0},
    });
    let hash_schema = json!({
        "type": "object",
        "required": ["hash"],
        "properties": {"hash": {"type": "string", "description": "32-character hex MD4 file hash"}},
    });
    vec![
        tool(
            "get_status",
            "Return current server, Kad, transfer rate and port status.",
            json!({"type": "object", "properties": {}}),
        ),
        tool("list_downloads", "List downloads (paginated).", json!({"type": "object", "properties": page_props})),
        tool(
            "list_uploads",
            "List active upload slots and queue (paginated).",
            json!({"type": "object", "properties": page_props}),
        ),
        tool(
            "list_shared_files",
            "List shared files (paginated).",
            json!({"type": "object", "properties": page_props}),
        ),
        tool(
            "list_servers",
            "List known eD2K servers (paginated).",
            json!({"type": "object", "properties": page_props}),
        ),
        tool(
            "connect_server",
            "Connect to an eD2K server (optional host:port; omits to pick automatically).",
            json!({"type": "object", "properties": {"address": {"type": "string"}}}),
        ),
        tool(
            "disconnect_server",
            "Disconnect from the current eD2K server.",
            json!({"type": "object", "properties": {}}),
        ),
        tool(
            "get_kad",
            "Return the state of the Kad network: contacts, firewall, estimated users and files.",
            json!({"type": "object", "properties": {}}),
        ),
        tool(
            "list_categories",
            "List the download categories (paginated).",
            json!({"type": "object", "properties": page_props}),
        ),
        tool(
            "get_limits",
            "Return the speed limits in KiB/s, 0 for none.",
            json!({"type": "object", "properties": {}}),
        ),
        tool(
            "get_log",
            "Return the latest log lines, oldest first; 'after' skips those up to that sequence number.",
            json!({
                "type": "object",
                "properties": {
                    "limit": {"type": "integer", "minimum": 1, "maximum": MAX_PAGE_SIZE, "default": DEFAULT_PAGE_SIZE},
                    "after": {"type": "integer", "minimum": 0},
                },
            }),
        ),
        tool(
            "set_limits",
            "Change the speed limits in KiB/s, 0 for none; a limit left out stays as it is.",
            json!({
                "type": "object",
                "properties": {
                    "uploadKiBps": {"type": "integer", "minimum": 0},
                    "downloadKiBps": {"type": "integer", "minimum": 0},
                },
            }),
        ),
        tool(
            "set_download_category",
            "Move a download to a category by its id (see list_categories), 0 for none.",
            json!({
                "type": "object",
                "required": ["hash", "category"],
                "properties": {
                    "hash": {"type": "string", "description": "32-character hex MD4 file hash"},
                    "category": {"type": "integer", "minimum": 0},
                },
            }),
        ),
        tool("connect_kad", "Start or join the Kad DHT network.", json!({"type": "object", "properties": {}})),
        tool("disconnect_kad", "Leave the Kad DHT network.", json!({"type": "object", "properties": {}})),
        tool(
            "search_start",
            "Start an eD2K/Kad search and return its searchId.",
            json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {"type": "string"},
                    "scope": {"type": "string", "enum": ["server", "global", "kad"]},
                },
            }),
        ),
        tool(
            "search_results",
            "Fetch paginated results collected so far for a searchId.",
            json!({
                "type": "object",
                "required": ["searchId"],
                "properties": {
                    "searchId": {"type": "integer"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": MAX_PAGE_SIZE},
                    "offset": {"type": "integer", "minimum": 0},
                },
            }),
        ),
        tool(
            "add_download",
            "Add a download from an ed2k:// file link.",
            json!({
                "type": "object",
                "required": ["link"],
                "properties": {
                    "link": {"type": "string"},
                    "category": {"type": "integer", "minimum": 0},
                    "paused": {"type": "boolean"},
                },
            }),
        ),
        tool("pause_download", "Pause a download by 32-hex hash.", hash_schema.clone()),
        tool("resume_download", "Resume a paused/stopped download by 32-hex hash.", hash_schema.clone()),
        tool("stop_download", "Stop a download by 32-hex hash.", hash_schema),
        tool(
            "cancel_download",
            "Cancel a download and delete its partial data. Requires confirm: true.",
            json!({
                "type": "object",
                "required": ["hash", "confirm"],
                "properties": {
                    "hash": {"type": "string"},
                    "confirm": {"type": "boolean"},
                },
            }),
        ),
        tool(
            "clear_completed_downloads",
            "Remove completed entries from the downloads list (keeps files on disk). Requires confirm: true.",
            json!({
                "type": "object",
                "required": ["confirm"],
                "properties": {"confirm": {"type": "boolean"}},
            }),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    let reads = READING_TOOLS.contains(&name);
    let destroys = ["cancel_download", "clear_completed_downloads"].contains(&name);
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": reads,
            "destructiveHint": destroys,
        },
    })
}

fn tool_ok(structured: Value) -> Value {
    let text = structured.to_string();
    json!({
        "content": [{"type": "text", "text": text}],
        "structuredContent": structured,
        "isError": false,
    })
}

fn tool_err(message: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": message}],
        "isError": true,
    })
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn json_status(status: StatusCode, value: &Value) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(axum::body::Body::from(value.to_string()))
        .unwrap_or_else(|_| status.into_response())
}

fn extract_token(headers: &HeaderMap) -> Option<String> {
    if let Some(val) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let auth = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())?;
    let (scheme, token) = auth.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("Bearer") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    None
}

/// Refuses cross-site browser requests (DNS rebinding guard): non-browser clients send no `Origin`;
/// browsers must match the `Host` header.
pub fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::trim) else {
        return true;
    };
    if origin.is_empty() {
        return true;
    }
    let Ok(url) = Url::parse(origin) else {
        return false;
    };
    let Some(host_part) = url.host_str() else {
        return false;
    };
    let authority = match url.port() {
        Some(port) => format!("{host_part}:{port}"),
        None => host_part.to_owned(),
    };
    let Some(req_host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(str::trim) else {
        return false;
    };
    !req_host.is_empty() && req_host.eq_ignore_ascii_case(&authority)
}
