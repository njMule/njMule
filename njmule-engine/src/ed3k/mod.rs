// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Core implementation of the `ed3k` wire version 1 protocol (opt-in, off by default):
//! - Ed25519 node identity, persistent `node.key`, IP-bound `RoutingId` (CRC32C), and §14.2 derived eD2K user hashes
//!   ([`identity`]).
//! - BLAKE3 256 KiB block Merkle tree, per-block verification, and range proof generation/verification ([`merkle`]).
//! - `quic-obfs` salted BLAKE3 XOF datagram obfuscation, handshake fragmentation, and §14.1 eD2K UDP demultiplexing
//!   ([`obfs`]).
//! - Normative Protobuf wire messages, varint framing, and bounded zstd compression ([`wire`]).
//! - QUIC `ed3k/1` transport profile constants, connection budgets, and `ed3k:` URI helpers ([`transport`]).

pub mod identity;
pub mod merkle;
pub mod obfs;
pub mod transport;
pub mod wire;
