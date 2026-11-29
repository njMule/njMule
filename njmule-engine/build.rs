// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Takes njMule's version from `VERSION`, its single source, so that peers and the API see the version of
//! the release this engine belongs to; on Windows it also becomes the executable's version information.

use std::fs;
use std::path::Path;

const RESOURCES: &str = "../packaging/windows/njmule.rc";
const ICONS: &str = "../branding/generated";

fn main() -> Result<(), String> {
    let file = "../VERSION";
    println!("cargo::rerun-if-changed={file}");
    println!("cargo::rerun-if-changed=../njmule-ui/build/shipped");
    println!("cargo::rerun-if-env-changed=NJMULE_VERSION");
    let override_version = std::env::var("NJMULE_VERSION").ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let version = override_version.unwrap_or_else(|| {
        fs::read_to_string(file)
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|version| !version.is_empty())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned())
    });
    println!("cargo::rustc-env=NJMULE_VERSION={version}");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        windows_resources(&version)?;
    }
    Ok(())
}

/// Links the icon and the version information into `njmule.exe`. Windows Installer replaces a versioned file only with
/// a newer versioned one: an upgrade to an executable without version information skips it, then removing the
/// previous version deletes the old one.
fn windows_resources(version: &str) -> Result<(), String> {
    println!("cargo::rerun-if-changed={RESOURCES}");
    println!("cargo::rerun-if-changed={ICONS}/njmule.ico");
    let out = std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR: {e}"))?;
    let text = fs::read_to_string(RESOURCES).map_err(|e| format!("{RESOURCES}: {e}"))?;
    let rendered = Path::new(&out).join("njmule.rc");
    fs::write(&rendered, text.replace("${project.version}", version))
        .map_err(|e| format!("{}: {e}", rendered.display()))?;
    let icons = dunce::canonicalize(ICONS).map_err(|e| format!("{ICONS}: {e}"))?;
    // The numbers of 1.2.3-beta.1 are 1, 2 and 3: a file version has no pre-release part.
    let mut numbers = version.split(['-', '+']).next().unwrap_or_default().split('.');
    let macros = ["NJ_MAJOR", "NJ_MINOR", "NJ_PATCH"].map(|name| {
        let number: u16 = numbers.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        format!("{name}={number}")
    });
    embed_resource::compile_for(&rendered, ["njmule"], embed_resource::ParamsMacrosAndIncludeDirs(macros, [icons]))
        .manifest_required()
        .map_err(|e| format!("cannot embed the Windows resources: {e}"))
}
