// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Takes njMule's version from `VERSION`, its single source, so that peers and the API see the version of
//! the release this engine belongs to; on Windows it also becomes the executable's version information.

use std::fs;

const ICON: &str = "../branding/generated/njmule.ico";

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
        // The Visual C++ runtime goes into the executable: Windows has the Universal CRT, not always vcruntime140.dll.
        static_vcruntime::metabuild();
    }
    Ok(())
}

/// Links the icon and the version information into `njmule.exe`. Windows Installer replaces a versioned file only with
/// a newer versioned one: an upgrade to an executable without version information skips it, then removing the
/// previous version deletes the old one.
fn windows_resources(version: &str) -> Result<(), String> {
    println!("cargo::rerun-if-changed={ICON}");
    let icon = dunce::canonicalize(ICON).map_err(|e| format!("{ICON}: {e}"))?;
    // The numbers of 1.2.3-beta.1 are 1, 2 and 3: a file version has no pre-release part.
    let mut numbers = version.split(['-', '+']).next().unwrap_or_default().split('.');
    let numeric = [48, 32, 16].iter().fold(0u64, |packed, shift| {
        let number: u16 = numbers.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        packed | (u64::from(number) << shift)
    });
    let copyright = "Copyright (C) 2026 Salvatore Coppola and the njMule contributors. GPL-3.0-or-later.";
    winresource::WindowsResource::new()
        .set_language(0x0409)
        .set_icon(&icon.to_string_lossy())
        .set_version_info(winresource::VersionInfo::FILEVERSION, numeric)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric)
        .set("FileVersion", version)
        .set("ProductVersion", version)
        .set("ProductName", "njMule")
        .set("FileDescription", "njMule")
        .set("CompanyName", "njMule")
        .set("InternalName", "njmule")
        .set("OriginalFilename", "njmule.exe")
        .set("LegalCopyright", copyright)
        .compile_for("njmule")
        .map_err(|e| format!("cannot embed the Windows resources: {e}"))
}
