// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The clients that were downloading from us when njMule stopped, in a file of their own: they are called for a slot
//! again when it is back soon enough, before they ask again by themselves.

use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use crate::persist::atomic_files;
use crate::protocol::ed2k::hello::Hello;
use crate::protocol::io::{DecodeError, EncodeError, PacketReader, PacketWriter};
use crate::protocol::packet::opcodes::client;
use crate::protocol::packet::{Packet, protocol};

pub const FILE_NAME: &str = "uploadqueue.met";
/// Clients ask again after this long: those saved earlier do so by themselves.
pub const WINDOW: Duration = Duration::from_secs(29 * 60);

const MAGIC: [u8; 4] = *b"NJUQ";
const VERSION: u8 = 1;
const MAX_SLOTS: usize = 250;

/// A client that had a slot: where it listens, the file it was getting and what it said of itself.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedSlot {
    pub address: SocketAddr,
    pub file: [u8; 16],
    pub hello: Hello,
}

/// Saves the clients with a slot at `now_unix`; with none, an older file goes.
pub fn save(config_dir: &Path, slots: &[SavedSlot], now_unix: u64) -> io::Result<()> {
    let file = config_dir.join(FILE_NAME);
    if slots.is_empty() {
        return atomic_files::delete(&file);
    }
    let data = encode(slots, now_unix).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    atomic_files::write(&file, &data)
}

/// The clients saved within [`WINDOW`] before `now_unix`. The file goes: they are called once.
pub fn take(config_dir: &Path, now_unix: u64) -> Vec<SavedSlot> {
    let file = config_dir.join(FILE_NAME);
    let read =
        atomic_files::read(&file, |data| decode(data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)));
    let (saved_at, slots) = match read {
        Ok(saved) => saved,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            tracing::warn!("Cannot read {}: {e}", file.display());
            return Vec::new();
        }
    };
    for old in [file.clone(), atomic_files::bak_path(&file)] {
        if let Err(e) = atomic_files::delete(&old) {
            tracing::warn!("Cannot delete {}: {e}", old.display());
        }
    }
    let recent = now_unix.checked_sub(saved_at).is_some_and(|age| age <= WINDOW.as_secs());
    if recent { slots } else { Vec::new() }
}

fn encode(slots: &[SavedSlot], now_unix: u64) -> Result<Vec<u8>, EncodeError> {
    let mut out = PacketWriter::new();
    let kept = slots.get(..MAX_SLOTS).unwrap_or(slots);
    out.bytes(&MAGIC).u8(VERSION).u64(now_unix).count16(kept.len())?;
    for slot in kept {
        let hello = slot.hello.encode(true)?;
        let ip = match slot.address.ip() {
            IpAddr::V4(ip) => ip.to_ipv6_mapped(),
            IpAddr::V6(ip) => ip,
        };
        out.bytes(&ip.octets()).u16(slot.address.port()).hash16(&slot.file);
        out.count16(hello.payload().len())?.bytes(hello.payload());
    }
    Ok(out.to_byte_array())
}

fn decode(data: &[u8]) -> Result<(u64, Vec<SavedSlot>), DecodeError> {
    let mut input = PacketReader::of(data);
    if input.bytes(MAGIC.len())? != MAGIC || input.u8()? != VERSION {
        return Err(DecodeError::new("not a file of upload slots"));
    }
    let saved_at = input.u64()?;
    let count = usize::from(input.u16()?);
    if count > MAX_SLOTS {
        return Err(DecodeError::new(format!("{count} upload slots")));
    }
    let mut slots = Vec::with_capacity(count);
    for _ in 0..count {
        let ip = Ipv6Addr::from(input.hash16()?).to_canonical();
        let port = input.u16()?;
        let file = input.hash16()?;
        let length = usize::from(input.u16()?);
        let hello = Hello::decode(&Packet::of(protocol::EDONKEY, client::HELLOANSWER, input.bytes(length)?.to_vec()))?;
        slots.push(SavedSlot { address: SocketAddr::new(ip, port), file, hello });
    }
    Ok((saved_at, slots))
}
