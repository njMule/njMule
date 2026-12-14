// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The control endpoint of the desktop window and the test kit: the API on a loopback port, for whoever holds the
//! token it prints. Pages of other origins than the desktop shell's are refused, so a web page cannot reach it.

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use rand::Rng;
use serde_json::json;
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::api::nj_mule_engine::NjMuleEngine;
use crate::remote::desktop_integration::DesktopIntegration;
use crate::remote::remote_api::{self, ApiError, Caller, Exit, StreamTokenOnly};
use crate::remote::settings_file::SettingsFile;
use crate::remote::stream_tokens;
use crate::remote::web_ui_settings::WebUiSettings;

/// The origins of the desktop shell's own pages (Tauri: Windows, then macOS and Linux); no web page has them.
pub(crate) const SHELL_ORIGINS: [&str; 3] = ["http://tauri.localhost", "https://tauri.localhost", "tauri://localhost"];

/// A running endpoint.
pub struct ControlEndpoint {
    url: String,
    token: String,
    stop: watch::Sender<bool>,
    serving: JoinHandle<io::Result<()>>,
}

impl ControlEndpoint {
    /// Serves the API of `engine` on a free loopback port; `exit` stops njMule when the API is asked to.
    pub async fn start<E: NjMuleEngine>(engine: E, exit: Option<Exit>) -> io::Result<Self> {
        Self::start_with(engine, exit, |_| {}, None).await
    }

    /// As [`ControlEndpoint::start`]; `web_changed` hears the web interface's settings the window saves, to follow them
    /// at once, and `desktop` gives the window the eD2K links and start-at-login settings of this computer.
    pub async fn start_with<E: NjMuleEngine>(
        engine: E,
        exit: Option<Exit>,
        web_changed: impl Fn(&WebUiSettings) + Send + Sync + 'static,
        desktop: Option<Arc<dyn DesktopIntegration>>,
    ) -> io::Result<Self> {
        let mut secret = [0u8; 32];
        rand::rng().fill_bytes(&mut secret);
        let token = data_encoding::BASE64URL_NOPAD.encode(&secret);
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await?;
        let address = listener.local_addr()?;
        let url = format!("http://{address}{}", remote_api::PREFIX);
        let (stop, mut stopped) = watch::channel(false);
        let web = Arc::new(SettingsFile::new(engine.directories().config.clone(), web_changed));
        let app = Router::new()
            .nest(remote_api::PREFIX, remote_api::router(engine, exit, stop.subscribe(), Some(web), desktop))
            .layer(middleware::from_fn_with_state(token.clone(), guard));
        let serving = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stopped.wait_for(|stop| *stop).await;
                })
                .await
        });
        tracing::info!("Control endpoint for the desktop app on port {}", address.port());
        Ok(Self { url, token, stop, serving })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// The line that tells the starting process where the API is and how to call it.
    pub fn control_line(&self) -> String {
        format!("njmule-control {}", json!({"url": self.url, "token": self.token}))
    }

    pub async fn stop(self) {
        self.stop.send_replace(true);
        let _ = self.serving.await;
    }
}

/// Tells a browser what a page of the desktop shell may send across origins.
pub(crate) fn preflight() -> Response {
    let mut answer = StatusCode::NO_CONTENT.into_response();
    let headers = answer.headers_mut();
    headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"));
    headers
        .insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Authorization, Content-Type, Accept"));
    headers.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    answer
}

// Lets through the requests that carry the token and come from no web page, or from the desktop shell's, whose pages
// ask first what they may send.
async fn guard(State(token): State<String>, request: Request, next: Next) -> Response {
    let origin = request.headers().get(header::ORIGIN).cloned();
    if let Some(origin) = &origin
        && !SHELL_ORIGINS.iter().any(|shell| origin.as_bytes() == shell.as_bytes())
    {
        return ApiError::new(StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    if let Some(origin) = origin.clone().filter(|_| request.method() == Method::OPTIONS) {
        let mut answer = preflight();
        answer.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        answer.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
        return answer;
    }
    let presented = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, credentials)| credentials.trim());
    let allowed = presented.is_some_and(|presented| bool::from(presented.as_bytes().ct_eq(token.as_bytes())));
    let mut request = request;
    if !allowed {
        if matches!(request.method(), &Method::GET | &Method::HEAD)
            && stream_tokens::is_preview_stream_request(request.uri().path(), request.uri().query())
        {
            request.extensions_mut().insert(StreamTokenOnly);
            return next.run(request).await;
        }
        let mut refused = ApiError::new(StatusCode::UNAUTHORIZED, "A token is required").into_response();
        refused.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return refused;
    }
    // Only the window holds the token of this run.
    request.extensions_mut().insert(Caller::Local);
    let mut response = next.run(request).await;
    if let Some(origin) = origin {
        response.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        response.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}
