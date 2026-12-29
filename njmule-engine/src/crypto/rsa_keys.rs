// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! DER encodings of RSA keys: public keys as X.509 SubjectPublicKeyInfo (what peers exchange, at most 80 bytes for
//! network keys), private keys as PKCS#8; the bare PKCS#1 forms are read too. Key files hold the DER in Base64.

use std::io;
use std::path::Path;
use std::sync::LazyLock;

use ::rsa::pkcs1::{self, DecodeRsaPrivateKey, RsaPublicKeyRef};
use ::rsa::pkcs8::der::{Decode, asn1::Null};
use ::rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, SubjectPublicKeyInfoRef};
use ::rsa::traits::PublicKeyParts;
use ::rsa::{BoxedUint, PrivateKey as RsaPrivateKey, PublicKey as RsaPublicKey};
use crypto_bigint::{ConcatenatingMul, Gcd, Resize};
use crypto_primes::{Flavor, is_prime};

use crate::crypto::rsa::{PrivateKey, PublicKey};
use crate::persist::atomic_files;
use crate::protocol::io::DecodeError;

/// Largest public key a peer may send.
pub const MAX_PUBLIC_KEY_SIZE: usize = 80;

const MIN_KEY_BITS: usize = 2;
const MAX_KEY_BITS: usize = 4096;
const MAX_ENCODED_SIZE: usize = 4096;
const BASE64_LINE: usize = 72;
// The primes below this make the product a modulus may share no factor with.
const SMALL_PRIMES_BELOW: u32 = 752;

static SMALL_PRIMES: LazyLock<BoxedUint> = LazyLock::new(small_primes);

pub fn encode_public(key: &PublicKey) -> Vec<u8> {
    key.inner().to_public_key_der().map(|der| der.as_bytes().to_vec()).unwrap_or_default()
}

/// Decodes a SubjectPublicKeyInfo or a bare PKCS#1 RSAPublicKey, of a key a signature check can use.
pub fn decode_public(der: &[u8]) -> Result<PublicKey, DecodeError> {
    check_size(der)?;
    let pkcs1_key = decode_spki_public(der)
        .or_else(|_| RsaPublicKeyRef::from_der(der))
        .map_err(|e| DecodeError::new(format!("malformed RSA key: {e}")))?;
    let n = uint_from_be_bytes(pkcs1_key.modulus.as_bytes())?;
    let e = uint_from_be_bytes(pkcs1_key.public_exponent.as_bytes())?;
    // Peer network keys are 384 bits (below `PublicKey::MIN_SIZE`), so pass explicit bounds.
    let key = RsaPublicKey::new_with_size_limits(n, e, MIN_KEY_BITS..=MAX_KEY_BITS)
        .map_err(|e| DecodeError::new(format!("malformed RSA key: {e}")))?;
    // What the signature check refuses besides: moduli that are prime or have small factors.
    if is_prime(Flavor::Any, key.n().as_ref()) || key.n().gcd_vartime(&SMALL_PRIMES).as_ref() != &BoxedUint::one() {
        return Err(DecodeError::new("implausible RSA public key"));
    }
    Ok(PublicKey::of(key))
}

pub fn encode_private(key: &PrivateKey) -> Vec<u8> {
    key.inner().to_pkcs8_der().map(|der| der.as_bytes().to_vec()).unwrap_or_default()
}

/// Decodes a PKCS#8 PrivateKeyInfo or a PKCS#1 RSAPrivateKey.
pub fn decode_private(der: &[u8]) -> Result<PrivateKey, DecodeError> {
    check_size(der)?;
    let key = RsaPrivateKey::from_pkcs8_der(der)
        .or_else(|_| RsaPrivateKey::from_pkcs1_der(der))
        .map_err(|e| DecodeError::new(format!("malformed RSA key: {e}")))?;
    if key.n().bit_width() as usize > MAX_KEY_BITS {
        return Err(DecodeError::new("implausible RSA private key"));
    }
    Ok(PrivateKey::of(key))
}

/// Reads a Base64 key file such as `cryptkey.dat`; line breaks are ignored.
pub fn read_key_file(file: &Path) -> io::Result<PrivateKey> {
    let text: String = std::fs::read_to_string(file)?.chars().filter(|c| !c.is_whitespace()).collect();
    let der = data_encoding::BASE64.decode(text.as_bytes()).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, format!("key file is not Base64: {}", file.display()))
    })?;
    decode_private(&der).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Writes the key as Base64 in lines of 72 characters, each ended, crash-safely and for its owner only.
pub fn write_key_file(file: &Path, key: &PrivateKey) -> io::Result<()> {
    let encoded = data_encoding::BASE64.encode(&encode_private(key));
    let mut text = String::with_capacity(encoded.len().saturating_mul(2));
    for line in encoded.as_bytes().chunks(BASE64_LINE) {
        text.push_str(std::str::from_utf8(line).unwrap_or_default());
        text.push('\n');
    }
    atomic_files::write_secret(file, text.as_bytes())
}

// The parser reads only from the slice: lengths inside the DER cannot make it allocate more.
fn check_size(der: &[u8]) -> Result<(), DecodeError> {
    if der.len() > MAX_ENCODED_SIZE {
        return Err(DecodeError::new(format!("RSA key of {} bytes is too large", der.len())));
    }
    Ok(())
}

fn decode_spki_public(der: &[u8]) -> Result<RsaPublicKeyRef<'_>, ::rsa::pkcs8::der::Error> {
    let spki = SubjectPublicKeyInfoRef::from_der(der)?;
    if spki.algorithm.oid != pkcs1::ALGORITHM_OID || spki.algorithm.parameters_any().ok() != Some(Null.into()) {
        return Err(::rsa::pkcs8::der::ErrorKind::Value { tag: ::rsa::pkcs8::der::Tag::ObjectIdentifier }.into());
    }
    let bytes = spki
        .subject_public_key
        .as_bytes()
        .ok_or(::rsa::pkcs8::der::ErrorKind::Value { tag: ::rsa::pkcs8::der::Tag::BitString })?;
    RsaPublicKeyRef::from_der(bytes)
}

fn uint_from_be_bytes(bytes: &[u8]) -> Result<BoxedUint, DecodeError> {
    let bits = u32::try_from(bytes.len())
        .ok()
        .and_then(|len| len.checked_mul(8))
        .ok_or_else(|| DecodeError::new("malformed RSA key"))?;
    BoxedUint::from_be_slice(bytes, bits).map_err(|_| DecodeError::new("malformed RSA key"))
}

// The product of the odd primes below SMALL_PRIMES_BELOW.
fn small_primes() -> BoxedUint {
    (3..SMALL_PRIMES_BELOW)
        .step_by(2)
        .filter(|n| (3..*n).step_by(2).take_while(|d| d.saturating_mul(*d) <= *n).all(|d| n.checked_rem(d) != Some(0)))
        .fold(BoxedUint::one(), |acc, p| {
            let next = acc.concatenating_mul(&BoxedUint::from(p));
            let bits = next.bit_width_vartime().max(1);
            next.resize_unchecked(bits)
        })
}
