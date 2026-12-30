// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! What `ed3k` reads from others outside a connection's frames: compressed bodies, links and signed node lists, held
//! against the normative vectors of wire version 1.

use std::net::SocketAddr;

use njmule_engine::ed3k::bootstrap::{PUBLIC_SOURCE, read_list};
use njmule_engine::ed3k::identity::NodeKey;
use njmule_engine::ed3k::links::{Ed3kFileLink, Ed3kNodeLink, Ed3kNodesLink};
use njmule_engine::ed3k::obfs::NetworkId;
use njmule_engine::ed3k::wire::{FrameError, MAX_FRAME_BODY_LEN, zstd_decompress_bounded};

const SAMPLE: &[u8] = b"ed3k test vector";
const SAMPLE_KEY: &str = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
const LIST: &str = "6564336b6e6f64010a300880e9b5d6061216cf617f4479e97358c9d31741900a90ae7c1f4b1512402a1081f17b149485\
                    f8a972430b537f9810721220d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a1a440801\
                    12402016f812ea867cc7933f6eabd71524a720f1a4e0ad9729d69306037c6296ed7d1007dc5f79e8948738d80a796c6a\
                    ec19904b0d10a5670c277ae310d64722910b";
const LIST_CREATED: u64 = 1_791_849_600;

fn inflated(frame: &str) -> Result<Vec<u8>, FrameError> {
    zstd_decompress_bounded(&hex::decode(frame).unwrap(), MAX_FRAME_BODY_LEN)
}

#[test]
fn should_read_every_zstd_frame_of_the_profile() {
    for (frame, body) in [
        ("0000bd0000806564336b207465737420766563746f720100daa47309", SAMPLE.repeat(8)),
        ("00008100006564336b207465737420766563746f72", SAMPLE.to_vec()),
        ("000003020061", vec![b'a'; 64]),
        ("24108100006564336b207465737420766563746f72d4f3d754", SAMPLE.to_vec()),
        ("0100008100006564336b207465737420766563746f72", SAMPLE.to_vec()),
        ("00508100006564336b207465737420766563746f72", SAMPLE.to_vec()),
    ] {
        assert_eq!(inflated(frame), Ok(body), "{frame}");
    }
}

#[test]
fn should_refuse_zstd_frames_outside_the_profile() {
    for (why, frame) in [
        ("a magic number", "28b52ffd00008100006564336b207465737420766563746f72"),
        ("a window of 2 MiB", "00588100006564336b207465737420766563746f72"),
        ("a byte after it", "00008100006564336b207465737420766563746f7200"),
        ("a wrong checksum", "24108100006564336b207465737420766563746f72d5f3d754"),
        ("too much output", "0050020010610200106102001061020010610200106102001061020010610200106103001061"),
        ("nothing", ""),
    ] {
        assert!(matches!(inflated(frame), Err(FrameError::Malformed(_))), "{why}: {:?}", inflated(frame));
    }
    let with_dictionary = inflated("0100018100006564336b207465737420766563746f72");
    assert!(matches!(with_dictionary, Err(FrameError::Unsupported(_))), "{with_dictionary:?}");
}

#[test]
fn should_write_file_links_it_reads_back() {
    let root = *blake3::hash(SAMPLE).as_bytes();
    let link = Ed3kFileLink { root, size: 16, name: Some("Città & co.mkv".to_owned()), ed2k: Some([0xAB; 16]) };

    let written = link.to_uri();

    assert_eq!(
        written,
        "ed3k:file?b3=iu5zjaxa2tyu4ccl4ghrbnfrnmhwdp5c76xa63si7rfa5g6d4oka&sz=16\
         &dn=Citt%C3%A0%20%26%20co.mkv&ed2k=abababababababababababababababab"
    );
    assert_eq!(Ed3kFileLink::parse(&written), Some(link));
}

#[test]
fn should_read_file_links_others_write() {
    let root = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";
    let b3 = "v4jutopv7gq2nicajxvdnxgjjgn4wjojvxarfn6mtkj4vza7gjra";
    for link in [
        format!("ed3k:file?b3={b3}&sz=0"),
        format!("ED3K:file?sz=0&&x=1&novalue&b3={}====&ws=https%3A%2F%2Fa&ws=https%3A%2F%2Fb&", b3.to_uppercase()),
    ] {
        let read = Ed3kFileLink::parse(&link).unwrap();
        assert_eq!((hex::encode(read.root).as_str(), read.size, read.name, read.ed2k), (root, 0, None, None), "{link}");
    }
    for link in [
        format!("ed3k:File?b3={b3}&sz=0"),
        format!("ed3k:file?b3={b3}"),
        format!("ed3k:file?b3={b3}&sz=007"),
        format!("ed3k:file?b3={b3}&sz=+7"),
        format!("ed3k:file?b3={b3}&sz=7&sz=7"),
        format!("ed3k:file?b3={b3}&sz=7#part"),
        format!("ed3k:file?b3={b3}&sz=7&dn=%ZZ"),
        format!("ed3k:file?b3={b3}&sz=7&dn=%FF"),
        format!("ed3k:file?b3={}&sz=7", &b3[1..]),
        format!("ed3k:file?b3={}b&sz=7", &b3[..51]),
        format!("ed3k:file?b3={b3}&sz=7&ed2k=abcd"),
        "ed2k://|file|a|1|31d6cfe0d16ae931b73c59d7e0c089c0|/".to_owned(),
    ] {
        assert_eq!(Ed3kFileLink::parse(&link), None, "{link}");
    }
}

#[test]
fn should_read_node_links() {
    let id = NodeKey::generate().node_id();
    let link = format!("ed3k:node?id={id}&ep=93.184.216.34:4662&ep=[2001:4860:4860::8888]:4662");
    let endpoints: Vec<SocketAddr> =
        vec!["93.184.216.34:4662".parse().unwrap(), "[2001:4860:4860::8888]:4662".parse().unwrap()];
    assert_eq!(Ed3kNodeLink::parse(&link), Some(Ed3kNodeLink { id, endpoints }));

    for endpoints in [
        "",
        "&ep=93.184.216.34:4662&ep=93.184.216.35:4662",
        "&ep=93.184.216.34:04662",
        "&ep=93.184.216.34:0",
        "&ep=93.184.216.34",
        "&ep=[::ffff:93.184.216.34]:4662",
    ] {
        assert_eq!(Ed3kNodeLink::parse(&format!("ed3k:node?id={id}{endpoints}")), None, "{endpoints}");
    }
}

#[test]
fn should_read_the_link_of_the_public_node_list() {
    let link = Ed3kNodesLink::parse(PUBLIC_SOURCE).unwrap();

    assert_eq!(link.url, "https://emule-qt.org/pub/nodes.ed3knod");
    assert_eq!(Ed3kNodesLink::parse(&link.to_uri()), Some(link.clone()));
    let insecure = PUBLIC_SOURCE.replace("https", "http");
    assert_eq!(Ed3kNodesLink::parse(&insecure), None);
}

#[test]
fn should_take_a_node_list_its_source_signed_for_our_network() {
    let data = hex::decode(LIST).unwrap();
    let key: [u8; 32] = hex::decode(SAMPLE_KEY).unwrap().try_into().unwrap();
    let network = NetworkId::from_name(b"ed3k test").unwrap();

    let nodes = read_list(&data, &key, network, LIST_CREATED + 60).unwrap();

    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].0.to_hex(), "cf617f4479e97358c9d31741900a90ae");
    assert_eq!(nodes[0].1, "124.31.75.21:4672".parse().unwrap());

    let day = 24 * 60 * 60;
    let mut forged = data.clone();
    forged[20] ^= 1;
    for (why, data, key, network, now) in [
        ("another key", &data, [1; 32], network, LIST_CREATED),
        ("another network", &data, key, NetworkId::PUBLIC, LIST_CREATED),
        ("too old", &data, key, network, LIST_CREATED + 31 * day),
        ("from the future", &data, key, network, LIST_CREATED - day),
        ("changed", &forged, key, network, LIST_CREATED),
    ] {
        assert!(read_list(data, &key, network, now).is_err(), "{why}");
    }
}
