// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! server.met tag ids; `users` and `files` are string names.

pub const SERVERNAME: u8 = 0x01;
pub const DESCRIPTION: u8 = 0x0B;
pub const PING: u8 = 0x0C;
pub const FAIL: u8 = 0x0D;
pub const PREFERENCE: u8 = 0x0E;
pub const PORT: u8 = 0x0F;
pub const IP: u8 = 0x10;
pub const DYNIP: u8 = 0x85;
pub const MAXUSERS: u8 = 0x87;
pub const SOFTFILES: u8 = 0x88;
pub const HARDFILES: u8 = 0x89;
pub const LASTPING: u8 = 0x90;
pub const VERSION: u8 = 0x91;
pub const UDPFLAGS: u8 = 0x92;
pub const AUXPORTSLIST: u8 = 0x93;
pub const LOWIDUSERS: u8 = 0x94;
pub const UDPKEY: u8 = 0x95;
pub const UDPKEYIP: u8 = 0x96;
pub const TCPPORTOBFUSCATION: u8 = 0x97;
pub const UDPPORTOBFUSCATION: u8 = 0x98;
/// Server requires HMAC-SHA256 proof in `SERVER_NATT_KEEPALIVE` (`0x9F`) when set to 1.
pub const NATT_PROOF: u8 = 0xA9;
/// The UDP port of the server's `PR_NAT` registry.
pub const NAT_PORT: u8 = 0x9D;
/// 16-byte server-issued token authenticating `SERVER_NATT_KEEPALIVE` (`0x9F`) datagrams.
pub const NATT_TOKEN: u8 = 0xAC;

/// The `ed3k:node` link of the index node a server runs.
pub const ED3K: u8 = 0xE3;

pub const USERS: &[u8] = b"users";
pub const FILES: &[u8] = b"files";
