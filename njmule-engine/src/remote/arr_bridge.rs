// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sonarr/Radarr compatibility bridge over eD2K and Kad.
//!
//! Exposes a qBittorrent Web API v2 subset (`/api/v2/*`) backed by njMule's eD2K download queue
//! and a Torznab indexer (`/torznab/api`) backed by live eD2K/Kad searches. Both are opt-in
//! (`arr.enabled`, off by default) and authenticate against njMule's REST API token (`api-token`)
//! using constant-time comparison and per-client brute-force rate limiting.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use rand::Rng;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::api::category::Category;
use crate::api::download_info::{DownloadInfo, DownloadPriority, DownloadStatus};
use crate::api::engine_event::EngineEvent;
use crate::api::nj_mule_engine::{AddDownloadError, NjMuleEngine};
use crate::api::search_result::SearchResult;
use crate::remote::api_token;
use crate::remote::arr_compat::{self, TorznabItem};
use crate::remote::remote_api::{Client, Guard};

const QBIT_VERSION: &str = "v4.6.7";
const QBIT_API_VERSION: &str = "2.9.3";
const QBIT_SESSION_IDLE: Duration = Duration::from_secs(3600);
const QBIT_MAX_SESSIONS: usize = 64;
const QBIT_ETA_INFINITE: u64 = 8_640_000;
const MAX_FORM_BODY: usize = 1024 * 1024;
const MAX_CACHED_FEED_ITEMS: usize = 200;

/// Shared state for the Arr bridge router.
#[derive(Clone)]
pub struct ArrBridge<E: NjMuleEngine> {
    engine: E,
    config_dir: PathBuf,
    guard: Guard,
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
    feed_cache: Arc<Mutex<Vec<TorznabItem>>>,
}

impl<E: NjMuleEngine> ArrBridge<E> {
    /// Creates an Arr bridge backed by `engine`, reading `api-token` from `config_dir` and rate-limiting failed auth
    /// attempts via `guard`.
    pub fn new(engine: E, config_dir: PathBuf, guard: Guard) -> Self {
        Self {
            engine,
            config_dir,
            guard,
            sessions: Arc::new(Mutex::new(HashMap::new())),
            feed_cache: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Builds an Axum router serving `/api/v2/{group}/{name}` and `/torznab/api`.
    pub fn router(self) -> Router {
        Router::new()
            .route("/api/v2/{group}/{name}", any(handle_qbit::<E>))
            .route("/torznab/api", any(handle_torznab::<E>))
            .with_state(self)
    }

    fn is_enabled(&self) -> bool {
        self.engine.preferences().arr_bridge_enabled
    }

    fn expected_token(&self) -> Option<String> {
        api_token::load(&self.config_dir).ok().flatten()
    }

    fn check_key(&self, presented: &str, client: IpAddr) -> bool {
        let Some(expected) = self.expected_token() else {
            return false;
        };
        if !presented.is_empty() && api_token::matches(&expected, presented) {
            return true;
        }
        if !presented.is_empty() {
            let _ = (self.guard)(client);
        }
        false
    }

    fn qbit_authorized(&self, headers: &HeaderMap, client: IpAddr) -> bool {
        if let Some(key) = header_api_key(headers)
            && self.check_key(&key, client)
        {
            return true;
        }
        let Some(sid) = cookie_value(headers, "SID") else {
            return false;
        };
        let now = Instant::now();
        let mut map = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        map.retain(|_, last| now.saturating_duration_since(*last) <= QBIT_SESSION_IDLE);
        if let Some(last) = map.get_mut(&sid) {
            *last = now;
            true
        } else {
            false
        }
    }

    fn mint_sid(&self) -> String {
        let now = Instant::now();
        let mut raw = [0u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let sid = data_encoding::HEXLOWER.encode(&raw);
        let mut map = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        map.retain(|_, last| now.saturating_duration_since(*last) <= QBIT_SESSION_IDLE);
        while map.len() >= QBIT_MAX_SESSIONS {
            if let Some(oldest) = map.iter().min_by_key(|(_, ts)| **ts).map(|(k, _)| k.clone()) {
                map.remove(&oldest);
            } else {
                break;
            }
        }
        map.insert(sid.clone(), now);
        sid
    }

    fn drop_sid(&self, sid: &str) {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).remove(sid);
    }

    fn record_feed_items(&self, items: &[TorznabItem]) {
        if items.is_empty() {
            return;
        }
        let mut cache = self.feed_cache.lock().unwrap_or_else(PoisonError::into_inner);
        for item in items {
            if let Some(existing) = cache.iter_mut().find(|c| c.hash_hex == item.hash_hex) {
                *existing = item.clone();
            } else {
                cache.insert(0, item.clone());
            }
        }
        cache.truncate(MAX_CACHED_FEED_ITEMS);
    }

    fn cached_feed(&self, cats: &[u32], limit: usize) -> Vec<TorznabItem> {
        let cache = self.feed_cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache
            .iter()
            .filter(|item| cats.is_empty() || cats.iter().any(|&c| c / 1000 == item.category / 1000))
            .take(limit)
            .cloned()
            .collect()
    }
}

async fn handle_qbit<E: NjMuleEngine>(
    State(bridge): State<ArrBridge<E>>,
    Path((group, name)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !bridge.is_enabled() {
        return text_response(StatusCode::NOT_FOUND, "Arr bridge is off.");
    }
    let method = request.method().clone();
    if !matches!(method, Method::GET | Method::POST) {
        return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
    }
    let client = request.extensions().get::<Client>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0);
    let headers = request.headers().clone();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let body = if method == Method::POST {
        match axum::body::to_bytes(request.into_body(), MAX_FORM_BODY).await {
            Ok(bytes) => bytes,
            Err(_) => return text_response(StatusCode::PAYLOAD_TOO_LARGE, "Body too large"),
        }
    } else {
        Bytes::new()
    };
    let args = parse_args(&query, &headers, &body);

    if group == "auth" {
        return match name.as_str() {
            "login" => {
                if method != Method::POST {
                    return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
                }
                qbit_login(&bridge, &args, client)
            }
            "logout" => {
                if method != Method::POST {
                    return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
                }
                if let Some(sid) = cookie_value(&headers, "SID") {
                    bridge.drop_sid(&sid);
                }
                text_response(StatusCode::OK, "Ok.")
            }
            _ => text_response(StatusCode::NOT_FOUND, ""),
        };
    }

    if !bridge.qbit_authorized(&headers, client) {
        return text_response(StatusCode::FORBIDDEN, "Forbidden");
    }

    match group.as_str() {
        "app" => qbit_app(&bridge, &name, &method).await,
        "transfer" if name == "info" => qbit_transfer_info(&bridge).await,
        "torrents" => qbit_torrents(&bridge, &name, &method, &args).await,
        _ => text_response(StatusCode::NOT_FOUND, ""),
    }
}

fn qbit_login<E: NjMuleEngine>(bridge: &ArrBridge<E>, args: &HashMap<String, String>, client: IpAddr) -> Response {
    let password = args.get("password").map(String::as_str).unwrap_or_default();
    if bridge.expected_token().is_none() || password.is_empty() {
        return text_response(StatusCode::OK, "Fails.");
    }
    if !bridge.check_key(password, client) {
        return text_response(StatusCode::OK, "Fails.");
    }
    let sid = bridge.mint_sid();
    let mut response = text_response(StatusCode::OK, "Ok.");
    if let Ok(cookie) = HeaderValue::from_str(&format!("SID={sid}; HttpOnly; SameSite=Strict; Path=/")) {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

async fn qbit_app<E: NjMuleEngine>(bridge: &ArrBridge<E>, name: &str, method: &Method) -> Response {
    match name {
        "version" => text_response(StatusCode::OK, QBIT_VERSION),
        "webapiVersion" => text_response(StatusCode::OK, QBIT_API_VERSION),
        "buildInfo" => json_response(&json!({
            "qt": "0.0.0",
            "libtorrent": "eD2K",
            "bitness": 64,
        })),
        "preferences" => {
            let incoming = bridge.engine.preferences().effective_incoming_dir(&bridge.engine.directories());
            json_response(&json!({
                "save_path": incoming.to_string_lossy(),
                "temp_path_enabled": false,
                "max_ratio_enabled": false,
                "max_ratio": -1,
                "max_seeding_time_enabled": false,
                "max_seeding_time": -1,
                "max_inactive_seeding_time_enabled": false,
                "max_inactive_seeding_time": -1,
                "max_ratio_act": 0,
                "queueing_enabled": false,
                "dht": true,
                "auto_tmm_enabled": false,
            }))
        }
        "setPreferences" => {
            if *method == Method::POST {
                text_response(StatusCode::OK, "")
            } else {
                text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed")
            }
        }
        _ => text_response(StatusCode::NOT_FOUND, ""),
    }
}

async fn qbit_transfer_info<E: NjMuleEngine>(bridge: &ArrBridge<E>) -> Response {
    let status = bridge.engine.status().await;
    let dl = status.as_ref().map_or(0, |s| s.download_bytes_per_second);
    let up = status.as_ref().map_or(0, |s| s.upload_bytes_per_second);
    let connected = status.as_ref().is_some_and(|s| s.server.is_some() || s.kad.as_ref().is_some_and(|k| k.connected));
    json_response(&json!({
        "dl_info_speed": dl,
        "up_info_speed": up,
        "connection_status": if connected { "connected" } else { "disconnected" },
    }))
}

async fn qbit_torrents<E: NjMuleEngine>(
    bridge: &ArrBridge<E>,
    name: &str,
    method: &Method,
    args: &HashMap<String, String>,
) -> Response {
    match name {
        "info" => qbit_torrents_info(bridge, args).await,
        "categories" => qbit_categories(bridge).await,
        "createCategory" => {
            if *method != Method::POST {
                return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
            }
            let title = args.get("category").map(|s| s.trim()).unwrap_or_default();
            if title.is_empty() {
                return text_response(StatusCode::BAD_REQUEST, "Invalid category name");
            }
            match ensure_category(&bridge.engine, title, false).await {
                Ok(Some(_)) => text_response(StatusCode::CONFLICT, "Category already exists"),
                Ok(None) => match ensure_category(&bridge.engine, title, true).await {
                    Ok(Some(_)) => text_response(StatusCode::OK, ""),
                    _ => text_response(StatusCode::CONFLICT, "Fails."),
                },
                Err(_) => text_response(StatusCode::CONFLICT, "Fails."),
            }
        }
        "add" => {
            if *method != Method::POST {
                return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
            }
            qbit_add(bridge, args).await
        }
        "properties" | "files" => qbit_properties_or_files(bridge, name, args).await,
        "delete" | "pause" | "stop" | "resume" | "start" | "setCategory" | "topPrio" | "bottomPrio"
        | "increasePrio" | "decreasePrio" | "setShareLimits" | "setForceStart" | "setSuperSeeding" | "addTags"
        | "removeTags" | "setAutoManagement" | "recheck" | "reannounce" | "setLocation" => {
            if *method != Method::POST {
                return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
            }
            qbit_mutate(bridge, name, args).await
        }
        _ => text_response(StatusCode::NOT_FOUND, ""),
    }
}

async fn qbit_torrents_info<E: NjMuleEngine>(bridge: &ArrBridge<E>, args: &HashMap<String, String>) -> Response {
    let downloads = bridge.engine.downloads().await;
    let categories = bridge.engine.categories().await;
    let default_incoming = bridge.engine.preferences().effective_incoming_dir(&bridge.engine.directories());
    let hashes_filter = args.get("hashes").map(|s| parse_hash_filter(s));
    let category_filter = args.get("category").map(String::as_str);
    let filter = args.get("filter").map(String::as_str).unwrap_or_default();

    let mut rows = Vec::new();
    for download in &downloads {
        if let Some(wanted) = &hashes_filter
            && !matches_hash_filter(&download.hash, wanted)
        {
            continue;
        }
        let cat_name = category_name(&categories, download.category);
        if let Some(wanted_cat) = category_filter
            && cat_name != wanted_cat
        {
            continue;
        }
        let complete = download.status == DownloadStatus::Complete;
        if (filter == "completed" && !complete) || (filter == "downloading" && complete) {
            continue;
        }
        rows.push(qbit_torrent_json(download, &categories, &default_incoming));
    }
    json_response(&Value::Array(rows))
}

async fn qbit_categories<E: NjMuleEngine>(bridge: &ArrBridge<E>) -> Response {
    let categories = bridge.engine.categories().await;
    let default_incoming = bridge.engine.preferences().effective_incoming_dir(&bridge.engine.directories());
    let mut map = serde_json::Map::new();
    for cat in categories {
        let save_path = cat.incoming.unwrap_or_else(|| default_incoming.clone());
        map.insert(
            cat.name.clone(),
            json!({
                "name": cat.name,
                "savePath": save_path.to_string_lossy(),
            }),
        );
    }
    json_response(&Value::Object(map))
}

async fn qbit_properties_or_files<E: NjMuleEngine>(
    bridge: &ArrBridge<E>,
    name: &str,
    args: &HashMap<String, String>,
) -> Response {
    let Some(raw_hash) = args.get("hash").map(String::as_str) else {
        return text_response(StatusCode::NOT_FOUND, "Not Found");
    };
    let Some(wanted) = arr_compat::hash_from_arr(raw_hash) else {
        return text_response(StatusCode::NOT_FOUND, "Not Found");
    };
    let downloads = bridge.engine.downloads().await;
    let Some(download) = downloads.iter().find(|d| d.hash == wanted) else {
        return text_response(StatusCode::NOT_FOUND, "Not Found");
    };
    if name == "files" {
        let progress = download_progress(download);
        return json_response(&json!([{
            "index": 0,
            "name": download.name,
            "size": download.size,
            "progress": progress,
            "priority": 1,
            "is_seed": download.status == DownloadStatus::Complete,
        }]));
    }
    let categories = bridge.engine.categories().await;
    let default_incoming = bridge.engine.preferences().effective_incoming_dir(&bridge.engine.directories());
    let row = qbit_torrent_json(download, &categories, &default_incoming);
    json_response(&json!({
        "save_path": row.get("save_path"),
        "total_size": row.get("size"),
        "seeding_time": 0,
        "share_ratio": 0,
        "addition_date": row.get("added_on"),
        "completion_date": row.get("completion_on"),
        "dl_speed": row.get("dlspeed"),
        "eta": row.get("eta"),
        "pieces_have": 0,
        "hash": row.get("hash"),
        "name": download.name,
    }))
}

async fn qbit_add<E: NjMuleEngine>(bridge: &ArrBridge<E>, args: &HashMap<String, String>) -> Response {
    let category = args.get("category").map(|s| s.trim()).unwrap_or_default();
    let category_id =
        if category.is_empty() { None } else { ensure_category(&bridge.engine, category, true).await.ok().flatten() };
    let paused = args.get("paused").is_some_and(|v| is_truthy(v)) || args.get("stopped").is_some_and(|v| is_truthy(v));
    let urls = args.get("urls").map(String::as_str).unwrap_or_default();

    let mut added = 0u32;
    let mut failed = 0u32;
    for line in urls.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some(reference) = arr_compat::parse_arr_link(line) else {
            failed = failed.saturating_add(1);
            continue;
        };
        let file_link = reference.to_file_link();
        match bridge.engine.add_download_in(file_link, category_id, Some(paused)).await {
            Ok(_) | Err(AddDownloadError::AlreadyShared(_)) => {
                added = added.saturating_add(1);
            }
            Err(AddDownloadError::Failed(_)) => {
                failed = failed.saturating_add(1);
            }
        }
    }
    if added == 0 && failed > 0 {
        return text_response(StatusCode::OK, "Fails.");
    }
    if added == 0 {
        return text_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Fails.");
    }
    text_response(StatusCode::OK, "Ok.")
}

async fn qbit_mutate<E: NjMuleEngine>(bridge: &ArrBridge<E>, name: &str, args: &HashMap<String, String>) -> Response {
    let filter = parse_hash_filter(args.get("hashes").map(String::as_str).unwrap_or_default());
    let downloads = bridge.engine.downloads().await;
    let targets: Vec<&DownloadInfo> = downloads.iter().filter(|d| matches_hash_filter(&d.hash, &filter)).collect();

    match name {
        "delete" => {
            for download in targets {
                if download.status == DownloadStatus::Complete {
                    let _ = bridge.engine.clear_completed_download(download.hash).await;
                } else {
                    let _ = bridge.engine.cancel_download(download.hash).await;
                }
            }
            text_response(StatusCode::OK, "")
        }
        "pause" | "stop" => {
            for download in targets {
                if download.status != DownloadStatus::Complete {
                    let _ = bridge.engine.pause_download(download.hash).await;
                }
            }
            text_response(StatusCode::OK, "")
        }
        "resume" | "start" => {
            for download in targets {
                if download.status != DownloadStatus::Complete {
                    let _ = bridge.engine.resume_download(download.hash).await;
                }
            }
            text_response(StatusCode::OK, "")
        }
        "setCategory" => {
            let title = args.get("category").map(|s| s.trim()).unwrap_or_default();
            let category_id = if title.is_empty() {
                0
            } else {
                match ensure_category(&bridge.engine, title, false).await {
                    Ok(Some(id)) => id,
                    _ => return text_response(StatusCode::CONFLICT, "Category does not exist"),
                }
            };
            for download in targets {
                let _ = bridge.engine.set_download_category(download.hash, category_id).await;
            }
            text_response(StatusCode::OK, "")
        }
        "topPrio" | "increasePrio" | "bottomPrio" | "decreasePrio" => {
            let priority =
                if matches!(name, "topPrio" | "increasePrio") { DownloadPriority::High } else { DownloadPriority::Low };
            for download in targets {
                if download.status != DownloadStatus::Complete {
                    let _ = bridge.engine.set_download_priority(download.hash, priority).await;
                }
            }
            text_response(StatusCode::OK, "")
        }
        // Accepted no-op endpoints for qBittorrent compatibility.
        _ => text_response(StatusCode::OK, ""),
    }
}

async fn handle_torznab<E: NjMuleEngine>(State(bridge): State<ArrBridge<E>>, request: Request) -> Response {
    if !bridge.is_enabled() {
        return text_response(StatusCode::NOT_FOUND, "Arr bridge is off.");
    }
    if request.method() != Method::GET {
        return text_response(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
    }
    let client = request.extensions().get::<Client>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |c| c.0);
    let headers = request.headers().clone();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let self_url = request.uri().path().to_owned();
    let args = parse_args(&query, &headers, &Bytes::new());

    let presented = args
        .get("apikey")
        .cloned()
        .filter(|k| !k.is_empty())
        .or_else(|| header_api_key(&headers))
        .unwrap_or_default();
    if !bridge.check_key(&presented, client) {
        return xml_response(
            "application/xml; charset=utf-8",
            arr_compat::torznab_error(100, "Incorrect user credentials"),
        );
    }

    let action = args.get("t").map(String::as_str).unwrap_or_default();
    if action == "caps" {
        return xml_response("application/xml; charset=utf-8", arr_compat::torznab_caps());
    }
    if !matches!(action, "search" | "tvsearch" | "movie" | "music" | "book") {
        return xml_response("application/xml; charset=utf-8", arr_compat::torznab_error(202, "No such function"));
    }

    let cats = arr_compat::parse_categories(args.get("cat").map(String::as_str).unwrap_or_default());
    let limit = args.get("limit").and_then(|v| v.parse::<usize>().ok()).filter(|&n| n > 0).map_or(100, |n| n.min(100));
    let offset = args.get("offset").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    if offset > 0 {
        return xml_response("application/rss+xml; charset=utf-8", arr_compat::torznab_feed(&[], &self_url));
    }

    let raw_q = args.get("q").map(|s| s.trim()).unwrap_or_default();
    let search_q = if action == "tvsearch" {
        arr_compat::tv_query(
            raw_q,
            args.get("season").map(String::as_str).unwrap_or_default(),
            args.get("ep").map(String::as_str).unwrap_or_default(),
        )
    } else {
        raw_q.to_owned()
    };

    if raw_q.is_empty() || search_q.is_empty() {
        let mut items = bridge.cached_feed(&cats, limit);
        if items.is_empty() {
            // Sonarr/Radarr indexer tests reject a completely empty RSS feed.
            items.push(TorznabItem {
                title: "njMule feed - no eD2K hits yet".to_owned(),
                hash_hex: "31d6cfe0d16ae931b73c59d7e0c089c0".to_owned(),
                file_name: "njMule feed - no eD2K hits yet".to_owned(),
                size: 1,
                category: cats.first().copied().unwrap_or(8000),
                seeders: 0,
                peers: 0,
                pub_date: rfc2822_now(),
            });
        }
        return xml_response("application/rss+xml; charset=utf-8", arr_compat::torznab_feed(&items, &self_url));
    }

    let items = run_torznab_search(&bridge, &search_q, &cats, limit).await;
    bridge.record_feed_items(&items);
    xml_response("application/rss+xml; charset=utf-8", arr_compat::torznab_feed(&items, &self_url))
}

async fn run_torznab_search<E: NjMuleEngine>(
    bridge: &ArrBridge<E>,
    query: &str,
    cats: &[u32],
    limit: usize,
) -> Vec<TorznabItem> {
    let expression = match arr_compat::search_type_filter(cats) {
        Some(kind) => format!("{query} @type={kind}"),
        None => query.to_owned(),
    };
    let mut events = bridge.engine.subscribe();
    let Ok(search_id) = bridge.engine.start_search(expression, None).await else {
        return Vec::new();
    };
    let wait_secs = bridge
        .engine
        .preferences()
        .arr_search_wait_seconds
        .clamp(arr_compat::MIN_SEARCH_WAIT_SECONDS, arr_compat::MAX_SEARCH_WAIT_SECONDS);
    let deadline = tokio::time::Instant::now()
        .checked_add(Duration::from_secs(u64::from(wait_secs)))
        .unwrap_or_else(tokio::time::Instant::now);

    let mut collected: HashMap<[u8; 16], SearchResult> = HashMap::new();
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.live.recv()).await {
            Ok(Ok(EngineEvent::SearchResults { search, results })) if search == search_id => {
                for result in results {
                    collected.insert(result.hash, result);
                }
            }
            Ok(Ok(EngineEvent::SearchEnded { search, .. })) if search == search_id => break,
            Ok(Ok(_)) | Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) | Err(_) => break,
        }
    }
    bridge.engine.stop_search(search_id).await;

    let pub_date = rfc2822_now();
    let mut items: Vec<TorznabItem> = collected
        .into_values()
        .filter(|res| res.size > 0 && arr_compat::name_matches_query(&res.name, query))
        .map(|res| TorznabItem {
            title: arr_compat::release_title(&res.name),
            hash_hex: data_encoding::HEXLOWER.encode(&res.hash),
            category: arr_compat::category_for_result(&res.name, cats),
            file_name: res.name,
            size: res.size,
            seeders: res.complete_sources.unwrap_or(0),
            peers: res.sources,
            pub_date: pub_date.clone(),
        })
        .collect();
    items.sort_by(|a, b| {
        b.seeders.cmp(&a.seeders).then_with(|| b.peers.cmp(&a.peers)).then_with(|| a.title.cmp(&b.title))
    });
    items.truncate(limit);
    items
}

async fn ensure_category<E: NjMuleEngine>(engine: &E, title: &str, create: bool) -> Result<Option<u32>, String> {
    let mut categories = engine.categories().await;
    if let Some(existing) = categories.iter().find(|c| c.name.eq_ignore_ascii_case(title)) {
        return Ok(Some(existing.id));
    }
    if !create {
        return Ok(None);
    }
    let next_id = categories.iter().map(|c| c.id).max().unwrap_or(0).saturating_add(1);
    let category = Category {
        id: next_id,
        name: title.to_owned(),
        incoming: None,
        comment: String::new(),
        color: 0,
        priority: DownloadPriority::Auto,
        patterns: String::new(),
        regex: false,
    }
    .validated()?;
    categories.push(category);
    engine.set_categories(categories).await?;
    Ok(Some(next_id))
}

fn category_name(categories: &[Category], id: u32) -> &str {
    if id == 0 {
        return "";
    }
    categories.iter().find(|c| c.id == id).map_or("", |c| c.name.as_str())
}

fn category_incoming(categories: &[Category], id: u32, default_incoming: &std::path::Path) -> PathBuf {
    categories
        .iter()
        .find(|c| c.id == id)
        .and_then(|c| c.incoming.clone())
        .unwrap_or_else(|| default_incoming.to_path_buf())
}

fn download_progress(download: &DownloadInfo) -> f64 {
    if download.status == DownloadStatus::Complete {
        return 1.0;
    }
    if download.size == 0 {
        return 0.0;
    }
    (download.completed as f64 / download.size as f64).clamp(0.0, 1.0)
}

fn qbit_torrent_json(download: &DownloadInfo, categories: &[Category], default_incoming: &std::path::Path) -> Value {
    let complete = download.status == DownloadStatus::Complete;
    let hash_hex = data_encoding::HEXLOWER.encode(&download.hash);
    let btih = arr_compat::btih_for_md4(&hash_hex);
    let save_dir = category_incoming(categories, download.category, default_incoming);
    let content_path = save_dir.join(&download.name);
    let done = if complete { download.size } else { download.completed.min(download.size) };
    let left = download.size.saturating_sub(done);
    let eta = if complete { 0 } else { left.checked_div(download.bytes_per_second).unwrap_or(QBIT_ETA_INFINITE) };
    let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());

    json!({
        "hash": btih,
        "infohash_v1": btih,
        "name": download.name,
        "size": download.size,
        "total_size": download.size,
        "progress": download_progress(download),
        "downloaded": done,
        "amount_left": left,
        "completed": done,
        "dlspeed": download.bytes_per_second,
        "upspeed": 0,
        "eta": eta,
        "state": arr_compat::qbit_state(download),
        "category": category_name(categories, download.category),
        "tags": "",
        "save_path": save_dir.to_string_lossy(),
        "content_path": content_path.to_string_lossy(),
        "download_path": "",
        "ratio": 0,
        "ratio_limit": if complete { 0 } else { -2 },
        "seeding_time": 0,
        "seeding_time_limit": -2,
        "inactive_seeding_time_limit": -2,
        "num_seeds": download.transferring,
        "num_complete": download.sources,
        "num_leechs": 0,
        "num_incomplete": 0,
        "priority": 0,
        "added_on": now_secs,
        "completion_on": if complete { i64::try_from(now_secs).unwrap_or(0) } else { -1 },
        "last_activity": now_secs,
        "auto_tmm": false,
        "force_start": false,
        "super_seeding": false,
        "magnet_uri": arr_compat::magnet_for(&hash_hex, &download.name, download.size),
    })
}

enum HashFilter {
    All,
    Set(Vec<[u8; 16]>),
}

fn parse_hash_filter(raw: &str) -> HashFilter {
    let mut hashes = Vec::new();
    for part in raw.split('|').map(str::trim).filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("all") {
            return HashFilter::All;
        }
        if let Some(hash) = arr_compat::hash_from_arr(part) {
            hashes.push(hash);
        }
    }
    HashFilter::Set(hashes)
}

fn matches_hash_filter(hash: &[u8; 16], filter: &HashFilter) -> bool {
    match filter {
        HashFilter::All => true,
        HashFilter::Set(list) => list.contains(hash),
    }
}

fn is_truthy(v: &str) -> bool {
    v.eq_ignore_ascii_case("true") || v == "1"
}

fn header_api_key(headers: &HeaderMap) -> Option<String> {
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

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    for raw in headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()) {
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim() == name
                && !v.trim().is_empty()
            {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}

fn parse_args(query: &str, headers: &HeaderMap, body: &Bytes) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        out.insert(k.into_owned(), v.into_owned());
    }
    if body.is_empty() {
        return out;
    }
    let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    if let Some(boundary) = multipart_boundary(content_type) {
        parse_multipart_text_fields(body, &boundary, &mut out);
    } else {
        for (k, v) in form_urlencoded::parse(body) {
            out.insert(k.into_owned(), v.into_owned());
        }
    }
    out
}

fn multipart_boundary(content_type: &str) -> Option<String> {
    if !content_type.to_ascii_lowercase().starts_with("multipart/form-data") {
        return None;
    }
    for param in content_type.split(';').skip(1) {
        let trimmed = param.trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim().eq_ignore_ascii_case("boundary")
        {
            let cleaned = v.trim().trim_matches('"');
            if !cleaned.is_empty() {
                return Some(cleaned.to_owned());
            }
        }
    }
    None
}

fn parse_multipart_text_fields(body: &[u8], boundary: &str, out: &mut HashMap<String, String>) {
    let text = String::from_utf8_lossy(body);
    let delimiter = format!("--{boundary}");
    for part in text.split(&delimiter).skip(1) {
        if part.starts_with("--") {
            break;
        }
        let part = part.strip_prefix("\r\n").or_else(|| part.strip_prefix('\n')).unwrap_or(part);
        let Some((head, payload)) = part.split_once("\r\n\r\n").or_else(|| part.split_once("\n\n")) else {
            continue;
        };
        let payload = payload.strip_suffix("\r\n").or_else(|| payload.strip_suffix('\n')).unwrap_or(payload);
        // Skip binary file uploads (e.g. .torrent files); only parse text form fields.
        if head.to_ascii_lowercase().contains("filename=") {
            continue;
        }
        if let Some(name) = extract_disposition_name(head) {
            out.insert(name, payload.to_owned());
        }
    }
}

fn extract_disposition_name(headers: &str) -> Option<String> {
    for line in headers.lines() {
        if !line.to_ascii_lowercase().starts_with("content-disposition:") {
            continue;
        }
        for param in line.split(';').skip(1) {
            let trimmed = param.trim();
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim().eq_ignore_ascii_case("name")
            {
                let name = v.trim().trim_matches('"');
                if !name.is_empty() {
                    return Some(name.to_owned());
                }
            }
        }
    }
    None
}

fn rfc2822_now() -> String {
    jiff::Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S +0000").to_string()
}

fn text_response(status: StatusCode, body: &str) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(axum::body::Body::from(body.to_owned()))
        .unwrap_or_else(|_| status.into_response())
}

fn json_response(value: &Value) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .body(axum::body::Body::from(value.to_string()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn xml_response(content_type: &'static str, body: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
