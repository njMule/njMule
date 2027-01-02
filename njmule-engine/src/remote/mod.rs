// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The remote-control API and the endpoint that serves it.

pub mod api_client;
pub mod api_json;
pub mod api_reader;
pub mod api_specification;
pub mod api_token;
pub mod arr_bridge;
pub mod arr_compat;
pub mod arr_wanted;
pub mod control_endpoint;
pub mod conversations;
pub mod desktop_integration;
pub mod event_streams;
pub mod html;
pub mod live_web_ui;
pub mod mcp_server;
pub mod passwords;
pub mod preview_stream;
pub mod rate_history;
pub mod recent_log;
pub mod remote_api;
pub mod search_collector;
pub mod sessions;
pub mod settings_file;
pub mod stream_tokens;
pub mod trusted_proxies;
pub mod update_help;
pub mod web_app;
pub mod web_ui;
pub mod web_ui_settings;
