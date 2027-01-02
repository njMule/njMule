// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `ed3k` protocol, wire version 1 (opt-in, off by default). From the wire up:
//! - [`identity`], [`merkle`]: node keys and IDs, the BLAKE3 tree of a file.
//! - [`obfs`], [`transport`], [`wire`]: obfuscated datagrams, budgets and links, frames and messages.
//! - [`node`]: QUIC connections with other nodes over one UDP port, and [`exchange`]s on them.
//! - [`kad`], [`nat`]: the routing table, and how other nodes see us.
//! - [`relay`], [`punch`]: reaching nodes behind routers, and being reached there.
//! - [`index`]: nodes that hold records as a server does, asked besides the Kad network.
//! - [`transfer`], [`coexistence`]: file transfers, and downloads shared with eD2K.
//! - [`session`]: the running node in the engine.

use std::sync::{Mutex, MutexGuard, PoisonError};

pub mod bootstrap;
pub mod coexistence;
pub mod dht;
pub mod download;
pub mod exchange;
pub mod host;
pub mod identity;
pub mod index;
pub mod kad;
pub mod limit;
pub mod links;
pub mod lookup;
pub mod merkle;
pub mod nat;
pub mod node;
pub mod obfs;
pub mod pairs;
pub mod publish;
pub mod punch;
pub mod reach;
pub mod records;
pub mod relay;
pub mod search;
pub mod session;
pub mod shares;
pub mod socket;
pub mod tls;
pub mod transfer;
pub mod transport;
pub mod upload;
pub mod wire;

// A panic elsewhere leaves our state usable: every change to it is whole.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
