// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parser, writer and RSA signature verification for `.emulecollection` files (both text and
//! binary v1/v2 formats), compatible with standard eD2K collections.

use std::collections::HashSet;
use std::path::Path;
use std::{fs, io};

use md5::{Digest, Md5};

use crate::api::ed2k_link::{self, FileLink};
use crate::crypto::rsa::{self, PrivateKey};
use crate::crypto::rsa_keys;
use crate::protocol::io::{PacketReader, PacketWriter, StringEncoding};
use crate::protocol::tag::{Ed2kTagFormat, Tag, TagName, file_tag, tag_codec};

/// Standard file extension for eD2K collections.
pub const EXTENSION: &str = ".emulecollection";
/// File name of the local RSA collection-signing key in the configuration folder.
pub const KEY_FILE_NAME: &str = "collectioncryptkey.dat";
/// Key size in bits used for collection signing keys.
pub const COLLECTION_KEY_BITS: usize = 1024;
/// Binary collection format v1 (32-bit file sizes).
pub const VERSION_1: u32 = 0x01;
/// Binary collection format v2 (64-bit file sizes).
pub const VERSION_2: u32 = 0x02;

const MAX_HEADER_TAGS: usize = 64;
const MAX_FILE_TAGS: usize = 128;
const MAX_COLLECTION_FILES: usize = 50_000;

/// Verification status of a collection's optional RSA author signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureStatus {
    Unsigned,
    Valid,
    Invalid,
}

impl SignatureStatus {
    pub fn name(self) -> &'static str {
        match self {
            Self::Unsigned => "unsigned",
            Self::Valid => "valid",
            Self::Invalid => "invalid",
        }
    }
}

/// One file entry inside an `.emulecollection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionFile {
    pub hash: [u8; 16],
    pub size: u64,
    pub name: String,
    pub file_type: Option<String>,
    pub aich_hash: Option<[u8; 20]>,
    pub comment: Option<String>,
    pub rating: u32,
}

impl CollectionFile {
    pub fn from_link(link: &FileLink) -> Self {
        Self {
            hash: link.hash,
            size: link.size,
            name: link.name.clone(),
            file_type: None,
            aich_hash: link.aich_hash,
            comment: None,
            rating: 0,
        }
    }

    pub fn to_link(&self) -> Result<FileLink, ed2k_link::InvalidLink> {
        FileLink::new(self.name.clone(), self.size, self.hash, self.aich_hash, Vec::new(), Vec::new(), Vec::new())
    }
}

/// The largest collection file read.
pub const MAX_FILE_BYTES: usize = 8 << 20;

/// Parsed or newly created `.emulecollection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    pub text_format: bool,
    pub author_name: Option<String>,
    pub author_key_hash: Option<String>,
    pub signature: SignatureStatus,
    pub files: Vec<CollectionFile>,
}

/// Returns true when `name` ends with `.emulecollection` (case-insensitive).
pub fn has_collection_extension(name: &str) -> bool {
    name.len() > EXTENSION.len()
        && name.get(name.len().saturating_sub(EXTENSION.len())..).is_some_and(|s| s.eq_ignore_ascii_case(EXTENSION))
}

/// Strips a trailing `.emulecollection` suffix (case-insensitive) for display or category naming.
pub fn display_name(file_name: &str) -> String {
    let trimmed = file_name.trim();
    if has_collection_extension(trimmed) {
        trimmed.get(..trimmed.len().saturating_sub(EXTENSION.len())).unwrap_or(trimmed).to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Loads `collectioncryptkey.dat` from `config_dir`, generating a fresh 1024-bit RSA key pair if absent.
pub fn load_or_create_key(config_dir: &Path) -> io::Result<PrivateKey> {
    let file = config_dir.join(KEY_FILE_NAME);
    if file.exists() {
        return rsa_keys::read_key_file(&file);
    }
    let key = rsa::generate(COLLECTION_KEY_BITS).map_err(io::Error::other)?;
    rsa_keys::write_key_file(&file, &key)?;
    Ok(key)
}

/// Uppercase MD5 hex fingerprint of an author's DER-encoded public key.
pub fn author_key_hash(public_key_der: &[u8]) -> String {
    let digest = Md5::digest(public_key_der);
    data_encoding::HEXUPPER.encode(&digest)
}

impl Collection {
    /// Parses a binary (v1/v2) or text `.emulecollection` payload.
    /// Reads the collection of a file, up to [`MAX_FILE_BYTES`].
    pub fn open(path: &Path) -> Result<Self, String> {
        let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
        if size > MAX_FILE_BYTES as u64 {
            return Err(format!("it is larger than {} MiB", MAX_FILE_BYTES >> 20));
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        Self::parse(&bytes, &path.file_stem().unwrap_or_default().to_string_lossy())
    }

    pub fn parse(bytes: &[u8], fallback_name: &str) -> Result<Self, String> {
        if let Some(binary) = try_parse_binary(bytes)? {
            if binary.files.is_empty() {
                return Err("collection contains no valid file entries".to_owned());
            }
            return Ok(binary);
        }
        parse_text(bytes, fallback_name)
    }

    /// Encodes the collection as newline-separated `ed2k://|file|...` links.
    pub fn encode_text(&self) -> Result<Vec<u8>, String> {
        let mut out = String::new();
        for file in &self.files {
            let link = file.to_link().map_err(|e| format!("invalid file entry {}: {e}", file.name))?;
            out.push_str(&link.to_uri());
            out.push('\n');
        }
        Ok(out.into_bytes())
    }

    /// Encodes the collection in binary v1 or v2 format, optionally signing it with `author`.
    pub fn encode_binary(&self, author: Option<(&str, &PrivateKey)>) -> Result<Vec<u8>, String> {
        let needs_v2 = self.files.iter().any(|f| f.size > u64::from(u32::MAX));
        let version = if needs_v2 { VERSION_2 } else { VERSION_1 };

        let mut writer = PacketWriter::new();
        writer.u32(version);

        let mut header_tags = vec![Tag::String { name: TagName::id(file_tag::FILENAME), value: self.name.clone() }];
        if let Some((author_name, key)) = author {
            let pub_der = rsa_keys::encode_public(&key.public_key());
            header_tags
                .push(Tag::String { name: TagName::id(file_tag::COLLECTIONAUTHOR), value: author_name.to_owned() });
            header_tags.push(Tag::Blob { name: TagName::id(file_tag::COLLECTIONAUTHORKEY), value: pub_der });
        }

        let header_count = u32::try_from(header_tags.len()).map_err(|_| "too many header tags".to_owned())?;
        writer.u32(header_count);
        tag_codec::write_ed2k_list(&mut writer, &header_tags, Ed2kTagFormat::New, StringEncoding::Utf8)
            .map_err(|e| e.to_string())?;

        let file_count = u32::try_from(self.files.len()).map_err(|_| "too many files in collection".to_owned())?;
        writer.u32(file_count);
        for file in &self.files {
            write_file_tags(&mut writer, file)?;
        }

        let mut payload = writer.into_byte_array();
        if let Some((_, key)) = author {
            let sig = rsa::sign(key, &payload).map_err(|e| format!("cannot sign collection: {e}"))?;
            payload.extend_from_slice(&sig);
        }
        Ok(payload)
    }
}

fn try_parse_binary(bytes: &[u8]) -> Result<Option<Collection>, String> {
    if bytes.len() < 8 {
        return Ok(None);
    }
    let mut reader = PacketReader::of(bytes);
    let version = reader.u32().map_err(|e| e.to_string())?;
    if version != VERSION_1 && version != VERSION_2 {
        return Ok(None);
    }

    let header_count = reader.u32().map_err(|e| format!("malformed collection header: {e}"))?;
    let header_tags = tag_codec::read_ed2k_list(&mut reader, u64::from(header_count), MAX_HEADER_TAGS)
        .map_err(|e| format!("malformed collection header tags: {e}"))?;

    let mut name = String::new();
    let mut raw_author_name: Option<String> = None;
    let mut raw_author_key: Option<Vec<u8>> = None;
    for tag in header_tags {
        match tag.name().as_id() {
            Some(file_tag::FILENAME) => {
                if let Tag::String { value, .. } = tag {
                    name = value;
                }
            }
            Some(file_tag::COLLECTIONAUTHOR) => {
                if let Tag::String { value, .. } = tag
                    && !value.is_empty()
                {
                    raw_author_name = Some(value);
                }
            }
            Some(file_tag::COLLECTIONAUTHORKEY) => {
                if let Tag::Blob { value, .. } = tag
                    && !value.is_empty()
                {
                    raw_author_key = Some(value);
                }
            }
            _ => {}
        }
    }

    let file_count = usize::try_from(reader.u32().map_err(|e| format!("malformed collection file count: {e}"))?)
        .unwrap_or(0)
        .min(MAX_COLLECTION_FILES);

    let mut files = Vec::new();
    let mut seen_hashes = HashSet::new();
    let mut truncated = false;
    for _ in 0..file_count {
        match read_file_entry(&mut reader) {
            Ok(Some(entry)) => {
                if seen_hashes.insert(entry.hash) {
                    files.push(entry);
                }
            }
            Ok(None) => {}
            Err(_) => {
                truncated = true;
                break;
            }
        }
    }

    let signed_len = reader.position();
    let (signature, author_name, author_key_hash) = match raw_author_key {
        None => (SignatureStatus::Unsigned, None, None),
        Some(pub_der) => {
            let sig_bytes = bytes.get(signed_len..).unwrap_or_default();
            let signed_payload = bytes.get(..signed_len).unwrap_or_default();
            let valid = !truncated
                && !sig_bytes.is_empty()
                && rsa_keys::decode_public(&pub_der).is_ok_and(|key| {
                    rsa::verify(&key, signed_payload, sig_bytes) || rsa::verify_sha256(&key, signed_payload, sig_bytes)
                });
            if valid {
                (SignatureStatus::Valid, raw_author_name, Some(author_key_hash(&pub_der)))
            } else {
                (SignatureStatus::Invalid, None, None)
            }
        }
    };

    Ok(Some(Collection { name, text_format: false, author_name, author_key_hash, signature, files }))
}

fn read_file_entry(reader: &mut PacketReader<'_>) -> Result<Option<CollectionFile>, String> {
    let tag_count = reader.u32().map_err(|e| e.to_string())?;
    let tags = tag_codec::read_ed2k_list(reader, u64::from(tag_count), MAX_FILE_TAGS).map_err(|e| e.to_string())?;

    let mut hash: Option<[u8; 16]> = None;
    let mut size: u64 = 0;
    let mut name = String::new();
    let mut file_type: Option<String> = None;
    let mut aich_hash: Option<[u8; 20]> = None;
    let mut comment: Option<String> = None;
    let mut rating: u32 = 0;

    for tag in tags {
        match tag.name().as_id() {
            Some(file_tag::FILEHASH) => {
                if let Tag::Hash { value, .. } = tag {
                    hash = Some(value);
                }
            }
            Some(file_tag::FILESIZE) => {
                if let Tag::Int { value, .. } = tag {
                    size = value;
                }
            }
            Some(file_tag::FILENAME) => {
                if let Tag::String { value, .. } = tag {
                    name = value;
                }
            }
            Some(file_tag::FILETYPE) => {
                if let Tag::String { value, .. } = tag
                    && !value.is_empty()
                {
                    file_type = Some(value);
                }
            }
            Some(file_tag::AICH_HASH) => {
                if let Tag::String { value, .. } = tag
                    && let Ok(decoded) =
                        data_encoding::BASE32_NOPAD.decode(value.trim().to_ascii_uppercase().as_bytes())
                    && let Ok(arr) = <[u8; 20]>::try_from(decoded)
                {
                    aich_hash = Some(arr);
                }
            }
            Some(file_tag::FILECOMMENT) => {
                if let Tag::String { value, .. } = tag
                    && !value.is_empty()
                {
                    comment = Some(value);
                }
            }
            Some(file_tag::FILERATING) => {
                if let Tag::Int { value, .. } = tag {
                    rating = u32::try_from(value).unwrap_or(0);
                }
            }
            _ => {}
        }
    }

    let Some(hash) = hash else {
        return Ok(None);
    };
    if size == 0 || name.is_empty() {
        return Ok(None);
    }
    Ok(Some(CollectionFile { hash, size, name, file_type, aich_hash, comment, rating }))
}

fn write_file_tags(writer: &mut PacketWriter, file: &CollectionFile) -> Result<(), String> {
    let mut tags = vec![
        Tag::Hash { name: TagName::id(file_tag::FILEHASH), value: file.hash },
        Tag::Int { name: TagName::id(file_tag::FILESIZE), value: file.size },
        Tag::String { name: TagName::id(file_tag::FILENAME), value: file.name.clone() },
    ];
    if let Some(ft) = &file.file_type
        && !ft.is_empty()
    {
        tags.push(Tag::String { name: TagName::id(file_tag::FILETYPE), value: ft.clone() });
    }
    if let Some(aich) = file.aich_hash {
        let encoded = data_encoding::BASE32_NOPAD.encode(&aich);
        tags.push(Tag::String { name: TagName::id(file_tag::AICH_HASH), value: encoded });
    }
    if let Some(comment) = &file.comment
        && !comment.is_empty()
    {
        tags.push(Tag::String { name: TagName::id(file_tag::FILECOMMENT), value: comment.clone() });
    }
    if file.rating > 0 {
        tags.push(Tag::Int { name: TagName::id(file_tag::FILERATING), value: u64::from(file.rating) });
    }
    let count = u32::try_from(tags.len()).map_err(|_| "too many file tags".to_owned())?;
    writer.u32(count);
    tag_codec::write_ed2k_list(writer, &tags, Ed2kTagFormat::New, StringEncoding::Utf8).map_err(|e| e.to_string())
}

fn parse_text(bytes: &[u8], fallback_name: &str) -> Result<Collection, String> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| "collection is neither binary nor valid UTF-8 text".to_owned())?;
    let mut files = Vec::new();
    let mut seen_hashes = HashSet::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(ed2k_link::Ed2kLink::File(link)) = ed2k_link::Ed2kLink::try_parse(line)
            && seen_hashes.insert(link.hash)
        {
            files.push(CollectionFile::from_link(&link));
        }
    }
    if files.is_empty() {
        return Err("no valid eD2K file links found in collection".to_owned());
    }
    Ok(Collection {
        name: display_name(fallback_name),
        text_format: true,
        author_name: None,
        author_key_hash: None,
        signature: SignatureStatus::Unsigned,
        files,
    })
}
