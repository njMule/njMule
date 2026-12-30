// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! RSA keys and RSASSA-PKCS1-v1_5 signatures with SHA-1, as secure identification uses them, on the `rsa` crate.

use ::rsa::traits::PublicKeyParts;
use rand::rngs::SysRng;
use sha1::Sha1;
use sha2::Sha256;

/// Key size used on the eD2K network.
pub const NETWORK_KEY_BITS: usize = 384;

/// A public key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey {
    key: ::rsa::PublicKey,
}

impl PublicKey {
    pub(crate) fn of(key: ::rsa::PublicKey) -> Self {
        Self { key }
    }

    pub(crate) fn inner(&self) -> &::rsa::PublicKey {
        &self.key
    }

    /// The modulus, big-endian, without leading zeros.
    pub fn modulus(&self) -> Vec<u8> {
        self.key.n_bytes().into_vec()
    }

    pub fn exponent(&self) -> u64 {
        self.key.e_bytes().iter().fold(0u64, |sum, byte| sum.wrapping_shl(8) | u64::from(*byte))
    }

    pub fn modulus_bits(&self) -> usize {
        self.key.n().bit_width() as usize
    }

    /// The size of a signature: the bytes of the modulus.
    pub fn size_bytes(&self) -> usize {
        self.key.size()
    }
}

/// A private key with its CRT parameters.
#[derive(Clone, PartialEq, Eq)]
pub struct PrivateKey {
    key: ::rsa::PrivateKey,
}

impl std::fmt::Debug for PrivateKey {
    // Nothing secret in logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PrivateKey[{} bits]", self.key.n().bit_width())
    }
}

impl PrivateKey {
    pub(crate) fn of(key: ::rsa::PrivateKey) -> Self {
        Self { key }
    }

    pub(crate) fn inner(&self) -> &::rsa::PrivateKey {
        &self.key
    }

    pub fn public_key(&self) -> PublicKey {
        PublicKey { key: self.key.to_public_key() }
    }
}

/// A new key of `bits`, with the public exponent 65537, from the system's random source.
pub fn generate(bits: usize) -> Result<PrivateKey, String> {
    // Secure identification fixes 384-bit keys, below `rsa`'s 1024-bit default minimum.
    ::rsa::PrivateKey::new_unchecked(&mut SysRng, bits).map(PrivateKey::of).map_err(|e| e.to_string())
}

/// RSASSA-PKCS1-v1_5 with SHA-1; the signature has the size of the modulus. Blinded, so that its timing tells
/// nothing of the key.
pub fn sign(key: &PrivateKey, message: &[u8]) -> Result<Vec<u8>, String> {
    key.key.pkcs1v15_sign::<Sha1>(message).map_err(|e| e.to_string())
}

/// Whether `signature` is `key`'s of `message`; a signature of another size is refused at once.
pub fn verify(key: &PublicKey, message: &[u8], signature: &[u8]) -> bool {
    signature.len() == key.size_bytes() && key.key.pkcs1v15_verify::<Sha1>(message, signature).is_ok()
}

/// Whether `signature` is `key`'s RSASSA-PKCS1-v1_5 SHA-256 signature of `message`.
pub fn verify_sha256(key: &PublicKey, message: &[u8], signature: &[u8]) -> bool {
    signature.len() == key.size_bytes() && key.key.pkcs1v15_verify::<Sha256>(message, signature).is_ok()
}
