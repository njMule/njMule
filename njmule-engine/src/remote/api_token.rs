// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret callers of the remote-control API send as a bearer token, kept in `api-token` of the config folder,
//! readable by its owner only where the file system can say so. A command line on the same computer reads it from
//! there; other computers are given it by the user.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use rand::Rng;
use subtle::ConstantTimeEq;

use crate::persist::atomic_files;

pub const FILE_NAME: &str = "api-token";

const BYTES: usize = 32;
/// Shortest accepted API token (URL-safe ASCII characters).
pub const MIN_LENGTH: usize = 32;
/// Longest accepted API token.
pub const MAX_LENGTH: usize = 128;

/// Whether `text` is a well-formed API token: [`MIN_LENGTH`] to [`MAX_LENGTH`] URL-safe ASCII characters
/// (`A-Z`, `a-z`, `0-9`, `-`, `_`).
pub fn is_valid(text: &str) -> bool {
    text.len() >= MIN_LENGTH
        && text.len() <= MAX_LENGTH
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The token kept in `config`, if there is a well-formed one.
pub fn load(config: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(config.join(FILE_NAME)) {
        Ok(text) => {
            let text = text.trim();
            Ok(is_valid(text).then(|| text.to_owned()))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The token, made when there is none yet.
pub fn load_or_create(config: &Path) -> io::Result<String> {
    match load(config)? {
        Some(token) => Ok(token),
        None => renew(config),
    }
}

/// Saves `token` in `config`, readable by its owner only where the file system supports it.
pub fn save(config: &Path, token: &str) -> io::Result<()> {
    if !is_valid(token) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("API token must be {MIN_LENGTH} to {MAX_LENGTH} characters of A-Z, a-z, 0-9, '-' or '_'"),
        ));
    }
    atomic_files::write_with(&config.join(FILE_NAME), false, true, |out| out.write_all(format!("{token}\n").as_bytes()))
}

/// Replaces the token: whoever holds the old one is refused from now on.
pub fn renew(config: &Path) -> io::Result<String> {
    let mut secret = [0u8; BYTES];
    rand::rng().fill_bytes(&mut secret);
    let token = data_encoding::BASE64URL_NOPAD.encode(&secret);
    save(config, &token)?;
    Ok(token)
}

/// Whether `given` is `token`, compared in constant time.
pub fn matches(token: &str, given: &str) -> bool {
    bool::from(token.as_bytes().ct_eq(given.as_bytes()))
}
