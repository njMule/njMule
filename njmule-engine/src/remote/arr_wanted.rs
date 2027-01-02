// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the user's Sonarr and Radarr miss, read from them now and then to suggest searches for it. Nothing is searched or
//! downloaded by itself. Their API keys are never told or logged.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use reqwest::header::{HeaderName, HeaderValue};
use serde_json::Value;
use tokio::sync::watch;
use url::Url;

use crate::config::preferences::Preferences;
use crate::net::http_route;
use crate::remote::arr_compat::{self, WantedTerm};

const EVERY: Duration = Duration::from_secs(30 * 60);
const ANSWER_WAIT: Duration = Duration::from_secs(20);
const MAX_TERMS: usize = 100;
// Radarr answers with its whole library.
const MAX_ANSWER: usize = 64 * 1024 * 1024;
const MISSING_EPISODES: &str = "api/v3/wanted/missing?page=1&pageSize=100&sortKey=episodes.airDateUtc&sortDirection=descending\
     &includeSeries=true&monitored=true";
const MOVIES: &str = "api/v3/movie";

/// Which program an address is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Sonarr,
    Radarr,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Self::Sonarr => "sonarr",
            Self::Radarr => "radarr",
        }
    }
}

/// What was read last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Whether an address is set at all.
    pub configured: bool,
    /// When, in Unix time.
    pub read: Option<u64>,
    pub terms: Vec<WantedTerm>,
    /// The programs that could not be read, and why.
    pub problems: Vec<(&'static str, String)>,
}

// A program to read, with its key.
#[derive(Clone, PartialEq, Eq)]
struct Instance {
    program: Program,
    address: String,
    key: String,
}

fn instances(preferences: &Preferences) -> Vec<Instance> {
    [
        (Program::Sonarr, &preferences.arr_sonarr_url, &preferences.arr_sonarr_api_key),
        (Program::Radarr, &preferences.arr_radarr_url, &preferences.arr_radarr_api_key),
    ]
    .into_iter()
    .filter(|(_, address, _)| !address.is_empty())
    .map(|(program, address, key)| Instance { program, address: address.clone(), key: key.clone() })
    .collect()
}

/// An address of Sonarr or Radarr as a preference holds it: the web page they show, under a path or not.
pub fn checked_address(name: &str, address: &str) -> Result<Url, String> {
    let refused = |why: &str| format!("{name}: {why}");
    let url = Url::parse(address).map_err(|_| refused("not an http or https address"))?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err(refused("not an http or https address"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(refused("an address holds no password; the API key has its own option"));
    }
    Ok(url)
}

/// Keeps what Sonarr and Radarr miss.
#[derive(Default)]
pub struct WantedLists {
    last: Mutex<Wanted>,
    // One reading at a time.
    reading: tokio::sync::Mutex<()>,
}

impl WantedLists {
    pub fn last(&self) -> Wanted {
        self.last.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Reads them every half an hour and as the preferences change, for as long as it is polled.
    pub async fn follow(self: Arc<Self>, mut preferences: watch::Receiver<Preferences>) {
        let mut read_from = Vec::new();
        let mut due = tokio::time::Instant::now();
        loop {
            let now = instances(&preferences.borrow_and_update());
            if now != read_from || (!now.is_empty() && tokio::time::Instant::now() >= due) {
                self.read(&now).await;
                read_from = now;
                due = tokio::time::Instant::now().checked_add(EVERY).unwrap_or(due);
            }
            tokio::select! {
                changed = preferences.changed() => if changed.is_err() {
                    return;
                },
                () = tokio::time::sleep_until(due), if !read_from.is_empty() => {}
            }
        }
    }

    /// Reads them now.
    pub async fn refresh(&self, preferences: &Preferences) -> Wanted {
        self.read(&instances(preferences)).await;
        self.last()
    }

    async fn read(&self, instances: &[Instance]) {
        let _only = self.reading.lock().await;
        let mut wanted = Wanted { configured: !instances.is_empty(), ..Wanted::default() };
        for Instance { program, address, key } in instances {
            match read_one(*program, address, key).await {
                Ok(terms) => wanted.terms.extend(terms),
                Err(why) => {
                    tracing::info!("Cannot read what {} misses: {why}", program.name());
                    wanted.problems.push((program.name(), why));
                }
            }
        }
        if wanted.configured {
            wanted.read = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|since| since.as_secs());
        }
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = wanted;
    }
}

async fn read_one(program: Program, address: &str, key: &str) -> Result<Vec<WantedTerm>, String> {
    let address = checked_address(program.name(), address)?;
    let client = http_route::lan_client(ANSWER_WAIT).map_err(|e| e.to_string())?;
    let path = match program {
        Program::Sonarr => MISSING_EPISODES,
        Program::Radarr => MOVIES,
    };
    let answer = ask(&client, &format!("{}/{path}", address.as_str().trim_end_matches('/')), key).await?;
    let mut terms = match program {
        Program::Sonarr => arr_compat::parse_sonarr_missing(&answer, program.name()),
        Program::Radarr => arr_compat::parse_radarr_movies(&answer, program.name(), MAX_TERMS),
    };
    let mut known = std::collections::HashSet::new();
    terms.retain(|term| known.insert(term.query.clone()));
    terms.truncate(MAX_TERMS);
    Ok(terms)
}

async fn ask(client: &Client, address: &str, key: &str) -> Result<Value, String> {
    let mut key = HeaderValue::from_str(key).map_err(|_| "the API key holds characters no key has".to_owned())?;
    key.set_sensitive(true);
    let request = client.get(address).header(HeaderName::from_static("x-api-key"), key);
    let mut answer = request.send().await.map_err(|e| told(&e))?;
    match answer.status().as_u16() {
        200 => {}
        401 | 403 => return Err("it refuses the API key".to_owned()),
        status => return Err(format!("it answers HTTP {status}")),
    }
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(|e| told(&e))? {
        if body.len().saturating_add(chunk.len()) > MAX_ANSWER {
            return Err("its answer is too large".to_owned());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "its answer is not that of its API".to_owned())
}

// Without the address, which may be one the log should not show.
fn told(error: &reqwest::Error) -> String {
    let why = if error.is_timeout() {
        "no answer in time"
    } else if error.is_connect() {
        "cannot connect"
    } else {
        "the connection broke off"
    };
    why.to_owned()
}
