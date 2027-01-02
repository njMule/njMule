// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The remote-control API (`openapi.yaml`): the calls the front ends make, answered from the engine.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use axum::body::{Body as HttpBody, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use futures_util::stream;
use reqwest::Url;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};
use tokio::sync::{Semaphore, broadcast, watch};
use tower::ServiceExt;

use crate::api::category::Category;
use crate::api::download_info::{DownloadInfo, DownloadPriority, DownloadStatus};
use crate::api::ed2k_link::Ed2kLink;
use crate::api::engine_event::EngineEvent;
use crate::api::file_comment::FileComment;
use crate::api::file_history::FileHistory;
use crate::api::file_names;
use crate::api::friend::Friend;
use crate::api::import_options::ImportOptions;
use crate::api::list_source::{ListError, ListSource};
use crate::api::nj_mule_engine::{AddDownloadError, NjMuleEngine};
use crate::api::shared_directory::{self, SharedDirectory};
use crate::api::update_status::{Install, UpdateStatus};
use crate::api::upload_priority::UploadPriority;
use crate::api::{nj_mule_info, search_request};
use crate::config::bind_interface;
use crate::config::preferences::Preferences;
use crate::config::schedule::Schedule;
use crate::crypto::rsa_keys;
use crate::download::import_parts::{self, ImportProgress};
use crate::download::local_copy_scan;
use crate::ed3k::links::Ed3kFileLink;
use crate::engine::NotesError;
use crate::engine::ip_filter_lists;
use crate::engine::network::{ConnectError, MoreAnswer};
use crate::files::collection::{self, Collection, CollectionFile, SignatureStatus};
use crate::files::media_info::MediaCache;
use crate::files::similar_names::{self, Candidate, CandidateSource};
use crate::files::{archive_listing, archive_recovery};
use crate::remote::api_specification::{self, ApiSpecification};
use crate::remote::conversations::Conversations;
use crate::remote::desktop_integration::{Change as DesktopChange, DesktopError, DesktopIntegration};
use crate::remote::rate_history::{self, RateHistory};
use crate::remote::recent_log::RecentLog;
use crate::remote::search_collector::{Asked, SearchCollector};
use crate::remote::settings_file::{ChangeError, SettingsFile, WebChange};
use crate::remote::stream_tokens::{self, ParsedRange, StreamTokenStore};
use crate::remote::{api_json, api_reader, api_token, event_streams};
use crate::search::search_manager::{Scope, StartError};
use crate::security::path_sanitizer;
use crate::server::server_list::{Address, Priority};
use crate::upload::power_share::PowerShareFileMode;

// The searches started through the API, with the results the engine's events bring.
type Searches = Arc<Mutex<SearchCollector>>;
// The latest lines of the user's log.
type Log = Arc<Mutex<RecentLog>>;
// The chats with other clients.
type Chats = Arc<Mutex<Conversations>>;
// The rates of each second, which the API reads from the engine's status.
type Rates = Arc<Mutex<RateHistory>>;

/// What stops njMule when the API is asked to: the program around the engine gives it.
pub type Exit = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
struct Exiting(Option<Exit>);

/// Who calls: a guest, an admin, or the desktop app's window on njMule's computer; the server that hosts the API tells
/// it in each request's extensions, and a request that tells none is an admin's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    Guest,
    Admin,
    Local,
}

/// The client of a request, which the server that hosts the API tells in its extensions: the address it came from, or
/// the client a proxy it trusts names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Client(pub IpAddr);

/// Marker inserted by `web_ui` or `control_endpoint` when a request bypassed session/bearer auth solely because it
/// carries a `?token=` query parameter for a `/preview` stream route; the handler must verify the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamTokenOnly;

/// Owning scope for newly minted stream tokens (for example the web session ID so logout revokes them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamScope(pub String);

/// Whether a client that sent a wrong or no token may try again now; each call counts as a failed attempt.
pub type Guard = Arc<dyn Fn(IpAddr) -> bool + Send + Sync>;

/// The callers that send the API token kept in `config`, whom a host lets in through [`token_holders`].
#[derive(Clone)]
pub struct TokenHolders {
    pub config: PathBuf,
    pub guard: Guard,
}

// The web interface's settings, when the API's host has a web interface.
#[derive(Clone)]
struct WebInterface(Option<Arc<SettingsFile>>);

// The desktop app's system settings, when the desktop window runs on njMule's computer.
#[derive(Clone)]
struct Desktop(Option<Arc<dyn DesktopIntegration>>);

// How long between two samples of the rates.
const RATE_SAMPLE: Duration = Duration::from_secs(1);
// How long a call to check or download an update waits before answering 202.
const UPDATE_WAIT: Duration = Duration::from_secs(10);
// The span of the rates a front end gets when it asks for none.
const DEFAULT_RATE_SPAN: usize = 600;
const SECONDS_IN_A_MINUTE: usize = 60;

// What a guest of the web interface may read: the transfers, the searches made, the servers, Kad and the statistics;
// never the settings, the log, the chats, the shared files or the files' data.
const GUEST_READS: [&str; 22] = [
    "getApi",
    "getStatus",
    "getLimits",
    "getRates",
    "streamEvents",
    "listDownloads",
    "getDownload",
    "getDownloadParts",
    "getDownloadArchive",
    "findSimilarFiles",
    "getDownloadMediaInfo",
    "listPeerComments",
    "listSources",
    "listUploads",
    "listServers",
    "getKad",
    "listKadContacts",
    "listKadSearches",
    "getEd3kStatus",
    "listSearches",
    "getSearchResults",
    "listCategories",
];

// The events a guest follows, by the prefixes of their names.
const GUEST_EVENTS: [&str; 6] = ["started", "stopping", "server", "search", "download", "disk"];

/// The version of the API, which its paths carry.
pub const VERSION: u32 = 1;
/// Where the API is served.
pub const PREFIX: &str = "/api/v1";

/// Mounts the API router under [`PREFIX`], accepting both `/api/v1` and `/api/v1/` as the root path.
pub fn mount(calls: Router) -> Router {
    let root = calls.clone();
    Router::new()
        .route(
            &format!("{PREFIX}/"),
            axum::routing::any(move |mut request: Request| {
                let root = root.clone();
                async move {
                    let target = match request.uri().query() {
                        Some(query) => format!("/?{query}").parse().unwrap_or_else(|_| Uri::from_static("/")),
                        None => Uri::from_static("/"),
                    };
                    *request.uri_mut() = target;
                    match root.oneshot(request).await {
                        Ok(response) => response,
                        Err(never) => match never {},
                    }
                }
            }),
        )
        .nest(PREFIX, calls)
}

/// The calls, relative to the API's base path; `closing` says when the API closes, which ends the event streams, `web`
/// holds the web interface's settings when the host has one, and `desktop` holds the system's link and autostart
/// integration for the desktop window on this computer.
pub fn router<E: NjMuleEngine>(
    engine: E,
    exit: Option<Exit>,
    closing: watch::Receiver<bool>,
    web: Option<Arc<SettingsFile>>,
    desktop: Option<Arc<dyn DesktopIntegration>>,
) -> Router {
    router_with_tokens(engine, exit, closing, web, desktop, StreamTokenStore::new())
}

/// As [`router`], sharing `stream_tokens` with the hosting web server so logout can revoke a session's tokens.
pub fn router_with_tokens<E: NjMuleEngine>(
    engine: E,
    exit: Option<Exit>,
    closing: watch::Receiver<bool>,
    web: Option<Arc<SettingsFile>>,
    desktop: Option<Arc<dyn DesktopIntegration>>,
    stream_tokens: StreamTokenStore,
) -> Router {
    let searches = Searches::default();
    let log = Log::default();
    let chats = Chats::default();
    collect(&engine, Arc::clone(&searches), Arc::clone(&log), Arc::clone(&chats));
    let rates = Rates::default();
    sample_rates(&engine, Arc::clone(&rates));
    routes::<E>()
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "No such call") })
        .method_not_allowed_fallback(|| async { ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "No such method") })
        .layer(middleware::from_fn(follows_the_document))
        .layer(Extension(searches))
        .layer(Extension(log))
        .layer(Extension(chats))
        .layer(Extension(rates))
        .layer(Extension(Exiting(exit)))
        .layer(Extension(WebInterface(web)))
        .layer(Extension(Desktop(desktop)))
        .layer(Extension(stream_tokens))
        .layer(Extension(ImportJobs::new()))
        .layer(Extension(Arc::new(MediaCache::new())))
        .layer(Extension(Streams { open: Arc::new(Semaphore::new(event_streams::MAX_STREAMS)), closing }))
        .with_state(engine)
}

/// The operations of the shipped OpenAPI document that have no matching route or method on this router.
pub async fn unmatched_operations<E: NjMuleEngine>(engine: E) -> Vec<String> {
    let Ok(specification) = ApiSpecification::shipped() else {
        return vec!["specification failed to parse".to_owned()];
    };
    let probe = routes::<E>()
        .route_layer(middleware::from_fn(|_request: Request, _next: Next| async { StatusCode::OK }))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .method_not_allowed_fallback(|| async { StatusCode::METHOD_NOT_ALLOWED })
        .with_state(engine);
    let mut missing = Vec::new();
    for operation in specification.operations().values() {
        let concrete = concrete_path(&operation.path);
        let method = operation.method.to_ascii_uppercase();
        let Ok(request) = Request::builder().method(method.as_str()).uri(&concrete).body(axum::body::Body::empty())
        else {
            missing.push(format!("{} {method} {}", operation.id, operation.path));
            continue;
        };
        let status = probe.clone().oneshot(request).await.map_or(StatusCode::INTERNAL_SERVER_ERROR, |r| r.status());
        if status != StatusCode::OK {
            missing.push(format!("{} {method} {} ({status})", operation.id, operation.path));
        }
    }
    missing
}

fn concrete_path(template: &str) -> String {
    if template == "/" {
        return "/".to_owned();
    }
    template
        .split('/')
        .map(|segment| if segment.starts_with('{') && segment.ends_with('}') { "sample" } else { segment })
        .collect::<Vec<_>>()
        .join("/")
}

fn routes<E: NjMuleEngine>() -> Router<E> {
    Router::new()
        .route("/", get(api_info))
        .route("/rates", get(rates_of))
        .route("/log", get(recent_log))
        .route("/limits", get(limits::<E>).put(set_limits::<E>))
        .route("/preferences/defaults", get(|| async { Json(api_json::preferences(&Preferences::default())) }))
        .route("/folders", get(folders::<E>))
        .route("/folders/check", post(check_folder))
        .route("/folders/browse", get(browse_folders))
        .route("/categories", get(categories::<E>).put(set_categories::<E>))
        .route("/shutdown", post(shutdown))
        .route("/status", get(status::<E>))
        .route(
            "/setup",
            get(|State(engine): State<E>| async move { Json(json!({"pending": engine.setup_pending().await})) }),
        )
        .route("/setup/done", post(finish_setup::<E>))
        .route("/import/emule", get(emule_profile::<E>).post(import_emule::<E>))
        .route(
            "/import/emule/history",
            get(|State(engine): State<E>| async move { Json(api_json::emule_history(&engine.emule_history().await)) }),
        )
        .route("/preferences", get(preferences::<E>).patch(update_preferences::<E>))
        .route(
            "/preferences/passwords",
            get(|State(engine): State<E>| async move { Json(api_json::preference_passwords(&engine.preferences())) }),
        )
        .route("/schedule", get(schedule::<E>).put(set_schedule::<E>))
        .route("/ports/test", get(port_test::<E>).post(test_ports::<E>))
        .route("/notifications/test", post(test_notifications::<E>))
        .route("/ipfilter", post(update_ip_filter::<E>))
        .route("/ipfilter/lists", post(update_ip_filter_lists::<E>))
        .route(
            "/arr/wanted",
            get(|State(engine): State<E>| async move { Json(api_json::arr_wanted(&engine.arr_wanted())) }).post(
                |State(engine): State<E>| async move { Json(api_json::arr_wanted(&engine.refresh_arr_wanted().await)) },
            ),
        )
        .route("/interfaces", get(network_interfaces))
        .route("/update", get(|State(engine): State<E>| async move { Json(api_json::update(&engine.update_status())) }))
        .route("/update/check", post(check_for_update::<E>))
        .route("/update/skip", post(skip_update::<E>))
        .route("/update/download", post(download_update::<E>))
        .route("/update/install", post(install_update::<E>))
        .route("/events", get(events::<E>))
        .route(
            "/clients/known",
            get(|State(engine): State<E>| async move {
                Json(Value::Array(engine.known_clients().await.iter().map(api_json::known_client).collect()))
            }),
        )
        .route("/clients/{address}/hello", post(hello::<E>))
        .route("/clients/{address}/files", post(browse_client::<E>))
        .route("/searches", get(list_searches::<E>).post(start_search::<E>))
        .route("/searches/check", post(check_search))
        .route("/searches/spam", get(spam_marks::<E>))
        .route("/searches/saved", get(saved_searches::<E>).put(save_searches::<E>))
        .route("/searches/{id}", get(search_results::<E>).delete(stop_search::<E>))
        .route("/searches/{id}/more", post(more_results::<E>))
        .route("/searches/{id}/spam", post(mark_spam::<E>))
        .route("/searches/{id}/download", post(download_search_result::<E>))
        .route("/shared", get(shared_files::<E>))
        .route("/shared/{hash}/name", put(rename_shared_file::<E>))
        .route("/shared/{hash}/priority", put(set_upload_priority::<E>))
        .route("/shared/{hash}/powershare", put(set_power_share::<E>))
        .route("/shared/{hash}/preview-link", get(shared_preview_link::<E>))
        .route("/shared/{hash}/preview", get(stream_shared_preview::<E>))
        .route("/shared/{hash}/media", get(shared_media_info::<E>))
        .route(
            "/shared/directories",
            get(shared_directories::<E>).post(share_directory::<E>).delete(unshare_directory::<E>),
        )
        .route("/shared/files", get(shared_single_files::<E>).post(share_file::<E>).delete(unshare_file::<E>))
        .route("/downloads", get(downloads::<E>).post(add_downloads::<E>))
        .route("/downloads/completed", delete(clear_completed_downloads::<E>))
        .route("/downloads/completed/{hash}", delete(clear_completed_download::<E>))
        .route("/downloads/import-status", get(import_parts_status))
        .route("/downloads/import-cancel", post(cancel_import_parts))
        .route("/downloads/scan-local", post(scan_local_copies::<E>))
        .route("/downloads/{hash}/import-parts", post(import_download_parts::<E>))
        .route("/names/cleanup", post(clean_up_name::<E>))
        .route("/downloads/{hash}", get(download::<E>).delete(cancel_download::<E>))
        .route("/downloads/{hash}/pause", post(pause_download::<E>))
        .route("/downloads/{hash}/resume", post(resume_download::<E>))
        .route("/downloads/{hash}/stop", post(stop_download::<E>))
        .route("/downloads/{hash}/restore", post(restore_download::<E>))
        .route("/downloads/{hash}/parts", get(download_parts::<E>))
        .route("/downloads/{hash}/archive", get(download_archive::<E>))
        .route("/downloads/{hash}/archive/recover", post(recover_download_archive::<E>))
        .route("/downloads/{hash}/data", get(download_data::<E>))
        .route("/downloads/{hash}/comments", get(peer_comments::<E>))
        .route("/downloads/{hash}/preview", get(stream_download_preview::<E>).put(set_download_preview::<E>))
        .route("/downloads/{hash}/preview-link", get(download_preview_link::<E>))
        .route("/downloads/{hash}/media", get(download_media_info::<E>))
        .route("/downloads/{hash}/autoswap", put(set_download_auto_swap::<E>))
        .route("/downloads/{hash}/swap", post(swap_sources::<E>))
        .route("/downloads/{hash}/priority", put(set_download_priority::<E>))
        .route("/downloads/{hash}/category", put(set_download_category::<E>))
        .route("/downloads/{hash}/name", put(rename_download::<E>))
        .route("/downloads/{hash}/sources", post(add_download_source::<E>))
        .route("/downloads/{hash}/sources/swap", post(swap_source_to_download::<E>))
        .route("/sources", get(sources::<E>))
        .route("/uploads", get(uploads::<E>))
        .route("/bans", get(bans::<E>))
        .route("/bans/{address}", axum::routing::delete(unban::<E>))
        .route("/files/similar", get(similar_files::<E>))
        .route("/files/{hash}/notes", get(list_kad_notes::<E>).post(search_kad_notes::<E>))
        .route("/files/{hash}/comment", get(file_comment::<E>).put(set_file_comment::<E>))
        .route("/collections/inspect", post(inspect_collection))
        .route("/collections/create", post(create_collection::<E>))
        .route(
            "/friends",
            get(|State(engine): State<E>| async move {
                Json(Value::Array(engine.friends().await.iter().map(api_json::friend).collect()))
            })
            .post(add_friend::<E>),
        )
        .route(
            "/friends/slot",
            get(|State(engine): State<E>| async move { Json(api_json::friend_slot(engine.friend_slot().await)) })
                .put(set_friend_slot::<E>),
        )
        .route("/friends/{user_hash}", delete(remove_friend::<E>))
        .route(
            "/kad",
            get(|State(engine): State<E>| async move {
                Json(engine.kad().await.as_ref().map_or(Value::Null, api_json::kad))
            }),
        )
        .route(
            "/kad/contacts",
            get(|State(engine): State<E>| async move {
                Json(Value::Array(engine.kad_contacts().await.iter().map(api_json::kad_contact).collect()))
            }),
        )
        .route(
            "/kad/searches",
            get(|State(engine): State<E>| async move {
                Json(Value::Array(engine.kad_searches().await.iter().map(api_json::kad_search).collect()))
            }),
        )
        .route(
            "/kad/connect",
            post(|State(engine): State<E>| async move {
                engine.connect_kad().await;
                Json(api_json::ok())
            }),
        )
        .route(
            "/kad/disconnect",
            post(|State(engine): State<E>| async move {
                engine.disconnect_kad().await;
                Json(api_json::ok())
            }),
        )
        .route("/kad/recheck", post(recheck_kad::<E>))
        .route("/kad/bootstrap", post(bootstrap_kad::<E>))
        .route(
            "/ed3k",
            get(|State(engine): State<E>| async move { Json(api_json::ed3k_status(&engine.ed3k_status().await)) }),
        )
        .route("/ed3k/nodes", post(import_ed3k_nodes::<E>))
        .route("/ed3k/migrate-hash", post(migrate_ed3k_user_hash::<E>))
        .route("/kad/nodes", post(add_kad_contacts::<E>))
        .route("/servers", get(servers::<E>).post(add_server::<E>))
        .route("/servers/{address}", axum::routing::delete(remove_server::<E>))
        .route("/servers/{address}/priority", axum::routing::put(set_server_priority::<E>))
        .route("/servers/import", post(import_servers::<E>))
        .route("/servers/lists", get(server_lists::<E>).put(set_server_lists::<E>))
        .route("/servers/connect", post(connect_server::<E>))
        .route("/servers/disconnect", post(disconnect_server::<E>))
        .route("/servers/{address}/static", axum::routing::put(set_static_server::<E>))
        .route("/messages", post(send_message::<E>))
        .route("/conversations", get(conversations))
        .route("/conversations/{address}", axum::routing::delete(close_conversation))
        .route("/webui", get(web_settings).patch(change_web_settings))
        .route("/webui/token", get(api_token::<E>).post(renew_api_token::<E>))
        .route("/desktop", get(desktop_settings).patch(change_desktop_settings))
        .route(
            "/openapi.yaml",
            get(|| async {
                ([(header::CONTENT_TYPE, "application/yaml; charset=utf-8")], api_specification::DOCUMENT)
            }),
        )
}

// Reads the rates from the engine's status each second until the engine stops; a status that does not come leaves
// its second out.
fn sample_rates<E: NjMuleEngine>(engine: &E, rates: Rates) {
    let engine = engine.clone();
    let stopped = engine.stopped();
    tokio::spawn(async move {
        tokio::pin!(stopped);
        let mut ticks = tokio::time::interval(RATE_SAMPLE);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = &mut stopped => return,
                _ = ticks.tick() => {}
            }
            if let Ok(Some(status)) = tokio::time::timeout(RATE_SAMPLE, engine.status()).await {
                sampled(&rates).add(status.download_bytes_per_second, status.upload_bytes_per_second);
            }
        }
    });
}

fn sampled(rates: &Rates) -> MutexGuard<'_, RateHistory> {
    rates.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The rates of the last `span` seconds: each second's, or each minute's beyond an hour.
async fn rates_of(
    Extension(rates): Extension<Rates>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let span = match query.get("span") {
        None => DEFAULT_RATE_SPAN,
        Some(text) => text
            .parse()
            .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a number of seconds: {text}")))?,
    };
    let history = sampled(&rates);
    Ok(Json(if span > rate_history::SECONDS_KEPT {
        api_json::rates(60, &history.minutes(span.checked_div(SECONDS_IN_A_MINUTE).unwrap_or(0)))
    } else {
        api_json::rates(1, &history.seconds(span))
    }))
}

async fn limits<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(api_json::limits(&engine.preferences()))
}

/// Sets the speed limits given, in KiB/s, 0 for none; the others stay.
async fn set_limits<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let mut changes = BTreeMap::new();
    for (field, key) in [("uploadKiBps", "limits.uploadKiBps"), ("downloadKiBps", "limits.downloadKiBps")] {
        if body.get(field).is_some() {
            changes.insert(key.to_owned(), number(&body, field)?.to_string());
        }
    }
    let now = engine.update_preferences(&changes).map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::limits(&now)))
}

/// The folders downloads go to, the profile's own where the preferences name none.
async fn folders<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    let preferences = engine.preferences();
    let dirs = engine.directories();
    Json(json!({
        "incoming": preferences.effective_incoming_dir(&dirs).to_string_lossy(),
        "temp": preferences.effective_temp_dir(&dirs).to_string_lossy(),
    }))
}

/// What a path typed names on the engine's computer: `folder`, `file`, `missing` or `invalid`. A relative one is taken
/// from where njMule runs, as the preferences take it.
async fn check_folder(Body(body): Body) -> Result<Json<Value>, ApiError> {
    let typed = text(&body, "path")?.trim();
    let kind = if typed.contains('\0') {
        "invalid"
    } else {
        match std::path::absolute(if typed.is_empty() { "." } else { typed }) {
            Ok(path) if path.is_dir() => "folder",
            Ok(path) if path.exists() => "file",
            Ok(_) => "missing",
            Err(_) => "invalid",
        }
    };
    Ok(Json(json!({"kind": kind})))
}

const MAX_BROWSE_ENTRIES: usize = 2_000;
const MAX_BROWSE_RAW: usize = 20_000;

/// Subfolders (and optionally files when `files=true`) of `path` on the engine's computer, for choosing a folder or
/// files from a browser or remote window. With no `path` (or an empty one), lists the filesystem roots (drives on
/// Windows, `/` elsewhere).
async fn browse_folders(Query(query): Query<BTreeMap<String, String>>) -> Result<Json<Value>, ApiError> {
    let asked = query.get("path").map_or("", String::as_str).trim().to_owned();
    if asked.contains('\0') {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Invalid folder path."));
    }
    let include_files = query.get("include").is_some_and(|v| v == "files");
    tokio::task::spawn_blocking(move || list_subfolders(&asked, include_files))
        .await
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Cannot read folder."))?
        .map(Json)
}

fn list_subfolders(asked: &str, include_files: bool) -> Result<Value, ApiError> {
    #[cfg(windows)]
    if asked.is_empty() {
        let mut entries = Vec::new();
        for letter in 'A'..='Z' {
            let root = format!("{letter}:\\");
            if std::fs::metadata(&root).is_ok_and(|meta| meta.is_dir()) {
                entries.push(json!({ "name": root, "path": root, "kind": "folder" }));
            }
        }
        return Ok(json!({ "path": "", "parent": Value::Null, "entries": entries }));
    }

    let target = if asked.is_empty() {
        PathBuf::from("/")
    } else {
        std::path::absolute(asked).map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid path: {e}")))?
    };
    if !target.is_dir() {
        if target.exists() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Not a folder: {}", target.display())));
        }
        return Err(ApiError::new(StatusCode::NOT_FOUND, format!("Folder not found: {}", target.display())));
    }
    let read = std::fs::read_dir(&target).map_err(|e| {
        let status = if e.kind() == std::io::ErrorKind::PermissionDenied {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::BAD_REQUEST
        };
        ApiError::new(status, format!("Cannot read folder: {e}"))
    })?;
    let mut dirs: Vec<(String, String)> = Vec::new();
    let mut files: Vec<(String, String, u64)> = Vec::new();
    for entry in read.take(MAX_BROWSE_RAW).flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || (kind.is_symlink() && entry.path().is_dir()) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path().to_string_lossy().into_owned();
            dirs.push((name, path));
        } else if include_files && kind.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if crate::files::shared_files::is_skipped(&name) {
                continue;
            }
            if let Ok(meta) = entry.metadata()
                && meta.len() > 0
            {
                let path = entry.path().to_string_lossy().into_owned();
                files.push((name, path, meta.len()));
            }
        }
    }
    dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
    let mut entries: Vec<Value> = dirs
        .into_iter()
        .take(MAX_BROWSE_ENTRIES)
        .map(|(name, path)| json!({ "name": name, "path": path, "kind": "folder" }))
        .collect();
    if include_files && entries.len() < MAX_BROWSE_ENTRIES {
        let remaining = MAX_BROWSE_ENTRIES.saturating_sub(entries.len());
        entries.extend(
            files
                .into_iter()
                .take(remaining)
                .map(|(name, path, size)| json!({ "name": name, "path": path, "kind": "file", "size": size })),
        );
    }
    let parent = parent_of(&target);
    Ok(json!({
        "path": target.to_string_lossy(),
        "parent": parent,
        "entries": entries,
    }))
}

fn parent_of(dir: &std::path::Path) -> Option<String> {
    let parent = dir.parent().map(|p| p.to_string_lossy().into_owned());
    #[cfg(windows)]
    {
        parent.or_else(|| Some(String::new()))
    }
    #[cfg(not(windows))]
    {
        parent
    }
}

async fn shared_directories<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.shared_directories().await.iter().map(api_json::shared_directory).collect()))
}

/// Shares a folder of the engine's computer, with its subfolders unless `subdirectories` is false. One that may hold
/// personal or system files is shared only with `everything`.
async fn share_directory<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let dir = folder_of_this_computer(text(&body, "path")?)?;
    if SharedDirectory::is_sensitive(&dir) && !body.get("everything").and_then(Value::as_bool).unwrap_or(false) {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "This folder may hold personal or system files: share it with everything set to true.",
        ));
    }
    let subdirectories = body.get("subdirectories").and_then(Value::as_bool).unwrap_or(true);
    engine
        .share_directory(dir, subdirectories)
        .await
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::ok()))
}

/// Renames a shared file; others find it under the new name once it is published again.
async fn rename_shared_file<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let renamed = engine
        .rename_shared_file(hash, text(&body, "name")?.to_owned())
        .await
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    shared_known(renamed)
}

/// Sets the upload priority of a shared file: `very_low`, `low`, `normal`, `high`, `release` or `auto`.
async fn set_upload_priority<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let asked = text(&body, "priority")?;
    let priority = UploadPriority::of_name(asked.trim())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {asked}")))?;
    shared_known(engine.set_upload_priority(hash, priority).await)
}

/// Sets the per-file PowerShare mode of a shared file: `default`, `off`, `auto` or `on`.
async fn set_power_share<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let asked = text(&body, "mode")?;
    let mode = PowerShareFileMode::of_name(asked.trim())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {asked}")))?;
    shared_known(engine.set_power_share(hash, mode).await)
}

fn shared_known(known: bool) -> Result<Json<Value>, ApiError> {
    if known { Ok(Json(api_json::ok())) } else { Err(ApiError::new(StatusCode::NOT_FOUND, "Not found.")) }
}

/// Stops sharing a folder shared, given by its `path` as listed.
async fn unshare_directory<E: NjMuleEngine>(
    State(engine): State<E>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let path = query.get("path").ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Missing text: path"))?;
    let dir = engine
        .shared_directories()
        .await
        .into_iter()
        .map(|directory| directory.path)
        .find(|dir| dir.to_string_lossy() == path.as_str())
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Not found."))?;
    engine
        .unshare_directory(dir)
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::ok()))
}

async fn shared_single_files<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(
        engine
            .shared_single_files()
            .await
            .into_iter()
            .map(|path| Value::String(path.to_string_lossy().into_owned()))
            .collect(),
    ))
}

/// Shares an individual file of the engine's computer (or lifts a previous per-file exclusion).
async fn share_file<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let file = file_path_of_this_computer(text(&body, "path")?)?;
    engine.share_file(file).await.map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::ok()))
}

/// Stops sharing an individual file, or excludes a file inside a shared folder.
async fn unshare_file<E: NjMuleEngine>(
    State(engine): State<E>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let path = query.get("path").ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Missing text: path"))?;
    let file = file_path_of_this_computer(path)?;
    let changed = engine.unshare_file(file).await.map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    shared_known(changed)
}

fn file_path_of_this_computer(typed: &str) -> Result<PathBuf, ApiError> {
    let trimmed = typed.trim();
    let path = PathBuf::from(trimmed);
    if trimmed.is_empty() || typed.contains('\0') || !path.is_absolute() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Not a file path of this computer: {typed}")));
    }
    Ok(shared_directory::absolute(&path))
}

async fn categories<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.categories().await.iter().map(api_json::category).collect()))
}

/// Replaces the categories; answers them as they are kept.
async fn set_categories<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let Some(given) = body.as_array() else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Categories are a list"));
    };
    let mut all = Vec::with_capacity(given.len());
    for item in given {
        let priority = match item.get("priority") {
            None => DownloadPriority::Auto,
            Some(_) => {
                let asked = text(item, "priority")?;
                DownloadPriority::of_name(asked.trim())
                    .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {asked}")))?
            }
        };
        all.push(Category {
            id: number(item, "id")?,
            name: text(item, "name")?.to_owned(),
            incoming: item.get("incoming").and_then(Value::as_str).map(PathBuf::from),
            comment: item.get("comment").and_then(Value::as_str).unwrap_or_default().to_owned(),
            color: item.get("color").and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()).unwrap_or(0),
            priority,
            patterns: item.get("patterns").and_then(Value::as_str).unwrap_or_default().to_owned(),
            regex: item.get("regex").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    engine.set_categories(all).await.map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(Value::Array(engine.categories().await.iter().map(api_json::category).collect())))
}

async fn schedule<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(api_json::schedule(&engine.schedule().await, engine.active_rule().await.as_ref()))
}

/// Replaces the rules of the schedule; answers them with the one in force.
async fn set_schedule<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let Some(given) = body.get("rules").and_then(Value::as_array) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing list: rules"));
    };
    let rules = given
        .iter()
        .map(api_reader::rule)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    let now = engine.update_schedule(Schedule { rules }).await.map_err(|reason| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, format!("The engine cannot do it now: {reason}"))
    })?;
    Ok(Json(api_json::schedule(&now, engine.active_rule().await.as_ref())))
}

// Waits for each channel, as long as the network takes.
async fn test_notifications<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.test_notifications().await.iter().map(api_json::notification_result).collect()))
}

async fn port_test<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(engine.port_test().await.as_ref().map_or(Value::Null, api_json::port_test))
}

/// Starts a test of our ports, or follows the one running on them; answers it as it stands, without waiting for its
/// end.
async fn test_ports<E: NjMuleEngine>(State(engine): State<E>) -> Result<(StatusCode, Json<Value>), ApiError> {
    let test = engine
        .test_ports()
        .await
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "The engine is stopping."))?;
    Ok((StatusCode::ACCEPTED, Json(api_json::port_test(&test))))
}

/// Replaces the IP filter with the list at an address.
async fn update_ip_filter<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let url = web_address(text(&body, "url")?)?;
    let added = engine.update_ip_filter(url).await.map_err(cannot_now)?;
    Ok(Json(json!({ "added": added })))
}

/// Replaces the IP filter with the lists of the preferences, joined into one.
async fn update_ip_filter_lists<E: NjMuleEngine>(State(engine): State<E>) -> Result<Json<Value>, ApiError> {
    let lists = ip_filter_lists::addresses(&engine.preferences().ip_filter_lists)
        .iter()
        .map(|line| web_address(line))
        .collect::<Result<Vec<_>, _>>()?;
    if lists.is_empty() {
        return Err(ApiError::new(StatusCode::CONFLICT, "No IP filter list is set."));
    }
    let added = engine.update_ip_filter_lists(lists).await.map_err(cannot_now)?;
    Ok(Json(json!({ "added": added })))
}

fn web_address(text: &str) -> Result<String, ApiError> {
    let text = text.trim();
    let url =
        Url::parse(text).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("Not an address: {text}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Only http and https addresses are taken."));
    }
    Ok(text.to_owned())
}

#[allow(clippy::needless_pass_by_value)]
fn cannot_now(reason: String) -> ApiError {
    ApiError::new(StatusCode::SERVICE_UNAVAILABLE, format!("The engine cannot do it now: {reason}"))
}

/// Stops njMule, after the answer.
async fn shutdown(Extension(exiting): Extension<Exiting>) -> Result<Response, ApiError> {
    let Exiting(Some(exit)) = exiting else {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, "This njMule cannot be stopped from here."));
    };
    tracing::info!("Exiting as the remote-control API asked");
    exit();
    Ok((StatusCode::ACCEPTED, Json(api_json::ok())).into_response())
}

// Gathers the results of the searches and the user's log until the engine stops, those logged before first.
fn collect<E: NjMuleEngine>(engine: &E, searches: Searches, log: Log, chats: Chats) {
    let subscription = engine.subscribe();
    let stopped = engine.stopped();
    tokio::spawn(async move {
        for event in subscription.missed {
            gather(&searches, &log, &chats, event);
        }
        let mut events = subscription.live;
        tokio::pin!(stopped);
        loop {
            let event = tokio::select! {
                () = &mut stopped => return,
                event = events.recv() => event,
            };
            match event {
                Ok(event) => gather(&searches, &log, &chats, event),
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
    });
}

fn gather(searches: &Searches, log: &Log, chats: &Chats, event: EngineEvent) {
    let now = SystemTime::now();
    match event {
        EngineEvent::MessageReceived { address, user_hash, nick, text } => {
            chatting(chats).received(&address, user_hash, nick.as_deref(), &text, now);
        }
        EngineEvent::CaptchaRequested { address, user_hash, image } => {
            chatting(chats).captcha(&address, user_hash, &image);
        }
        EngineEvent::CaptchaAnswered { address, solved } => chatting(chats).answered(&address, solved, now),
        EngineEvent::MessageFailed { address, reason } => chatting(chats).failed(&address, &reason, now),
        EngineEvent::SearchResults { search, results } => collected(searches).add(search, results),
        EngineEvent::SearchEnded { search, .. } => collected(searches).ended(search),
        EngineEvent::Log(line) => log.lock().unwrap_or_else(PoisonError::into_inner).add(line),
        _ => {}
    }
}

/// The lines of the user's log numbered above `after`, oldest first.
async fn recent_log(
    Extension(log): Extension<Log>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let after = match query.get("after") {
        None => 0,
        Some(text) => {
            text.parse().map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a line number: {text}")))?
        }
    };
    let lines = log.lock().unwrap_or_else(PoisonError::into_inner).after(after);
    Ok(Json(Value::Array(lines.iter().map(api_json::log_entry).collect())))
}

/// Checks a call against the API's document before it is answered: the parameters of its path and query, and its
/// body. A path or method the document lacks is left to the router, which refuses it.
async fn follows_the_document(request: Request, next: Next) -> Result<Response, ApiError> {
    let specification = match ApiSpecification::shipped() {
        Ok(specification) => specification,
        Err(e) => return Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e)),
    };
    let segments: Vec<String> = request
        .uri()
        .path()
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| percent_encoding::percent_decode_str(segment).decode_utf8_lossy().into_owned())
        .collect();
    let Some(route) = specification.route(&segments) else {
        return Ok(next.run(request).await);
    };
    let Some(operation) = route.operation(request.method().as_str()) else {
        return Ok(next.run(request).await);
    };
    if request.extensions().get::<Caller>() == Some(&Caller::Guest) && !GUEST_READS.contains(&operation.id.as_str()) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "A guest can only look at the transfers, searches, servers, Kad and statistics.",
        ));
    }
    let query: HashMap<String, String> =
        form_urlencoded::parse(request.uri().query().unwrap_or_default().as_bytes()).into_owned().collect();
    operation
        .check_arguments(&route.values(&segments), &query)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    if !operation.takes_body() {
        return Ok(next.run(request).await);
    }
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, api_specification::MAX_BODY)
        .await
        .map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "The body is too large."))?;
    operation.check_body(&bytes).map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    Ok(next.run(Request::from_parts(parts, axum::body::Body::from(bytes))).await)
}

fn chatting(chats: &Chats) -> MutexGuard<'_, Conversations> {
    chats.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sends a chat message to the client at `to`, `host:port`; the line is kept once the engine took the message, and a
/// CAPTCHA it answers is then solved.
async fn send_message<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(chats): Extension<Chats>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let to = client_address(text(&body, "to")?).await?;
    let message = text(&body, "text")?.to_owned();
    engine.send_message(to, message.clone()).await;
    chatting(&chats).sent(&to.to_string(), &message, SystemTime::now());
    Ok(Json(api_json::ok()))
}

async fn conversations(Extension(chats): Extension<Chats>) -> Json<Value> {
    Json(Value::Array(chatting(&chats).all().iter().map(api_json::chat).collect()))
}

async fn close_conversation(
    Extension(chats): Extension<Chats>,
    Path(address): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if chatting(&chats).close(&address) {
        Ok(Json(api_json::ok()))
    } else {
        Err(ApiError::new(StatusCode::NOT_FOUND, "No such conversation"))
    }
}

fn collected(searches: &Searches) -> MutexGuard<'_, SearchCollector> {
    searches.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An error answer: its status and `{"error": message}`.
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(api_json::error(&self.message))).into_response()
    }
}

/// A JSON body; one that does not parse is malformed.
pub struct Body(pub Value);

impl<S: Send + Sync> FromRequest<S> for Body {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<Value>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(JsonRejection::JsonSyntaxError(e)) => Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!(
                    "Malformed JSON: {}",
                    std::error::Error::source(&e).map_or_else(|| e.body_text(), ToString::to_string)
                ),
            )),
            Err(rejection) => Err(ApiError::new(rejection.status(), rejection.body_text())),
        }
    }
}

// What only the desktop app's window on njMule's computer may do: a browser's session or a token sent from elsewhere
// must not open the web interface wider, or take the API token with it.
fn local_only(caller: Option<Extension<Caller>>) -> Result<(), ApiError> {
    if caller.map(|Extension(caller)| caller) == Some(Caller::Local) {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "Only the desktop app's window on njMule's computer can do this."))
    }
}

/// Lets a caller that sends the API token as a bearer token in as an admin. A wrong or missing token counts as a failed
/// attempt of its client, which the guard may stop for a while.
pub async fn token_holders(State(holders): State<TokenHolders>, mut request: Request, next: Next) -> Response {
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, credentials)| credentials.trim().to_owned());
    let token = match api_token::load(&holders.config) {
        Ok(token) => token,
        Err(e) => {
            tracing::warn!("Cannot read the API token: {e}");
            return ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "The API token cannot be read.").into_response();
        }
    };
    if let (Some(token), Some(given)) = (&token, &given)
        && api_token::matches(token, given)
    {
        request.extensions_mut().insert(Caller::Admin);
        return next.run(request).await;
    }
    let client = request.extensions().get::<Client>().map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |client| client.0);
    let refusal = if !(holders.guard)(client) {
        ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Too many attempts: wait a minute.")
    } else if given.is_some() {
        tracing::warn!("Wrong API token from {client}");
        ApiError::new(StatusCode::UNAUTHORIZED, "Wrong token.")
    } else {
        ApiError::new(StatusCode::UNAUTHORIZED, "Send the API token as a bearer token.")
    };
    let mut refused = refusal.into_response();
    refused.headers_mut().insert(header::WWW_AUTHENTICATE, header::HeaderValue::from_static("Bearer"));
    refused
}

fn web_interface(web: WebInterface) -> Result<Arc<SettingsFile>, ApiError> {
    web.0.ok_or_else(|| ApiError::new(StatusCode::NOT_IMPLEMENTED, "This njMule has no web interface."))
}

// With whether this caller may change them, so that a form offers the changes only where they are taken.
async fn web_settings(
    Extension(web): Extension<WebInterface>,
    caller: Option<Extension<Caller>>,
) -> Result<Json<Value>, ApiError> {
    let changeable = caller.map(|Extension(caller)| caller) == Some(Caller::Local);
    Ok(Json(api_json::web_interface(&web_interface(web)?.settings(), changeable)))
}

async fn change_web_settings(
    Extension(web): Extension<WebInterface>,
    caller: Option<Extension<Caller>>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    local_only(caller)?;
    let web = web_interface(web)?;
    let port = optional(&body, "port", number)?
        .map(|port| {
            u16::try_from(port).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a port: {port}")))
        })
        .transpose()?;
    let change = WebChange {
        enabled: optional(&body, "enabled", flag)?,
        port,
        lan: optional(&body, "lan", flag)?,
        hosts: optional(&body, "hosts", texts)?,
        proxies: optional(&body, "proxies", texts)?,
        api: optional(&body, "api", flag)?,
        password: optional(&body, "password", owned_text)?,
        guest_password: optional(&body, "guestPassword", owned_text)?,
    };
    // A new password takes its many rounds of hashing.
    let changed = tokio::task::spawn_blocking(move || web.change(change))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match changed {
        Ok(settings) => Ok(Json(api_json::web_interface(&settings, true))),
        Err(ChangeError::Invalid(reason)) => Err(ApiError::new(StatusCode::BAD_REQUEST, reason)),
        Err(ChangeError::Io(e)) => Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn api_token<E: NjMuleEngine>(
    State(engine): State<E>,
    caller: Option<Extension<Caller>>,
) -> Result<Json<Value>, ApiError> {
    local_only(caller)?;
    token_answer(api_token::load_or_create(&engine.directories().config))
}

async fn renew_api_token<E: NjMuleEngine>(
    State(engine): State<E>,
    caller: Option<Extension<Caller>>,
) -> Result<Json<Value>, ApiError> {
    local_only(caller)?;
    token_answer(api_token::renew(&engine.directories().config))
}

async fn desktop_settings(
    Extension(desktop): Extension<Desktop>,
    caller: Option<Extension<Caller>>,
) -> Result<Json<Value>, ApiError> {
    local_only(caller)?;
    let desktop = desktop_integration(desktop)?;
    let settings = tokio::task::spawn_blocking(move || desktop.settings())
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(api_json::desktop(&settings)))
}

async fn change_desktop_settings(
    Extension(desktop): Extension<Desktop>,
    caller: Option<Extension<Caller>>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    local_only(caller)?;
    let desktop = desktop_integration(desktop)?;
    let change =
        DesktopChange { links: optional(&body, "links", flag)?, autostart: optional(&body, "autostart", flag)? };
    let changed = tokio::task::spawn_blocking(move || desktop.change(change))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    match changed {
        Ok(settings) => Ok(Json(api_json::desktop(&settings))),
        Err(DesktopError::Unsupported(reason)) => Err(ApiError::new(StatusCode::BAD_REQUEST, reason)),
        Err(DesktopError::Io(e)) => Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

fn desktop_integration(desktop: Desktop) -> Result<Arc<dyn DesktopIntegration>, ApiError> {
    desktop
        .0
        .ok_or_else(|| ApiError::new(StatusCode::NOT_IMPLEMENTED, "Only the desktop app's window sets this."))
}

fn token_answer(token: std::io::Result<String>) -> Result<Json<Value>, ApiError> {
    token
        .map(|token| Json(json!({"token": token})))
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot keep the API token: {e}")))
}

// A value the body may leave out, read as `read` reads it when given.
fn optional<T>(
    body: &Value,
    name: &str,
    read: impl Fn(&Value, &str) -> Result<T, ApiError>,
) -> Result<Option<T>, ApiError> {
    body.get(name).map(|_| read(body, name)).transpose()
}

fn texts(body: &Value, name: &str) -> Result<Vec<String>, ApiError> {
    body.get(name)
        .and_then(Value::as_array)
        .and_then(|values| values.iter().map(|value| value.as_str().map(str::to_owned)).collect())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Missing texts: {name}")))
}

fn owned_text(body: &Value, name: &str) -> Result<String, ApiError> {
    text(body, name).map(str::to_owned)
}

fn text<'a>(body: &'a Value, name: &str) -> Result<&'a str, ApiError> {
    body.get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Missing text: {name}")))
}

fn flag(body: &Value, name: &str) -> Result<bool, ApiError> {
    body.get(name)
        .and_then(Value::as_bool)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Missing truth value: {name}")))
}

fn number(body: &Value, name: &str) -> Result<u32, ApiError> {
    body.get(name)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Missing number: {name}")))
}

fn optional_number(body: &Value, name: &str) -> Result<Option<u32>, ApiError> {
    match body.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("{name}: a whole number"))),
    }
}

/// Name and version of njMule and of the API, and the system it runs on, which a report of a problem needs: for those
/// who may change things only.
async fn api_info(caller: Option<Extension<Caller>>) -> Json<Value> {
    let mut info = serde_json::Map::new();
    info.insert("name".to_owned(), json!(nj_mule_info::NAME));
    info.insert("version".to_owned(), json!(nj_mule_info::version()));
    info.insert("api".to_owned(), json!(VERSION));
    if caller.map(|Extension(caller)| caller) != Some(Caller::Guest) {
        let system = sysinfo::System::name().unwrap_or_default();
        let version = sysinfo::System::os_version().unwrap_or_default();
        info.insert("system".to_owned(), json!({"name": system, "version": version, "arch": std::env::consts::ARCH}));
    }
    Json(Value::Object(info))
}

async fn status<E: NjMuleEngine>(State(engine): State<E>) -> Result<Json<Value>, ApiError> {
    let status = engine
        .status()
        .await
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "The engine is stopping."))?;
    let preferences = engine.preferences();
    let dirs = engine.directories();
    let incoming = preferences.effective_incoming_dir(&dirs);
    let temp = preferences.effective_temp_dir(&dirs);
    // Asked of the system off the engine's task: a network drive may take a moment.
    let (incoming_free, temp_free) =
        tokio::task::spawn_blocking(move || (fs4::available_space(&incoming).ok(), fs4::available_space(&temp).ok()))
            .await
            .unwrap_or_default();
    let reach = api_json::Reach { upnp: preferences.upnp, router_traversal: preferences.router_traversal() };
    Ok(Json(api_json::status(&status, incoming_free, temp_free, reach)))
}

async fn preferences<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(api_json::preferences(&engine.preferences()))
}

async fn update_preferences<E: NjMuleEngine>(
    State(engine): State<E>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let Value::Object(fields) = body else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Preferences are an object"));
    };
    let mut changes = BTreeMap::new();
    for (key, value) in fields {
        let Value::String(text) = value else {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("{key}: values are text")));
        };
        changes.insert(key, text);
    }
    let changed =
        engine.update_preferences(&changes).map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::preferences(&changed)))
}

/// What the event streams share: their places, and when the API closes.
#[derive(Clone)]
struct Streams {
    open: Arc<Semaphore>,
    closing: watch::Receiver<bool>,
}

/// Follows the engine's events; `types` takes the prefixes of the names wanted, separated by commas.
async fn events<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(streams): Extension<Streams>,
    caller: Option<Extension<Caller>>,
    Query(parameters): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut wanted: Vec<String> = parameters
        .iter()
        .filter(|(name, _)| name == "types")
        .flat_map(|(_, value)| value.split(','))
        .map(str::trim)
        .filter(|prefix| !prefix.is_empty())
        .map(str::to_owned)
        .collect();
    if caller.map(|Extension(caller)| caller) == Some(Caller::Guest) {
        guest_events(&mut wanted)?;
    }
    let permit = Arc::clone(&streams.open)
        .try_acquire_owned()
        .map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Too many event streams."))?;
    Ok(event_streams::stream(&engine, wanted, streams.closing, permit).into_response())
}

// All the guest's events when it asks for all, else those it asks for among them.
fn guest_events(wanted: &mut Vec<String>) -> Result<(), ApiError> {
    if wanted.is_empty() {
        wanted.extend(GUEST_EVENTS.map(str::to_owned));
        return Ok(());
    }
    wanted.retain(|prefix| GUEST_EVENTS.iter().any(|event| prefix.starts_with(event)));
    if wanted.is_empty() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "A guest cannot follow these events."));
    }
    Ok(())
}

async fn hello<E: NjMuleEngine>(State(engine): State<E>, Path(address): Path<String>) -> Result<Json<Value>, ApiError> {
    let target = client_address(&address).await?;
    let info = engine.hello(target).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(api_json::peer_info(&info)))
}

async fn browse_client<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(address): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let target = client_address(&address).await?;
    let files = engine.browse(target).await.map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(Value::Array(files.iter().filter_map(api_json::shared_by_client).collect())))
}

// A client's `host:port`, its name looked up.
async fn client_address(address: &str) -> Result<std::net::SocketAddr, ApiError> {
    tokio::net::lookup_host(address)
        .await
        .ok()
        .and_then(|mut found| found.next())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a client address: {address}")))
}

async fn servers<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.servers().await.iter().map(api_json::server).collect()))
}

/// The servers of a `server.met` sent in Base64 (`data`) or read from the engine's computer (`path`).
async fn import_servers<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let added = engine.add_servers(list_source(&body)?).await.map_err(list_failure)?;
    Ok(Json(json!({"added": added})))
}

async fn server_lists<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(json!({"addresses": engine.server_list_addresses().await}))
}

/// Replaces the addresses of the server lists; answers them as kept.
async fn set_server_lists<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let Some(given) = body.get("addresses").and_then(Value::as_array) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing list: addresses"));
    };
    let addresses = given
        .iter()
        .map(|address| web_address(address.as_str().unwrap_or_default()))
        .collect::<Result<Vec<_>, _>>()?;
    engine.set_server_list_addresses(addresses.clone()).await.map_err(cannot_now)?;
    Ok(Json(json!({"addresses": addresses})))
}

// A folder of the engine's computer, as typed, without its `.` and `..`.
fn folder_of_this_computer(typed: &str) -> Result<PathBuf, ApiError> {
    let dir = PathBuf::from(typed.trim());
    if typed.contains('\0') || !dir.is_absolute() || !dir.is_dir() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Not a folder of this computer: {typed}")));
    }
    Ok(shared_directory::absolute(&dir))
}

/// Imports the eMule profile of a configuration folder, or only reads it in a dry run, the default, which changes
/// nothing.
async fn import_emule<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let folder = folder_of_this_computer(text(&body, "path")?)?;
    let option = |name: &str, default: bool| body.get(name).and_then(Value::as_bool).unwrap_or(default);
    let options = ImportOptions {
        dry_run: option("dryRun", true),
        identity: option("identity", false),
        downloads: option("downloads", false),
    };
    let report = engine
        .import_from_emule(folder, options)
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::import_report(&report)))
}

/// The configuration folder of the eMule of the engine's computer, when one is found.
async fn emule_profile<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(engine.emule_profile().await.map_or_else(|| json!({}), |path| json!({"path": path})))
}

async fn finish_setup<E: NjMuleEngine>(State(engine): State<E>) -> Result<Json<Value>, ApiError> {
    engine.finish_setup().await.map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::ok()))
}

async fn recheck_kad<E: NjMuleEngine>(State(engine): State<E>) -> Result<Json<Value>, ApiError> {
    if engine.recheck_kad().await {
        Ok(Json(api_json::ok()))
    } else {
        Err(ApiError::new(StatusCode::CONFLICT, "Kad is not running."))
    }
}

/// Joins Kad through the node at `address`, an IPv4 address or a name with its UDP port.
async fn bootstrap_kad<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let Some(text) = body.get("address").and_then(Value::as_str) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Give the node's address."));
    };
    let invalid = || ApiError::new(StatusCode::BAD_REQUEST, format!("Not a node's address: {text}"));
    let node = tokio::net::lookup_host(text)
        .await
        .map_err(|_| invalid())?
        .find_map(|address| match address {
            std::net::SocketAddr::V4(v4) if v4.port() != 0 => Some(v4),
            _ => None,
        })
        .ok_or_else(invalid)?;
    engine.bootstrap_kad(node).await.map_err(cannot_now)?;
    Ok(Json(api_json::ok()))
}

async fn uploads<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.uploads().await.iter().map(api_json::upload).collect()))
}

async fn bans<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.bans().await.iter().map(api_json::ban).collect()))
}

/// Lifts the ban on an IPv4 address.
async fn unban<E: NjMuleEngine>(State(engine): State<E>, Path(address): Path<String>) -> Result<Json<Value>, ApiError> {
    match engine.unban(address).await {
        Ok(true) => Ok(Json(api_json::ok())),
        Ok(false) => Err(ApiError::new(StatusCode::NOT_FOUND, "No such ban")),
        Err(reason) => Err(ApiError::new(StatusCode::BAD_REQUEST, reason)),
    }
}

/// The contacts of a `nodes.dat` sent in Base64 (`data`) or read from the engine's computer (`path`).
async fn add_kad_contacts<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let added = engine.add_kad_contacts(list_source(&body)?).await.map_err(list_failure)?;
    Ok(Json(json!({"added": added})))
}

// A list from the web (`url`), sent in Base64 (`data`) or read from the engine's computer (`path`).
fn list_source(body: &Value) -> Result<ListSource, ApiError> {
    if let Some(url) = body.get("url").and_then(Value::as_str) {
        Ok(ListSource::Web(web_address(url)?))
    } else if let Some(data) = body.get("data").and_then(Value::as_str) {
        // Padding is accepted, not required.
        data_encoding::BASE64_NOPAD
            .decode(data.trim().trim_end_matches('=').as_bytes())
            .map(ListSource::Data)
            .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "The data is not Base64."))
    } else if let Some(path) = body.get("path").and_then(Value::as_str) {
        let file = PathBuf::from(path);
        if !file.is_file() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("No file at {path}")));
        }
        Ok(ListSource::File(file))
    } else {
        Err(ApiError::new(StatusCode::BAD_REQUEST, "Give the list as an address, as data or as a path."))
    }
}

#[allow(clippy::needless_pass_by_value)]
fn list_failure(error: ListError) -> ApiError {
    match error {
        ListError::NotAList(reason) => ApiError::new(StatusCode::BAD_REQUEST, reason),
        ListError::Failed(reason) => cannot_now(reason),
    }
}

async fn connect_server<E: NjMuleEngine>(
    State(engine): State<E>,
    body: Option<Json<Value>>,
) -> Result<Json<Value>, ApiError> {
    let address = match body.as_ref().and_then(|Json(body)| body.get("address")) {
        Some(Value::String(text)) => Some(server_address(text)?),
        Some(_) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "The address is text.")),
        None => None,
    };
    engine.connect_server(address).await.map_err(|e| match e {
        ConnectError::Refused(reason) => ApiError::new(StatusCode::BAD_REQUEST, reason),
        ConnectError::NoServer => ApiError::new(StatusCode::CONFLICT, "No known server: add a server.met or give one."),
    })?;
    Ok(Json(api_json::ok()))
}

async fn disconnect_server<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    engine.disconnect_server().await;
    Json(api_json::ok())
}

async fn set_static_server<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(address): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let address = server_address(&address)?;
    let Some(wanted) = body.get("static").and_then(Value::as_bool) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing truth value: static"));
    };
    if engine.set_static_server(address, wanted).await {
        Ok(Json(api_json::ok()))
    } else {
        Err(ApiError::new(StatusCode::NOT_FOUND, "No such server"))
    }
}

/// Adds a server by its address; 409 when it is known already.
async fn add_server<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Response, ApiError> {
    let address = server_address(text(&body, "address")?)?;
    if !engine.add_server(address).await {
        return Err(ApiError::new(StatusCode::CONFLICT, "That server is known already."));
    }
    Ok((StatusCode::CREATED, Json(api_json::ok())).into_response())
}

async fn remove_server<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(address): Path<String>,
) -> Result<Json<Value>, ApiError> {
    known_server(engine.remove_server(server_address(&address)?).await)
}

/// Sets the priority a server is tried with: `low`, `normal` or `high`.
async fn set_server_priority<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(address): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let address = server_address(&address)?;
    let asked = text(&body, "priority")?;
    let priority = [Priority::Low, Priority::Normal, Priority::High]
        .into_iter()
        .find(|priority| priority.name().eq_ignore_ascii_case(asked.trim()))
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {asked}")))?;
    known_server(engine.set_server_priority(address, priority).await)
}

fn known_server(known: bool) -> Result<Json<Value>, ApiError> {
    if known { Ok(Json(api_json::ok())) } else { Err(ApiError::new(StatusCode::NOT_FOUND, "No such server")) }
}

fn server_address(text: &str) -> Result<Address, ApiError> {
    Address::parse(text).ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a server address: {text}")))
}

/// Starts a search: `query`, and `scope` (`server` by default, `global`, `kad` or `automatic`).
async fn start_search<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Body(body): Body,
) -> Result<Response, ApiError> {
    let Some(query) = body.get("query").and_then(Value::as_str) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing text: query"));
    };
    let asked = body.get("scope").and_then(Value::as_str).unwrap_or("server");
    let scope = if asked.eq_ignore_ascii_case("automatic") {
        automatic_scope(&engine).await?
    } else {
        Some(
            Scope::parse(asked)
                .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a search scope: {asked}")))?,
        )
    };
    let expression = query.trim().to_owned();
    let started = engine.start_search(expression.clone(), scope).await.map_err(|e| match e {
        StartError::Syntax(error) => ApiError::new(StatusCode::BAD_REQUEST, error.to_string()),
        StartError::NotForKad(reason) => ApiError::new(StatusCode::BAD_REQUEST, reason),
        StartError::Unavailable(reason) => ApiError::new(StatusCode::CONFLICT, reason),
    })?;
    collected(&searches).started(started, Asked { expression, scope: asked.to_ascii_lowercase() });
    Ok((StatusCode::CREATED, Json(json!({"id": started}))).into_response())
}

// As the desktop app picks it: the network connected, Kad with both unless the server is a static or a big one. None
// while only `ed3k` runs, which the engine then searches alone.
async fn automatic_scope<E: NjMuleEngine>(engine: &E) -> Result<Option<Scope>, ApiError> {
    let status = engine
        .status()
        .await
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "The engine is stopping."))?;
    let kad_connected = status.kad.as_ref().is_some_and(|kad| kad.connected);
    let known = engine.servers().await.len();
    let scope = search_request::automatic(status.server.is_some(), kad_connected, status.server.as_ref(), known);
    if scope.is_none() && !status.ed3k {
        return Err(ApiError::new(StatusCode::CONFLICT, "Not connected to a server or to Kad."));
    }
    Ok(scope)
}

/// Tells whether a search would take an expression, before it starts.
async fn check_search(Body(body): Body) -> Result<Json<Value>, ApiError> {
    search_request::check_expression(text(&body, "query")?.trim())
        .map_err(|error| ApiError::new(StatusCode::BAD_REQUEST, error.to_string()))?;
    Ok(Json(api_json::ok()))
}

async fn list_searches<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
) -> Json<Value> {
    let listed = collected(&searches).searches();
    let mut answer = Vec::with_capacity(listed.len());
    for search in listed {
        // Those the server holds more results of wait for them to be asked, as in the search's results.
        let running = search.running && !engine.has_more_results(search.id).await;
        answer.push(json!({
            "id": search.id,
            "query": search.asked.expression,
            "scope": search.asked.scope,
            "running": running,
            "results": search.results,
        }));
    }
    Json(Value::Array(answer))
}

/// The results of a search, those with the most sources first and spam last.
async fn search_results<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = search_id(&id)?;
    let found = collected(&searches).results(id).ok_or_else(no_search)?;
    // Rated now, as the files marked since they came make them.
    let mut rated = engine.rate_spam(found).await;
    rated.sort_by_key(|result| (result.is_spam(), Reverse(result.sources)));
    let more = engine.has_more_results(id).await;
    // A search the server holds more results of waits for them to be asked: nothing comes until then.
    let running = collected(&searches).running(id) && !more;
    let known = Known::now(&engine).await;
    let assessments = engine.assess_search_results(rated.clone()).await;
    let results: Vec<Value> = rated
        .iter()
        .enumerate()
        .map(|(i, result)| {
            if let Some((assessment, seen_before)) = assessments.get(i) {
                api_json::found_assessed(result, known.of(&result.hash), assessment, *seen_before)
            } else {
                api_json::found(result, known.of(&result.hash))
            }
        })
        .collect();
    Ok(Json(json!({"id": id, "running": running, "more": more, "results": results})))
}

// What we know of files: downloading, shared, or downloaded or cancelled before; the first that holds wins.
struct Known {
    downloading: HashSet<[u8; 16]>,
    shared: HashSet<[u8; 16]>,
    history: FileHistory,
}

impl Known {
    async fn now<E: NjMuleEngine>(engine: &E) -> Self {
        let downloading = engine
            .downloads()
            .await
            .iter()
            .filter(|download| download.status != DownloadStatus::Complete)
            .map(|download| download.hash)
            .collect();
        let shared = engine.shared_files().await.iter().map(|file| file.hash).collect();
        Self { downloading, shared, history: engine.file_history().await }
    }

    fn of(&self, file: &[u8; 16]) -> Option<&'static str> {
        if self.downloading.contains(file) {
            Some("downloading")
        } else if self.shared.contains(file) {
            Some("shared")
        } else if self.history.downloaded(file) {
            Some("downloaded")
        } else if self.history.cancelled(file) {
            Some("cancelled")
        } else {
            None
        }
    }
}

/// Stops a search and forgets its results.
async fn stop_search<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = known_search(&searches, &id)?;
    engine.stop_search(id).await;
    collected(&searches).forget(id);
    Ok(Json(api_json::ok()))
}

async fn download_search_result<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Path(id): Path<String>,
    Body(body): Body,
) -> Result<Response, ApiError> {
    let id = known_search(&searches, &id)?;
    let hash = result_hash(text(&body, "hash")?)?;
    let category = optional_number(&body, "category")?;
    let result = collected(&searches).result(id, &hash).ok_or_else(gone)?;
    let link = result.link().map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    let info = engine.add_download_in(link, category, None).await.map_err(|err| match err {
        AddDownloadError::AlreadyShared(name) => ApiError::new(StatusCode::CONFLICT, format!("Already shared: {name}")),
        AddDownloadError::Failed(reason) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason),
    })?;
    Ok((StatusCode::CREATED, Json(api_json::download(&info, false))).into_response())
}

/// Marks results as spam, or as not spam with `"spam": false`.
async fn mark_spam<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Path(id): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let id = known_search(&searches, &id)?;
    let Some(hashes) = body.get("hashes").and_then(Value::as_array) else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing list: hashes"));
    };
    let mut marked = Vec::with_capacity(hashes.len());
    for hash in hashes {
        let hash = result_hash(hash.as_str().unwrap_or_default())?;
        marked.push(collected(&searches).result(id, &hash).ok_or_else(gone)?);
    }
    let is_spam = body.get("spam").and_then(Value::as_bool).unwrap_or(true);
    engine.mark_spam(marked, is_spam).await;
    Ok(Json(api_json::ok()))
}

/// The search tabs left open at the last exit, when the preferences keep them.
async fn saved_searches<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.saved_searches().await.iter().map(api_json::saved_search).collect()))
}

/// Keeps these searches for the next start, in place of those kept before.
async fn save_searches<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let Some(given) = body.as_array() else {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Saved searches are a list"));
    };
    let searches = given
        .iter()
        .map(api_reader::saved_search)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    engine
        .save_searches(searches)
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::ok()))
}

async fn spam_marks<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(api_json::spam_marks(&engine.spam_marks().await))
}

// A search started here; any other is not found.
fn known_search(searches: &Searches, id: &str) -> Result<u64, ApiError> {
    let id = search_id(id)?;
    collected(searches).results(id).map(|_| id).ok_or_else(no_search)
}

fn search_id(text: &str) -> Result<u64, ApiError> {
    text.parse().map_err(|_| no_search())
}

fn no_search() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "No such search")
}

fn gone() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "That result is gone: search again.")
}

// The hash of a result in a body: 32 hex digits.
fn result_hash(text: &str) -> Result<[u8; 16], ApiError> {
    data_encoding::HEXUPPER_PERMISSIVE
        .decode(text.as_bytes())
        .ok()
        .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a file hash: {text}")))
}

async fn more_results<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(searches): Extension<Searches>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let id = known_search(&searches, &id)?;
    match engine.more_results(id).await {
        MoreAnswer::Asked => {
            collected(&searches).resumed(id);
            Ok(Json(api_json::ok()))
        }
        MoreAnswer::Refused => Err(ApiError::new(StatusCode::CONFLICT, "That search cannot get more results.")),
        MoreAnswer::Unknown => Err(ApiError::new(StatusCode::NOT_FOUND, "No such search")),
    }
}

async fn shared_files<E: NjMuleEngine>(State(engine): State<E>) -> impl IntoResponse {
    let files = engine.shared_files().await;
    let body: Vec<api_json::SharedFileJson<'_>> = files.iter().map(api_json::shared_file_json).collect();
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        serde_json::to_vec(&body).unwrap_or_else(|_| b"[]".to_vec()),
    )
}

/// Adds the downloads of `links` (one link or a list), in `category` and paused when asked.
async fn add_downloads<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Response, ApiError> {
    let texts: Vec<&str> = match body.get("links") {
        Some(Value::Array(links)) => links.iter().map(|link| link.as_str().unwrap_or_default()).collect(),
        Some(Value::String(link)) => vec![link.as_str()],
        _ => return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing links")),
    };
    let mut links = Vec::with_capacity(texts.len());
    for text in texts {
        if let Some(link) = Ed3kFileLink::parse(text) {
            links.push(engine.ed3k_resolve(link).await.map_err(|reason| ApiError::new(StatusCode::CONFLICT, reason))?);
            continue;
        }
        match Ed2kLink::try_parse(text.trim()) {
            Some(Ed2kLink::File(link)) => links.push(link),
            _ => return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Not an eD2K or ed3k file link: {text}"))),
        }
    }
    let category = optional_number(&body, "category")?;
    let paused = match body.get("paused") {
        Some(Value::Bool(paused)) => Some(*paused),
        None | Some(Value::Null) => None,
        Some(_) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "paused: a truth value")),
    };
    let mut added = Vec::with_capacity(links.len());
    for link in links {
        match engine.add_download_in(link, category, paused).await {
            Ok(info) => added.push(api_json::download(&info, false)),
            Err(AddDownloadError::AlreadyShared(_)) => {}
            Err(AddDownloadError::Failed(reason)) => {
                return Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason));
            }
        }
    }
    Ok((StatusCode::CREATED, Json(Value::Array(added))).into_response())
}

/// The downloads; with `include=parts` each comes with the map of its parts.
async fn downloads<E: NjMuleEngine>(
    State(engine): State<E>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Json<Value> {
    let with_parts = query.get("include").is_some_and(|include| include == "parts");
    let list = engine.downloads().await;
    let assessments = engine.assess_downloads(list.clone()).await;
    Json(Value::Array(
        list.iter()
            .enumerate()
            .map(|(i, info)| {
                if let Some((assessment, verdict)) = assessments.get(i) {
                    api_json::download_assessed(info, with_parts, assessment, *verdict)
                } else {
                    api_json::download(info, with_parts)
                }
            })
            .collect(),
    ))
}

async fn sources<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(Value::Array(engine.sources().await.iter().map(api_json::source).collect()))
}

async fn pause_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let info = engine.pause_download(file_hash(&hash)?).await.ok_or_else(no_download)?;
    Ok(Json(api_json::download(&info, false)))
}

async fn resume_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let info = engine.resume_download(file_hash(&hash)?).await.ok_or_else(no_download)?;
    Ok(Json(api_json::download(&info, false)))
}

async fn cancel_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if engine.cancel_download(file_hash(&hash)?).await { Ok(Json(api_json::ok())) } else { Err(no_download()) }
}

async fn download<E: NjMuleEngine>(State(engine): State<E>, Path(hash): Path<String>) -> Result<Json<Value>, ApiError> {
    let info = known_download(&engine, file_hash(&hash)?).await?;
    let assessments = engine.assess_downloads(vec![info.clone()]).await;
    let json_val = match assessments.first() {
        Some((assessment, verdict)) => api_json::download_assessed(&info, false, assessment, *verdict),
        None => api_json::download(&info, false),
    };
    Ok(Json(json_val))
}

async fn download_parts<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let info = known_download(&engine, file_hash(&hash)?).await?;
    Ok(Json(api_json::download_parts(&info)))
}

/// Lists the entries inside a downloaded or partial archive without modifying the `.part` file.
async fn download_archive<E: NjMuleEngine>(
    State(engine): State<E>,
    caller: Option<Extension<Caller>>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let parsed = file_hash(&hash)?;
    let info = known_download(&engine, parsed).await?;
    let target = engine
        .preview_target(parsed, false)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Download data is not available yet."))?;
    let missing = if target.complete { Vec::new() } else { info.parts.missing.clone() };
    let path = target.path;
    let name = target.name;
    let size = target.size;
    let listing = tokio::task::spawn_blocking(move || archive_listing::inspect_archive(&path, &name, size, &missing))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Archive inspection failed: {e}")))?
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot inspect archive: {e}")))?;
    // With download seeking on, what the listing waits for is downloaded first, as what a preview waits for; never for a
    // guest, who only looks.
    if let Some(&(start, end)) = listing.needs.first()
        && caller.map(|Extension(caller)| caller) != Some(Caller::Guest)
    {
        engine.seek_download(parsed, start, end.saturating_sub(1)).await;
    }
    Ok(Json(api_json::archive_listing(&listing)))
}

/// Non-destructively recovers intact entries of a partial or complete archive to `<stem>-rec.<ext>`.
async fn recover_download_archive<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let parsed = file_hash(&hash)?;
    let info = known_download(&engine, parsed).await?;
    let target = engine
        .preview_target(parsed, false)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Download data is not available yet."))?;
    let missing = if target.complete { Vec::new() } else { info.parts.missing.clone() };
    let path = target.path;
    let name = target.name;
    let size = target.size;
    let target_dir = engine.directories().downloads.clone();
    let report = tokio::task::spawn_blocking(move || {
        archive_recovery::recover_archive(&path, &target_dir, &name, size, &missing)
    })
    .await
    .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Archive recovery task failed: {e}")))?
    .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::archive_recovery(&report)))
}

/// Extracts cached container/codec/tag metadata for a download (null when not a media container).
async fn download_media_info<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Extension(cache): Extension<Arc<MediaCache>>,
) -> Result<Json<Value>, ApiError> {
    inspect_media_target(&engine, &hash, false, cache).await
}

/// Extracts cached container/codec/tag metadata for a shared file (null when not a media container).
async fn shared_media_info<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Extension(cache): Extension<Arc<MediaCache>>,
) -> Result<Json<Value>, ApiError> {
    inspect_media_target(&engine, &hash, true, cache).await
}

async fn inspect_media_target<E: NjMuleEngine>(
    engine: &E,
    raw_hash: &str,
    shared: bool,
    cache: Arc<MediaCache>,
) -> Result<Json<Value>, ApiError> {
    let parsed = file_hash(raw_hash)?;
    let target = engine
        .preview_target(parsed, shared)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Unknown file."))?;
    let path = target.path;
    let info = tokio::task::spawn_blocking(move || cache.inspect(&path))
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Media inspection failed: {e}")))?
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot read media file: {e}")))?;
    Ok(Json(api_json::media_info(info.as_ref())))
}

// A download as it is now; an unknown one is not found.
async fn known_download<E: NjMuleEngine>(engine: &E, hash: [u8; 16]) -> Result<DownloadInfo, ApiError> {
    engine.downloads().await.into_iter().find(|info| info.hash == hash).ok_or_else(no_download)
}

// A change to a download: an unknown one is not found, the others are answered as they are now.
async fn changed<E: NjMuleEngine>(engine: &E, hash: [u8; 16], made: bool) -> Result<Json<Value>, ApiError> {
    if !made {
        return Err(no_download());
    }
    let info = known_download(engine, hash).await?;
    Ok(Json(api_json::download(&info, false)))
}

async fn stop_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine.stop_download(hash).await;
    changed(&engine, hash, made).await
}

async fn restore_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine.restore_download(hash).await;
    changed(&engine, hash, made).await
}

async fn set_download_preview<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine.set_download_preview(hash, flag(&body, "previewFirst")?).await;
    changed(&engine, hash, made).await
}

async fn set_download_auto_swap<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine.set_download_auto_swap(hash, flag(&body, "autoSwap")?).await;
    changed(&engine, hash, made).await
}

async fn set_download_priority<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let asked = text(&body, "priority")?;
    let priority = DownloadPriority::of_name(asked.trim())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {asked}")))?;
    let made = engine.set_download_priority(hash, priority).await;
    changed(&engine, hash, made).await
}

async fn set_download_category<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine.set_download_category(hash, number(&body, "category")?).await;
    changed(&engine, hash, made).await
}

async fn rename_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let made = engine
        .rename_download(hash, text(&body, "name")?.to_owned())
        .await
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    changed(&engine, hash, made).await
}

async fn add_download_source<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let source = client_address(text(&body, "address")?.trim()).await?;
    let made = engine.add_source(hash, source).await;
    changed(&engine, hash, made).await
}

async fn swap_source_to_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let source = client_address(text(&body, "address")?.trim()).await?;
    Ok(Json(json!({"moved": engine.swap_source_to_download(hash, source).await})))
}

/// Moves the sources shared with other downloads: `here`, to this one, or `away`, this one's to the others.
async fn swap_sources<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let hash = file_hash(&hash)?;
    let moved = match text(&body, "direction")? {
        "here" => engine.swap_sources_to_download(hash).await,
        "away" => engine.swap_sources_from_download(hash).await,
        other => return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Unknown value: {other}"))),
    };
    Ok(Json(json!({"added": moved})))
}

/// Where the data of a download is, which a player on this computer can show while it grows.
async fn download_data<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let data = engine
        .download_data(file_hash(&hash)?)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "The start of the file has not come yet."))?;
    let data = std::path::absolute(&data).unwrap_or(data);
    Ok(Json(json!({"path": data.to_string_lossy()})))
}

async fn download_preview_link<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Extension(tokens): Extension<StreamTokenStore>,
    caller: Option<Extension<Caller>>,
    scope: Option<Extension<StreamScope>>,
) -> Result<Json<Value>, ApiError> {
    mint_preview_link(&engine, &hash, false, &tokens, caller.map(|c| c.0), scope.map(|s| s.0)).await
}

async fn shared_preview_link<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Extension(tokens): Extension<StreamTokenStore>,
    caller: Option<Extension<Caller>>,
    scope: Option<Extension<StreamScope>>,
) -> Result<Json<Value>, ApiError> {
    mint_preview_link(&engine, &hash, true, &tokens, caller.map(|c| c.0), scope.map(|s| s.0)).await
}

async fn mint_preview_link<E: NjMuleEngine>(
    engine: &E,
    raw_hash: &str,
    shared: bool,
    tokens: &StreamTokenStore,
    caller: Option<Caller>,
    scope: Option<StreamScope>,
) -> Result<Json<Value>, ApiError> {
    let parsed = file_hash(raw_hash)?;
    if engine.preview_target(parsed, shared).await.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Unknown file."));
    }
    let scope_name = scope.map(|s| s.0).unwrap_or_else(|| match caller {
        Some(Caller::Local) => "local".to_owned(),
        _ => "api".to_owned(),
    });
    let token = tokens.mint(&scope_name, stream_tokens::DEFAULT_TTL);
    let kind = if shared { "shared" } else { "downloads" };
    let hex_hash = data_encoding::HEXLOWER.encode(&parsed);
    let path = format!("{PREFIX}/{kind}/{hex_hash}/preview?token={token}");
    Ok(Json(json!({
        "path": path,
        "token": token,
        "expiresInSeconds": stream_tokens::DEFAULT_TTL.as_secs(),
    })))
}

async fn stream_download_preview<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    Extension(tokens): Extension<StreamTokenStore>,
    Extension(streams): Extension<Streams>,
    token_only: Option<Extension<StreamTokenOnly>>,
) -> Result<Response, ApiError> {
    stream_preview(&engine, &hash, false, &query, &headers, &tokens, streams.closing, token_only.is_some()).await
}

async fn stream_shared_preview<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    Extension(tokens): Extension<StreamTokenStore>,
    Extension(streams): Extension<Streams>,
    token_only: Option<Extension<StreamTokenOnly>>,
) -> Result<Response, ApiError> {
    stream_preview(&engine, &hash, true, &query, &headers, &tokens, streams.closing, token_only.is_some()).await
}

#[expect(clippy::too_many_arguments)]
async fn stream_preview<E: NjMuleEngine>(
    engine: &E,
    raw_hash: &str,
    shared: bool,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
    tokens: &StreamTokenStore,
    mut closing: watch::Receiver<bool>,
    require_token: bool,
) -> Result<Response, ApiError> {
    if require_token {
        let presented = query.get("token").map(String::as_str).unwrap_or_default();
        if tokens.check(presented).is_none() {
            return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Invalid or expired stream token."));
        }
    }
    let parsed = file_hash(raw_hash)?;
    let target = engine
        .preview_target(parsed, shared)
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Unknown file."))?;

    let range_header = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (start, end, is_partial) = match range_header {
        Some(hdr) => match stream_tokens::parse_byte_range(hdr, target.size) {
            ParsedRange::Full => (0, target.size.saturating_sub(1), false),
            ParsedRange::Partial(r) => (r.start, r.end, true),
            ParsedRange::Unsatisfiable => {
                let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
                if let Ok(value) = HeaderValue::from_str(&format!("bytes */{}", target.size)) {
                    response.headers_mut().insert(header::CONTENT_RANGE, value);
                }
                response.headers_mut().insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                return Ok(response);
            }
        },
        None => (0, target.size.saturating_sub(1), false),
    };

    if !shared && !target.complete && target.size > 0 {
        let seeking = engine.preferences().download_seeking;
        let deadline = tokio::time::Instant::now()
            .checked_add(stream_tokens::SEEK_WAIT_TIMEOUT)
            .unwrap_or_else(tokio::time::Instant::now);
        loop {
            match engine.seek_download(parsed, start, end).await {
                Some(true) => break,
                None => return Err(ApiError::new(StatusCode::NOT_FOUND, "Download no longer exists.")),
                Some(false) if !seeking => {
                    return Ok(service_unavailable("Requested byte range is not downloaded yet."));
                }
                Some(false) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Ok(service_unavailable("Timed out waiting for requested byte range to download."));
                    }
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(250)) => {}
                        _ = closing.changed() => {
                            if *closing.borrow() {
                                return Ok(service_unavailable("Engine is shutting down."));
                            }
                        }
                    }
                }
            }
        }
    }

    let length = if target.size == 0 { 0 } else { end.saturating_sub(start).saturating_add(1) };
    let mime = stream_tokens::detect_mime(&target.path, &target.name);
    let mut file = tokio::fs::File::open(&target.path)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "File data is not readable."))?;
    if length > 0 {
        file.seek(SeekFrom::Start(start))
            .await
            .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Could not seek file."))?;
    }

    let chunk_stream = stream::unfold((file, length), |(mut file, remaining)| async move {
        if remaining == 0 {
            return None;
        }
        let want = usize::try_from(remaining.min(64 * 1024)).unwrap_or(64 * 1024);
        let mut buf = vec![0u8; want];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                let next_remaining = remaining.saturating_sub(u64::try_from(n).unwrap_or(u64::MAX));
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), (file, next_remaining)))
            }
            Err(err) => Some((Err(err), (file, 0))),
        }
    });

    let status = if is_partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, length.to_string())
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::CONTENT_DISPOSITION, content_disposition(&target.name));
    if is_partial {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{}", target.size));
    }
    builder
        .body(HttpBody::from_stream(chunk_stream))
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Could not build stream response."))
}

fn service_unavailable(message: &str) -> Response {
    let mut response = ApiError::new(StatusCode::SERVICE_UNAVAILABLE, message).into_response();
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    response
}

fn content_disposition(name: &str) -> String {
    let safe: String =
        name.chars().map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | ';') { c } else { '_' }).collect();
    let safe = if safe.is_empty() { "file".to_owned() } else { safe };
    format!("inline; filename=\"{safe}\"")
}

async fn peer_comments<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let comments = engine.peer_comments(file_hash(&hash)?).await;
    Ok(Json(Value::Array(comments.iter().map(|c| api_json::comment(&c.user, &c.file_name, &c.comment)).collect())))
}

// The words taken out are those of the preferences, as for the names of new downloads.
async fn clean_up_name<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let clean = file_names::clean_up(text(&body, "name")?, &engine.preferences().name_cleanups);
    Ok(Json(json!({"name": clean})))
}

/// Adds a friend by its user hash and name, with where it was seen when given; one known already takes the name and
/// address given.
async fn add_friend<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let user_hash = user_hash(text(&body, "userHash")?)?;
    let name = text(&body, "name")?;
    let address = body.get("address").map(|_| text(&body, "address").and_then(server_address)).transpose()?;
    engine
        .add_friend(Friend::new(user_hash, name, address))
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::ok()))
}

async fn remove_friend<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(user_hash_text): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let removed = engine
        .remove_friend(user_hash(&user_hash_text)?)
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    if removed { Ok(Json(api_json::ok())) } else { Err(ApiError::new(StatusCode::NOT_FOUND, "Not a friend.")) }
}

/// Gives the friend slot to a friend for this run, or takes it back with a null user hash; answers who has it.
async fn set_friend_slot<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let friend = match body.get("userHash") {
        None | Some(Value::Null) => None,
        Some(_) => Some(user_hash(text(&body, "userHash")?)?),
    };
    if !engine.set_friend_slot(friend).await {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Not a friend."));
    }
    Ok(Json(api_json::friend_slot(engine.friend_slot().await)))
}

// A user hash, 32 hex digits.
fn user_hash(text: &str) -> Result<[u8; 16], ApiError> {
    data_encoding::HEXUPPER_PERMISSIVE
        .decode(text.as_bytes())
        .ok()
        .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, format!("Not a user hash: {text}")))
}

/// Our rating and comment of a file; a file we did not comment has rating 0 and no text.
async fn file_comment<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let comment = engine.file_comment(file_hash(&hash)?).await.unwrap_or(FileComment::NONE);
    Ok(Json(json!({"rating": comment.rating(), "text": comment.text()})))
}

/// Keeps our rating, from 0 to 5, and comment of a file; both empty take them away.
async fn set_file_comment<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let file = file_hash(&hash)?;
    let rating = u8::try_from(number(&body, "rating")?)
        .ok()
        .filter(|rating| *rating <= FileComment::MAX_RATING)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "A rating goes from 0 to 5."))?;
    let text = body.get("text").and_then(Value::as_str).unwrap_or_default();
    engine
        .set_file_comment(file, FileComment::of(text, rating))
        .await
        .map_err(|reason| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, reason))?;
    Ok(Json(api_json::ok()))
}

async fn list_kad_notes<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let notes = engine.kad_notes(file_hash(&hash)?).await;
    Ok(Json(Value::Array(notes.iter().map(api_json::kad_note).collect())))
}

async fn search_kad_notes<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let notes = engine.search_kad_notes(file_hash(&hash)?).await.map_err(|refused| match refused {
        NotesError::UnknownFile => {
            ApiError::new(StatusCode::BAD_REQUEST, format!("Neither downloaded nor shared: {hash}"))
        }
        NotesError::Kad(reason) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, format!("The engine cannot do it now: {reason}"))
        }
    })?;
    Ok(Json(Value::Array(notes.iter().map(api_json::kad_note).collect())))
}

async fn clear_completed_downloads<E: NjMuleEngine>(State(engine): State<E>) -> Json<Value> {
    Json(json!({"removed": engine.clear_completed_downloads().await}))
}

async fn clear_completed_download<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if engine.clear_completed_download(file_hash(&hash)?).await { Ok(Json(api_json::ok())) } else { Err(no_download()) }
}

// A hash in a path: 32 hex digits; anything else names no download.
fn file_hash(text: &str) -> Result<[u8; 16], ApiError> {
    data_encoding::HEXUPPER_PERMISSIVE
        .decode(text.as_bytes())
        .ok()
        .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
        .ok_or_else(no_download)
}

fn no_download() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "No such download")
}

// A check that takes longer than a call waits for goes on: the caller reads its outcome later.
async fn check_for_update<E: NjMuleEngine>(State(engine): State<E>) -> (StatusCode, Json<Value>) {
    let status = tokio::time::timeout(UPDATE_WAIT, engine.check_for_update())
        .await
        .unwrap_or_else(|_| engine.update_status());
    let code = if status.checking { StatusCode::ACCEPTED } else { StatusCode::OK };
    (code, Json(api_json::update(&status)))
}

async fn skip_update<E: NjMuleEngine>(State(engine): State<E>, Body(body): Body) -> Result<Json<Value>, ApiError> {
    let version = owned_text(&body, "version")?;
    let status = engine.skip_update(version).await.map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(api_json::update(&status)))
}

async fn download_update<E: NjMuleEngine>(State(engine): State<E>) -> Result<(StatusCode, Json<Value>), ApiError> {
    update_work(&engine, engine.download_update()).await
}

async fn install_update<E: NjMuleEngine>(
    State(engine): State<E>,
    body: Option<Json<Value>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let restart = match body.as_ref().and_then(|Json(body)| body.get("restart")) {
        None => true,
        Some(Value::Bool(restart)) => *restart,
        Some(_) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "Missing truth value: restart")),
    };
    update_work(&engine, engine.install_update(restart)).await
}

// A download that takes longer than a call waits for goes on: the caller reads its outcome later. A refusal
// (nothing to download or install, or not here) is a conflict with the state.
async fn update_work<E: NjMuleEngine>(
    engine: &E,
    work: impl Future<Output = Result<UpdateStatus, String>>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let status = match tokio::time::timeout(UPDATE_WAIT, work).await {
        Ok(Ok(status)) => status,
        Ok(Err(reason)) => return Err(ApiError::new(StatusCode::CONFLICT, reason)),
        Err(_) => engine.update_status(),
    };
    let goes_on = status.download.is_some() || status.install == Install::Restart;
    let code = if goes_on { StatusCode::ACCEPTED } else { StatusCode::OK };
    Ok((code, Json(api_json::update(&status))))
}

// The interfaces worth choosing, listed off the engine's task: the system may take a moment.
async fn network_interfaces() -> Result<Response, ApiError> {
    let found = tokio::task::spawn_blocking(bind_interface::interfaces)
        .await
        .map_err(|e| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, format!("The interfaces cannot be listed: {e}")))?;
    let choices: Vec<Value> = bind_interface::choices(&found).into_iter().map(api_json::network_interface).collect();
    Ok(Json(choices).into_response())
}

const MAX_COLLECTION_BYTES: usize = collection::MAX_FILE_BYTES;

/// Inspects an `.emulecollection` file given as Base64 bytes or an absolute path on disk.
async fn inspect_collection(Body(body): Body) -> Result<Json<Value>, ApiError> {
    let explicit_name = body.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let content_b64 = body.get("contentBase64").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let file_path = body.get("path").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());

    let (bytes, fallback_name) = match (content_b64, file_path) {
        (Some(b64), _) => {
            let compact: String = b64.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            let decoded = data_encoding::BASE64
                .decode(compact.as_bytes())
                .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid Base64 collection: {e}")))?;
            if decoded.len() > MAX_COLLECTION_BYTES {
                return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Collection exceeds the 8 MiB limit."));
            }
            (decoded, explicit_name.unwrap_or("Collection").to_owned())
        }
        (None, Some(path_text)) => {
            let path = std::path::Path::new(path_text);
            if !path.is_absolute() {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, "Collection path must be absolute."));
            }
            let meta = tokio::fs::metadata(path)
                .await
                .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot read collection file: {e}")))?;
            if !meta.is_file() {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, "Collection path is not a regular file."));
            }
            if meta.len() > MAX_COLLECTION_BYTES as u64 {
                return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Collection exceeds the 8 MiB limit."));
            }
            let raw = tokio::fs::read(path)
                .await
                .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot read collection file: {e}")))?;
            let fallback = explicit_name
                .map(str::to_owned)
                .or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| "Collection".to_owned());
            (raw, fallback)
        }
        (None, None) => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Provide either contentBase64 or path to inspect a collection.",
            ));
        }
    };

    let parsed = Collection::parse(&bytes, &fallback_name)
        .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid collection: {reason}")))?;
    Ok(Json(api_json::collection(&parsed)))
}

/// Creates a text or binary (optionally RSA-signed) `.emulecollection` from hashes and/or eD2K links.
async fn create_collection<E: NjMuleEngine>(
    State(engine): State<E>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let raw_name = owned_text(&body, "name")?;
    let base_name = collection::display_name(&raw_name);
    if base_name.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Collection name must not be empty."));
    }
    let text_format = body.get("textFormat").and_then(Value::as_bool).unwrap_or(false);
    let sign = body.get("sign").and_then(Value::as_bool).unwrap_or(false);
    let save_to_incoming = body.get("saveToIncoming").and_then(Value::as_bool).unwrap_or(false);

    let mut files: Vec<CollectionFile> = Vec::new();
    let mut seen: HashSet<[u8; 16]> = HashSet::new();

    if let Some(hash_values) = body.get("hashes").and_then(Value::as_array)
        && !hash_values.is_empty()
    {
        let shared = engine.shared_files().await;
        let downloads = engine.downloads().await;
        for entry in hash_values {
            let text_hash = entry
                .as_str()
                .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Each hash must be a hex string."))?;
            let hash = file_hash(text_hash)
                .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid file hash: {text_hash}")))?;
            if !seen.insert(hash) {
                continue;
            }
            let found = shared
                .iter()
                .find(|s| s.hash == hash)
                .map(|s| (s.name.clone(), s.size))
                .or_else(|| downloads.iter().find(|d| d.hash == hash).map(|d| (d.name.clone(), d.size)));
            let Some((name, size)) = found else {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("Unknown shared or downloaded file: {text_hash}"),
                ));
            };
            let comment = engine.file_comment(hash).await;
            let (comment_text, rating) = match comment {
                Some(c) if !c.text().is_empty() || c.rating() > 0 => {
                    (if c.text().is_empty() { None } else { Some(c.text().to_owned()) }, u32::from(c.rating()))
                }
                _ => (None, 0),
            };
            files.push(CollectionFile {
                hash,
                size,
                name,
                file_type: None,
                aich_hash: None,
                comment: comment_text,
                rating,
            });
        }
    }

    if let Some(link_values) = body.get("links").and_then(Value::as_array) {
        for entry in link_values {
            let text_link = entry
                .as_str()
                .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Each link must be an eD2K URI string."))?;
            let Some(Ed2kLink::File(link)) = Ed2kLink::try_parse(text_link.trim()) else {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Not an eD2K file link: {text_link}")));
            };
            if seen.insert(link.hash) {
                files.push(CollectionFile::from_link(&link));
            }
        }
    }

    if files.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "A collection must contain at least one file."));
    }

    let col = Collection {
        name: base_name.clone(),
        text_format,
        author_name: None,
        author_key_hash: None,
        signature: SignatureStatus::Unsigned,
        files,
    };

    let (bytes, signature, author_key_hash) = if text_format {
        let encoded = col
            .encode_text()
            .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot encode collection: {reason}")))?;
        (encoded, SignatureStatus::Unsigned, None)
    } else if sign {
        let config_dir = engine.directories().config.clone();
        let author_name = {
            let nick = engine.preferences().nick;
            if nick.trim().is_empty() { "njMule".to_owned() } else { nick }
        };
        let key = tokio::task::spawn_blocking(move || collection::load_or_create_key(&config_dir))
            .await
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Signing task failed: {e}")))?
            .map_err(|e| {
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot load collection key: {e}"))
            })?;
        let key_hash = collection::author_key_hash(&rsa_keys::encode_public(&key.public_key()));
        let encoded = col
            .encode_binary(Some((&author_name, &key)))
            .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot encode collection: {reason}")))?;
        (encoded, SignatureStatus::Valid, Some(key_hash))
    } else {
        let encoded = col
            .encode_binary(None)
            .map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot encode collection: {reason}")))?;
        (encoded, SignatureStatus::Unsigned, None)
    };

    let safe_stem = path_sanitizer::file_name(&base_name);
    let file_name = format!("{safe_stem}{}", collection::EXTENSION);
    let saved_path = if save_to_incoming {
        let target = path_sanitizer::resolve_inside(&engine.directories().downloads, &file_name)
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Invalid collection file name: {e}")))?;
        tokio::fs::write(&target, &bytes)
            .await
            .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("Cannot save collection: {e}")))?;
        Some(target.to_string_lossy().into_owned())
    } else {
        None
    };

    Ok(Json(api_json::created_collection(
        &file_name,
        &bytes,
        saved_path.as_deref(),
        signature,
        author_key_hash.as_deref(),
        col.files.len(),
    )))
}

#[derive(Debug, Clone, Default)]
struct ImportJobSnapshot {
    running: bool,
    mode: &'static str,
    scanned_files: usize,
    candidate_files: usize,
    matched_files: usize,
    scanned_parts: usize,
    total_parts: usize,
    imported_parts: usize,
    imported_bytes: u64,
    cancelled: bool,
    error: Option<String>,
}

impl ImportJobSnapshot {
    fn idle() -> Self {
        Self { mode: "idle", ..Self::default() }
    }

    fn to_json(&self) -> Value {
        json!({
            "running": self.running,
            "mode": if self.mode.is_empty() { "idle" } else { self.mode },
            "scannedFiles": self.scanned_files,
            "candidateFiles": self.candidate_files,
            "matchedFiles": self.matched_files,
            "scannedParts": self.scanned_parts,
            "totalParts": self.total_parts,
            "importedParts": self.imported_parts,
            "importedBytes": self.imported_bytes,
            "cancelled": self.cancelled,
            "error": self.error,
        })
    }
}

#[derive(Clone)]
struct ImportJobs {
    state: Arc<Mutex<ImportJobSnapshot>>,
    cancel: Arc<AtomicBool>,
}

impl ImportJobs {
    fn new() -> Self {
        Self { state: Arc::new(Mutex::new(ImportJobSnapshot::idle())), cancel: Arc::new(AtomicBool::new(false)) }
    }

    fn snapshot(&self) -> ImportJobSnapshot {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn try_start(&self, mode: &'static str, total_parts: usize) -> Result<Arc<AtomicBool>, ApiError> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.running {
            return Err(ApiError::new(StatusCode::CONFLICT, "A part import or local copy scan is already running."));
        }
        self.cancel.store(false, Ordering::Relaxed);
        *guard = ImportJobSnapshot { running: true, mode, total_parts, ..ImportJobSnapshot::idle() };
        Ok(Arc::clone(&self.cancel))
    }
}

async fn import_parts_status(Extension(jobs): Extension<ImportJobs>) -> Json<Value> {
    Json(jobs.snapshot().to_json())
}

async fn cancel_import_parts(Extension(jobs): Extension<ImportJobs>) -> Json<Value> {
    jobs.cancel.store(true, Ordering::Relaxed);
    {
        let mut guard = jobs.state.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.running {
            guard.cancelled = true;
        }
    }
    Json(jobs.snapshot().to_json())
}

async fn import_download_parts<E: NjMuleEngine>(
    State(engine): State<E>,
    Path(hash): Path<String>,
    Extension(jobs): Extension<ImportJobs>,
    Body(body): Body,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let parsed = file_hash(&hash)?;
    let path_text = owned_text(&body, "path")?;
    let source_path = PathBuf::from(path_text.trim());
    if !source_path.is_absolute() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Source file path must be absolute."));
    }
    let meta = tokio::fs::metadata(&source_path)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot access source file: {e}")))?;
    if !meta.is_file() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Source path is not a regular file."));
    }

    let target = engine
        .import_parts_targets()
        .await
        .into_iter()
        .find(|t| t.hash == parsed)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No incomplete download with that hash."))?;

    let cancel = jobs.try_start("import_parts", target.missing_parts.len())?;
    let state_arc = Arc::clone(&jobs.state);
    let handle = tokio::runtime::Handle::current();
    let engine_task = engine.clone();
    let done_notify = Arc::new(tokio::sync::Notify::new());
    let done_signal = Arc::clone(&done_notify);

    tokio::task::spawn_blocking(move || {
        let outcome = import_parts::scan_matching_parts(
            &source_path,
            &target,
            &cancel,
            |p: ImportProgress| {
                let mut g = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
                g.scanned_parts = p.scanned_parts;
                g.total_parts = p.total_parts;
                g.imported_parts = p.imported_parts;
                g.imported_bytes = p.imported_bytes;
            },
            |verified| {
                let ok = handle.block_on(engine_task.import_download_part(target.hash, verified.part, verified.data));
                if ok { Ok(()) } else { Err("download no longer accepts imported parts".to_owned()) }
            },
        );
        // Before the state is locked: a request for it would hold up a thread the engine may need to answer.
        if let Ok(report) = &outcome
            && let Some(hashes) = &report.discovered_hash_set
        {
            handle.block_on(engine_task.supply_download_hash_set(target.hash, hashes.clone()));
        }
        let mut g = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
        match outcome {
            Ok(report) => {
                g.scanned_parts = report.scanned_parts;
                g.total_parts = report.total_parts;
                g.imported_parts = report.imported_parts;
                g.imported_bytes = report.imported_bytes;
                g.cancelled = report.cancelled;
                g.error = None;
            }
            Err(err) => {
                g.error = Some(err);
            }
        }
        g.running = false;
        drop(g);
        done_signal.notify_waiters();
    });

    let _ = tokio::time::timeout(Duration::from_millis(500), done_notify.notified()).await;
    let snap = jobs.snapshot();
    let code = if snap.running { StatusCode::ACCEPTED } else { StatusCode::OK };
    Ok((code, Json(snap.to_json())))
}

async fn scan_local_copies<E: NjMuleEngine>(
    State(engine): State<E>,
    Extension(jobs): Extension<ImportJobs>,
    Body(body): Body,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let raw_paths = body
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Missing array: paths"))?;
    let mut folders = Vec::new();
    for entry in raw_paths {
        let Some(text) = entry.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Each path must be a non-empty string."));
        };
        let path = PathBuf::from(text);
        if !path.is_absolute() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Folder path must be absolute: {text}")));
        }
        let meta = tokio::fs::metadata(&path)
            .await
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, format!("Cannot access folder {text}: {e}")))?;
        if !meta.is_dir() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, format!("Path is not a directory: {text}")));
        }
        folders.push(path);
    }
    if folders.is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Provide at least one folder to scan."));
    }

    let targets = engine.import_parts_targets().await;
    let cancel = jobs.try_start("local_scan", 0)?;
    let state_arc = Arc::clone(&jobs.state);
    let handle = tokio::runtime::Handle::current();
    let engine_task = engine.clone();
    let done_notify = Arc::new(tokio::sync::Notify::new());
    let done_signal = Arc::clone(&done_notify);

    tokio::task::spawn_blocking(move || {
        let scan = local_copy_scan::scan_folders(&folders, &targets, &cancel, |sp| {
            let mut g = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
            g.scanned_files = sp.scanned_files;
            g.candidate_files = sp.candidate_files;
            g.matched_files = sp.matched_files;
        });

        let mut total_imported_parts = 0usize;
        let mut total_imported_bytes = 0u64;
        let mut total_scanned_parts = 0usize;
        let mut cancelled = scan.cancelled;

        if !cancelled {
            for m in &scan.matches {
                if cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                if let Some(hashes) = &m.discovered_hash_set {
                    let _ = handle.block_on(engine_task.supply_download_hash_set(m.download_hash, hashes.clone()));
                }
                let Some(mut target) = targets.iter().find(|t| t.hash == m.download_hash).cloned() else {
                    continue;
                };
                if let Some(hashes) = &m.discovered_hash_set {
                    target.part_hashes = hashes.clone();
                }
                if let Ok(report) = import_parts::scan_matching_parts(
                    &m.source_path,
                    &target,
                    &cancel,
                    |_| {},
                    |verified| {
                        let ok = handle.block_on(engine_task.import_download_part(
                            target.hash,
                            verified.part,
                            verified.data,
                        ));
                        if ok { Ok(()) } else { Err("skipped".to_owned()) }
                    },
                ) {
                    total_scanned_parts = total_scanned_parts.saturating_add(report.scanned_parts);
                    total_imported_parts = total_imported_parts.saturating_add(report.imported_parts);
                    total_imported_bytes = total_imported_bytes.saturating_add(report.imported_bytes);
                    cancelled |= report.cancelled;
                    let mut g = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
                    g.scanned_parts = total_scanned_parts;
                    g.imported_parts = total_imported_parts;
                    g.imported_bytes = total_imported_bytes;
                }
            }
        }

        let mut g = state_arc.lock().unwrap_or_else(PoisonError::into_inner);
        g.scanned_files = scan.scanned_files;
        g.candidate_files = scan.candidate_files;
        g.matched_files = scan.matches.len();
        g.scanned_parts = total_scanned_parts;
        g.imported_parts = total_imported_parts;
        g.imported_bytes = total_imported_bytes;
        g.cancelled = cancelled;
        g.running = false;
        drop(g);
        done_signal.notify_waiters();
    });

    let _ = tokio::time::timeout(Duration::from_millis(500), done_notify.notified()).await;
    let snap = jobs.snapshot();
    let code = if snap.running { StatusCode::ACCEPTED } else { StatusCode::OK };
    Ok((code, Json(snap.to_json())))
}

/// Finds shared files and downloads with names similar to `name` using trigram Dice + containment.
async fn similar_files<E: NjMuleEngine>(
    State(engine): State<E>,
    caller: Option<Extension<Caller>>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let name = query
        .get("name")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Missing query parameter: name"))?;
    let exclude = match query.get("exclude").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(text) => {
            Some(file_hash(text).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Invalid exclude hash."))?)
        }
        None => None,
    };
    let min_score = query
        .get("minPercent")
        .and_then(|s| s.parse::<u32>().ok())
        .map_or(similar_names::DEFAULT_MIN_SCORE, |p| (p.min(100) as f32) / 100.0);
    let limit = query.get("limit").and_then(|s| s.parse::<usize>().ok()).unwrap_or(similar_names::DEFAULT_LIMIT);

    // A guest sees no shared file, not even by asking for its name.
    let guest = caller.map(|Extension(caller)| caller) == Some(Caller::Guest);
    let shared = if guest { Vec::new() } else { engine.shared_files().await };
    let downloads = engine.downloads().await;
    let mut candidates = Vec::with_capacity(shared.len().saturating_add(downloads.len()));
    let mut seen: HashSet<[u8; 16]> = HashSet::new();
    for s in shared {
        if seen.insert(s.hash) {
            candidates.push(Candidate { hash: s.hash, name: s.name, size: s.size, source: CandidateSource::Shared });
        }
    }
    for d in downloads {
        if seen.insert(d.hash) {
            candidates.push(Candidate { hash: d.hash, name: d.name, size: d.size, source: CandidateSource::Download });
        }
    }

    let matches = similar_names::find_similar(name, &candidates, exclude, min_score, limit);
    let out: Vec<Value> = matches
        .into_iter()
        .map(|m| {
            json!({
                "hash": data_encoding::HEXUPPER.encode(&m.hash),
                "name": m.name,
                "size": m.size,
                "source": m.source.name(),
                "score": (f64::from(m.score) * 1000.0).round() / 1000.0,
            })
        })
        .collect();
    Ok(Json(Value::Array(out)))
}

async fn import_ed3k_nodes<E: NjMuleEngine>(
    State(engine): State<E>,
    Body(body): Body,
) -> Result<Json<Value>, ApiError> {
    let link = body
        .get("link")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "link is required"))?
        .to_owned();
    let imported =
        engine.ed3k_import_nodes(link).await.map_err(|reason| ApiError::new(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(json!({ "imported": imported })))
}

async fn migrate_ed3k_user_hash<E: NjMuleEngine>(State(engine): State<E>) -> Result<Json<Value>, ApiError> {
    let user_hash =
        engine.ed3k_migrate_user_hash().await.map_err(|reason| ApiError::new(StatusCode::CONFLICT, reason))?;
    Ok(Json(json!({ "userHash": user_hash, "restartRequired": true })))
}
