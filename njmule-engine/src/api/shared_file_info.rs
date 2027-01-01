// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A file we share, as the front ends list it.

use std::path::PathBuf;

use crate::api::ed2k_link::FileLink;
use crate::api::upload_priority::UploadPriority;
use crate::files::container_sniffer::ContainerVerdict;
use crate::upload::power_share::PowerShareFileMode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFileInfo {
    pub hash: [u8; 16],
    pub name: String,
    pub size: u64,
    pub path: PathBuf,
    pub priority: UploadPriority,
    pub power_share: PowerShareFileMode,
    pub power_share_active: bool,
    pub complete_sources: Option<u32>,
    /// Whether what the file holds fits its name.
    pub container_verdict: ContainerVerdict,
    pub statistics: Statistics,
    /// Shared on its own rather than through an incoming or shared folder.
    pub individual: bool,
    /// Can be unshared (outside the incoming folders).
    pub unshareable: bool,
}

impl SharedFileInfo {
    pub fn link(&self) -> FileLink {
        FileLink {
            name: self.name.clone(),
            size: self.size,
            hash: self.hash,
            aich_hash: None,
            part_hashes: Vec::new(),
            sources: Vec::new(),
            http_sources: Vec::new(),
        }
    }
}

/// How often a file was asked for, how many of those asks got a slot and how many bytes of it went out: in this run,
/// and in all as `known.met` keeps it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Statistics {
    pub requests: u64,
    pub accepted: u64,
    pub transferred: u64,
    pub total_requests: u64,
    pub total_accepted: u64,
    pub total_transferred: u64,
}
