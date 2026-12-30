// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Linux notification area (system tray) via the freedesktop/KDE StatusNotifierItem and Canonical
//! dbusmenu protocols over D-Bus (`ksni`), requiring no external C `libayatana-appindicator` library
//! on the host or inside Flatpak.

use serde::Deserialize;
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(target_os = "linux")]
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
use tauri::{AppHandle, Manager};

/// The localized labels shown in the Linux D-Bus tray menu, sent by the interface in its language.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayMenuTexts {
    pub show: String,
    pub minimule: String,
    pub full_speed: String,
    pub slow_down: String,
    pub connect: String,
    pub disconnect: String,
    pub options: String,
    pub quit: String,
}

impl Default for TrayMenuTexts {
    fn default() -> Self {
        Self {
            show: "Show njMule".into(),
            minimule: "MiniMule".into(),
            full_speed: "Full speed".into(),
            slow_down: "Slow down".into(),
            connect: "Connect".into(),
            disconnect: "Disconnect".into(),
            options: "Options".into(),
            quit: "Quit njMule".into(),
        }
    }
}

/// The state the Linux tray icon and its D-Bus menu show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraySnapshot {
    pub tooltip: String,
    pub state_line: String,
    pub connected: bool,
    pub texts: TrayMenuTexts,
}

impl Default for TraySnapshot {
    fn default() -> Self {
        Self { tooltip: "njMule".into(), state_line: String::new(), connected: false, texts: TrayMenuTexts::default() }
    }
}

/// Converts raw RGBA8888 pixels (as Tauri stores window icons) to ARGB32 in network byte order, as
/// `org.kde.StatusNotifierItem.IconPixmap` expects.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub fn rgba_to_argb(width: u32, height: u32, rgba: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let w = i32::try_from(width).ok().filter(|&v| v > 0)?;
    let h = i32::try_from(height).ok().filter(|&v| v > 0)?;
    let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    let mut argb = rgba.to_vec();
    for pixel in argb.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    Some((w, h, argb))
}

/// Doubles underscores so `com.canonical.dbusmenu` displays them literally instead of treating them
/// as keyboard mnemonic markers.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub fn escape_mnemonic(text: &str) -> String {
    text.replace('_', "__")
}

/// Returns the menu action label for the connect/disconnect toggle based on the current state.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub fn connect_label(snapshot: &TraySnapshot) -> &str {
    if snapshot.connected {
        &snapshot.texts.disconnect
    } else {
        &snapshot.texts.connect
    }
}

/// Whether this process runs inside a Flatpak sandbox, where owning arbitrary D-Bus well-known names
/// (`org.kde.StatusNotifierItem-<pid>-<n>`) is denied by the sandbox proxy.
#[cfg(target_os = "linux")]
fn is_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists()
}

/// Whether a StatusNotifierItem host (KDE Plasma, Ubuntu/GNOME AppIndicator, XFCE, Cinnamon, Waybar,
/// etc.) is currently active on the session D-Bus.
#[cfg(target_os = "linux")]
pub async fn available() -> bool {
    let Ok(conn) = zbus::Connection::session().await else {
        return false;
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(&conn).await else {
        return false;
    };
    let Ok(watcher_name) = zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher") else {
        return false;
    };
    if !dbus.name_has_owner(watcher_name).await.unwrap_or(false) {
        return false;
    }
    let Ok(proxy) = zbus::Proxy::new(
        &conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    )
    .await
    else {
        return false;
    };
    proxy.get_property::<bool>("IsStatusNotifierHostRegistered").await.unwrap_or(false)
}

#[cfg(target_os = "linux")]
struct NjMuleTray {
    app: AppHandle,
    icon: Vec<ksni::Icon>,
    snapshot: TraySnapshot,
    active: Arc<Mutex<Option<ksni::Handle<Self>>>>,
}

#[cfg(target_os = "linux")]
impl ksni::Tray for NjMuleTray {
    fn id(&self) -> String {
        std::env::var("FLATPAK_ID").unwrap_or_else(|_| crate::APP_USER_MODEL_ID.into())
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn title(&self) -> String {
        "njMule".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            icon_name: String::new(),
            icon_pixmap: self.icon.clone(),
            title: "njMule".into(),
            description: self.snapshot.tooltip.clone(),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        let Some(window) = self.app.get_webview_window("main") else {
            return;
        };
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if visible && !minimized {
            let _ = window.hide();
        } else {
            crate::show_window(&self.app);
        }
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        crate::open_popup(&self.app, crate::MINIMULE, crate::Place::Corner);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        let mut items = Vec::with_capacity(11);
        if !self.snapshot.state_line.is_empty() {
            items.push(MenuItem::Standard(StandardItem {
                label: escape_mnemonic(&self.snapshot.state_line),
                enabled: false,
                ..Default::default()
            }));
            items.push(MenuItem::Separator);
        }
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.show),
            activate: Box::new(|this: &mut Self, _| crate::show_window(&this.app)),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.minimule),
            activate: Box::new(|this: &mut Self, _| {
                crate::open_popup(&this.app, crate::MINIMULE, crate::Place::Corner)
            }),
            ..Default::default()
        }));
        items.push(MenuItem::Separator);
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.full_speed),
            activate: Box::new(|this: &mut Self, _| crate::tray_chosen(&this.app, "full-speed")),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.slow_down),
            activate: Box::new(|this: &mut Self, _| crate::tray_chosen(&this.app, "slow-down")),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(connect_label(&self.snapshot)),
            activate: Box::new(|this: &mut Self, _| crate::tray_chosen(&this.app, "connect")),
            ..Default::default()
        }));
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.options),
            activate: Box::new(|this: &mut Self, _| crate::tray_chosen(&this.app, "options")),
            ..Default::default()
        }));
        items.push(MenuItem::Separator);
        items.push(MenuItem::Standard(StandardItem {
            label: escape_mnemonic(&self.snapshot.texts.quit),
            activate: Box::new(|this: &mut Self, _| crate::tray_chosen(&this.app, "quit")),
            ..Default::default()
        }));
        items
    }

    fn tray_unavailable(&self, _reason: ksni::Error) -> bool {
        // Never leave the main window unreachable if the desktop's tray host exits or is disabled.
        self.active.lock().unwrap().take();
        if self.app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true)) {
            crate::show_window(&self.app);
        }
        false
    }
}

/// Manages the lifecycle and state of njMule's Linux StatusNotifierItem tray icon.
#[cfg(target_os = "linux")]
#[derive(Default)]
pub struct LinuxTray {
    handle: Arc<Mutex<Option<ksni::Handle<NjMuleTray>>>>,
    snapshot: Mutex<TraySnapshot>,
    icon: Mutex<Vec<ksni::Icon>>,
}

#[cfg(target_os = "linux")]
impl LinuxTray {
    /// Captures the application's window icon once as an ARGB32 pixmap for the tray.
    pub fn load_icon(&self, app: &AppHandle) {
        if let Some(img) = app.default_window_icon() {
            if let Some((width, height, data)) = rgba_to_argb(img.width(), img.height(), img.rgba()) {
                *self.icon.lock().unwrap() = vec![ksni::Icon { width, height, data }];
            }
        }
    }

    /// Registers the tray icon on D-Bus if not already active; returns `true` when visible in a host.
    pub async fn ensure_shown(&self, app: &AppHandle) -> bool {
        if let Some(existing) = self.handle.lock().unwrap().clone() {
            if !existing.is_stopped() {
                return true;
            }
            self.handle.lock().unwrap().take();
        }
        let tray = NjMuleTray {
            app: app.clone(),
            icon: self.icon.lock().unwrap().clone(),
            snapshot: self.snapshot.lock().unwrap().clone(),
            active: self.handle.clone(),
        };
        use ksni::TrayMethods;
        match tray.disable_dbus_name(is_flatpak()).spawn().await {
            Ok(handle) => {
                *self.handle.lock().unwrap() = Some(handle);
                true
            }
            Err(_) => false,
        }
    }

    /// Removes the tray icon from D-Bus when active.
    pub async fn hide(&self) {
        let existing = self.handle.lock().unwrap().take();
        if let Some(handle) = existing {
            handle.shutdown().await;
        }
    }

    /// Updates tooltip, status line and connection state, propagating them to the live tray item.
    pub async fn update_state(&self, tooltip: String, state_line: String, connected: bool) {
        {
            let mut snap = self.snapshot.lock().unwrap();
            snap.tooltip = tooltip.clone();
            snap.state_line = state_line.clone();
            snap.connected = connected;
        }
        let handle = self.handle.lock().unwrap().clone();
        if let Some(handle) = handle {
            handle
                .update(move |tray| {
                    tray.snapshot.tooltip = tooltip;
                    tray.snapshot.state_line = state_line;
                    tray.snapshot.connected = connected;
                })
                .await;
        }
    }

    /// Updates the localized menu labels and propagates them to the live tray item.
    pub async fn update_texts(&self, texts: TrayMenuTexts) {
        self.snapshot.lock().unwrap().texts = texts.clone();
        let handle = self.handle.lock().unwrap().clone();
        if let Some(handle) = handle {
            handle
                .update(move |tray| {
                    tray.snapshot.texts = texts;
                })
                .await;
        }
    }

    /// Shuts down the tray icon cleanly on application exit.
    pub fn shutdown_on_exit(&self) {
        let existing = self.handle.lock().unwrap().take();
        if let Some(handle) = existing {
            tauri::async_runtime::block_on(handle.shutdown());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_convert_rgba_pixels_to_network_order_argb() {
        let rgba = [0x11, 0x22, 0x33, 0xff, 0xaa, 0xbb, 0xcc, 0x80];
        let converted = rgba_to_argb(2, 1, &rgba);
        then_argb_matches(converted, Some((2, 1, vec![0xff, 0x11, 0x22, 0x33, 0x80, 0xaa, 0xbb, 0xcc])));
    }

    #[test]
    fn should_reject_invalid_icon_dimensions_or_length() {
        then_argb_matches(rgba_to_argb(0, 1, &[]), None);
        then_argb_matches(rgba_to_argb(2, 2, &[0u8; 4]), None);
    }

    #[test]
    fn should_escape_underscores_for_dbusmenu_labels() {
        let escaped = escape_mnemonic("nj_Mule_tray");
        assert_eq!(escaped, "nj__Mule__tray");
    }

    #[test]
    fn should_switch_connect_label_when_connected() {
        let mut snapshot = TraySnapshot::default();
        assert_eq!(connect_label(&snapshot), "Connect");
        snapshot.connected = true;
        assert_eq!(connect_label(&snapshot), "Disconnect");
    }

    fn then_argb_matches(actual: Option<(i32, i32, Vec<u8>)>, expected: Option<(i32, i32, Vec<u8>)>) {
        assert_eq!(actual, expected);
    }
}
