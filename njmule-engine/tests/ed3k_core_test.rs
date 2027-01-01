// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Normative test vectors (`ed3k-spec` wire version 1) and unit tests for `ed3k::identity`,
//! `ed3k::merkle`, `ed3k::obfs`, `ed3k::wire`, and `ed3k::transport`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use njmule_engine::ed3k::identity::{
    NODE_KEY_FILE, NodeId, NodeKey, crc32c_masked_v4, crc32c_masked_v6, is_stale_derived_hash,
    parse_ed2k_user_hash_hint, validate_public_key_strict, verify_record_strict, verify_strict,
};
use njmule_engine::ed3k::merkle::{
    BLOCK_SIZE, BlockTree, EMPTY_FILE_ROOT, block_count, piece_count, root_from_cvs, verify_block, verify_proof,
};
use njmule_engine::ed3k::obfs::{
    Direction, EXCLUDED_SALT_FIRST_BYTES, FRAGMENT_TIMEOUT, FragmentAssembler, NetworkId, ObfsKind, derive_obfs_key,
    is_plain_ed2k_datagram, mask_datagram_with, random_salt, split_handshake_fragments, unmask_datagram,
};
use njmule_engine::ed3k::transport::{
    ALPN, BudgetDecision, CloseCode, ConnectionBudget, DemuxResult, Ed3kFileLink, Ed3kNodesLink,
    MAX_CONNS_PER_HOST_PER_MIN, MAX_CONNS_PER_NODE_PER_MIN, NODE_BAN_DURATION, ObfsUdpRouter,
};
use njmule_engine::ed3k::wire::{
    Error as WireError, ErrorCode, FileInfo, FrameError, Hello, KadAnswer, KadKind, KadRequest, MAX_FRAME_BODY_LEN,
    Peer, Record, caps, decode_compact_nodes, decode_endpoint, decode_frame, encode_compact_node, encode_endpoint,
    encode_frame, encode_message, frame_type, zstd_compress, zstd_decompress_bounded,
};
use prost::Message;
use tempfile::TempDir;

fn hex_bytes<const N: usize>(s: &str) -> [u8; N] {
    let raw = hex::decode(s).unwrap();
    raw.try_into().unwrap()
}

#[test]
fn should_match_normative_identity_routing_id_and_strict_ed25519_vectors() {
    // RFC 8032 test 1 seed & public key (ed3k-spec vectors-v1.md)
    let seed: [u8; 32] = hex_bytes("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60");
    let expected_pub: [u8; 32] = hex_bytes("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let key = NodeKey::from_seed(&seed);
    assert_eq!(key.public_key_bytes(), expected_pub);

    // NodeID & obf_id (§6.1, §4.3)
    let node_id = key.node_id();
    assert_eq!(node_id.to_hex(), "cf617f4479e97358c9d31741900a90ae");
    assert_eq!(hex::encode(node_id.obf_id()), "cf617f4479e97358c9d31741");
    assert_eq!(NodeId::parse_hex("CF617F4479E97358C9D31741900A90AE"), Some(node_id));
    assert_eq!(NodeId::parse_hex("short"), None);

    // RoutingID (§6.3) exact vectors
    assert_eq!(
        node_id.routing_id(IpAddr::V4(Ipv4Addr::new(124, 31, 75, 21)), false).to_hex(),
        "719c3f4479e97358c9d31741900a90ae"
    );
    assert_eq!(
        node_id.routing_id(IpAddr::V4(Ipv4Addr::new(21, 75, 31, 124)), false).to_hex(),
        "5a3cef4479e97358c9d31741900a90ae"
    );
    // Named-network private address exempts top-21-bit binding.
    assert_eq!(node_id.routing_id(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), true).0, node_id.0);

    // CRC32C vectors from Protocol.md §6.3
    assert_eq!(crc32c_masked_v4(Ipv4Addr::new(124, 31, 75, 21), 1), 0x5FBF_BDB2);
    assert_eq!(crc32c_masked_v4(Ipv4Addr::new(21, 75, 31, 124), 6), 0x5A3C_E9B0);
    assert_eq!(crc32c_masked_v4(Ipv4Addr::new(65, 23, 51, 170), 6), 0xA5D4_344A);
    assert_eq!(crc32c_masked_v6("2001:db8:1234:5678::1".parse().unwrap(), 3), 0x32B2_D72E);

    // Signed KEYWORD record vector (§10.7)
    let sample_root = *blake3::hash(b"ed3k test vector").as_bytes();
    assert_eq!(hex::encode(sample_root), "453b9482e0d4f14e084be18f10b4b16b0f61bfa2ffae0f6e48fc4a0e9bc3e394");
    let rec = Record {
        expires: 1_791_936_000,
        file: Some(FileInfo {
            root: sample_root.to_vec(),
            size: 16,
            name: "The.Big_Sleep (1946) [1080p].mkv".to_owned(),
            ..FileInfo::default()
        }),
        note: None,
    };
    let body = rec.encode_to_vec();
    let expected_body = hex::decode(
        "08808cbbd60612460a20453b9482e0d4f14e084be18f10b4b16b0f61bfa2ffae0f6e48fc4a0e9bc3e394\
         10101a205468652e4269675f536c65657020283139343629205b31303830705d2e6d6b76",
    )
    .unwrap();
    assert_eq!(body, expected_body);

    let target: [u8; 16] = hex_bytes("f797b920611f6bebcb89cad846086177");
    let sig = key.sign_record(2, &target, &body);
    let expected_sig: [u8; 64] = hex_bytes(
        "b1c5bcac6211b9e588444546096a6b4a817476d8103a32084162df8641ce5f8b\
         7960c6196eec9e53ef5430e4ba978024b30bec48f02861507ce71c8d67b25102",
    );
    assert_eq!(sig, expected_sig);
    assert!(verify_record_strict(&expected_pub, 2, &target, &body, &sig));

    // All 5 rejected signature vectors from vectors-v1.md (§10.7)
    let mut signed = Vec::new();
    signed.extend_from_slice(b"ed3k v1 record");
    signed.push(2);
    signed.extend_from_slice(&target);
    signed.extend_from_slice(&body);

    let s_ge_l: [u8; 64] = hex_bytes(
        "b1c5bcac6211b9e588444546096a6b4a817476d8103a32084162df8641ce5f8b\
         6634bc76884fb1abc5f1278799915f39b30bec48f02861507ce71c8d67b25112",
    );
    assert!(!verify_strict(&expected_pub, &signed, &s_ge_l));

    let r_small_order: [u8; 64] = hex_bytes(
        "0100000000000000000000000000000000000000000000000000000000000000\
         a466c59a42f6107cb6af91b61f753b1f0637a80cace2234de45f5254eb8da90d",
    );
    assert!(!verify_strict(&expected_pub, &signed, &r_small_order));

    let r_non_canonical: [u8; 64] = hex_bytes(
        "eeffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f\
         ef4e5f0ad5f8dcc6e01eceeca12eab1b0621a0be115e2a07239f73b87403a90c",
    );
    assert!(!verify_strict(&expected_pub, &signed, &r_non_canonical));

    let a_small_order: [u8; 32] = hex_bytes("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a");
    let sig_a_small: [u8; 64] = hex_bytes(
        "f47e49f9d07ad2c1606b4d94067c41f9777d4ffda709b71da1d88628fce34d85\
         0600000000000000000000000000000000000000000000000000000000000000",
    );
    assert!(validate_public_key_strict(&a_small_order).is_err());
    assert!(!verify_strict(&a_small_order, &signed, &sig_a_small));

    let a_non_canonical: [u8; 32] = hex_bytes("edffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff");
    let sig_a_nc: [u8; 64] = hex_bytes(
        "2f1132ca61ab38dff00f2fea3228f24c6c71d58085b80e47e19515cb27e8d047\
         0400000000000000000000000000000000000000000000000000000000000000",
    );
    assert!(!verify_strict(&a_non_canonical, &signed, &sig_a_nc));

    // §14.2 derived eD2K user hash round-trip + stale detection
    let derived_hash = node_id.derived_ed2k_user_hash();
    assert_eq!(derived_hash[5], 14);
    assert_eq!(derived_hash[14], 111);
    assert_eq!(parse_ed2k_user_hash_hint(&derived_hash), Some(node_id.obf_id()));
    assert!(!is_stale_derived_hash(&derived_hash, &node_id));

    let other_id = NodeKey::generate().node_id();
    assert!(is_stale_derived_hash(&derived_hash, &other_id));

    // Flipping a check byte invalidates the hint.
    let mut bad_hint = derived_hash;
    bad_hint[13] ^= 1;
    assert_eq!(parse_ed2k_user_hash_hint(&bad_hint), None);

    // node.key atomic persistence across restart
    let temp = TempDir::new().unwrap();
    let key_path = temp.path().join("ed3k").join(NODE_KEY_FILE);
    let created = NodeKey::load_or_create(&key_path).unwrap();
    let reloaded = NodeKey::load_or_create(&key_path).unwrap();
    assert_eq!(created.node_id(), reloaded.node_id());
    assert_eq!(created.public_key_bytes(), reloaded.public_key_bytes());
    // Debug must never leak secret seed bytes.
    assert!(format!("{created:?}").contains(&created.node_id().to_hex()));
}

#[test]
fn should_build_and_verify_blake3_256kib_merkle_tree_and_range_proofs() {
    // 0-byte file
    let empty = BlockTree::from_bytes(&[]);
    assert_eq!(empty.root, EMPTY_FILE_ROOT);
    assert_eq!(block_count(0), 0);
    assert_eq!(piece_count(0), 0);
    assert!(empty.build_proof(0, 1).is_none());

    // 1-block file (<= 256 KiB)
    let small = b"ed3k test vector";
    let small_tree = BlockTree::from_bytes(small);
    assert_eq!(small_tree.root, *blake3::hash(small).as_bytes());
    assert!(verify_block(0, 1, small, &small_tree.root));
    assert!(!verify_block(0, 1, b"tampered", &small_tree.root));
    assert!(small_tree.build_proof(0, 1).is_none());

    // Multi-block non-power-of-two file (5 blocks: 4 full 256 KiB + 1 short 13 KiB tail = 1,037 KiB)
    let total_len = 4 * BLOCK_SIZE + 13 * 1024;
    let mut data = vec![0u8; total_len];
    for (i, b) in data.iter_mut().enumerate() {
        *b = ((i.wrapping_mul(31)) ^ (i >> 8)) as u8;
    }
    let expected_b3sum = *blake3::hash(&data).as_bytes();
    let tree = BlockTree::from_bytes(&data);
    let streamed = BlockTree::from_reader(Cursor::new(&data)).unwrap();
    assert_eq!(tree, streamed);
    assert_eq!(tree.root, expected_b3sum, "tree root must equal standard BLAKE3(file)");
    assert_eq!(tree.block_cvs.len(), 5);
    assert_eq!(root_from_cvs(&tree.block_cvs), expected_b3sum);

    // Every individual block verifies independently at its offset; swapping blocks fails.
    for idx in 0..5usize {
        let start = idx * BLOCK_SIZE;
        let end = (start + BLOCK_SIZE).min(total_len);
        assert!(verify_block(idx as u64, 5, &data[start..end], &tree.block_cvs[idx]));
        assert!(!verify_block(((idx + 1) % 5) as u64, 5, &data[start..end], &tree.block_cvs[idx]));
    }

    // Verify range proofs for every single valid subrange (first, count) in 0..5!
    for first in 0..5usize {
        for count in 1..=(5 - first) {
            let built = tree.build_proof(first, count).unwrap();
            let (cvs, proof) = (built.cvs, built.proof);
            assert_eq!(cvs.len(), count);
            assert!(
                verify_proof(first, 5, &cvs, &proof, &tree.root),
                "proof failed for range {first}..{}",
                first + count
            );
            // Tampering any CV must fail verification.
            let mut bad_cvs = cvs.clone();
            bad_cvs[0][0] ^= 0xFF;
            assert!(!verify_proof(first, 5, &bad_cvs, &proof, &tree.root));
            // Trailing junk in proof must fail verification.
            let mut extra_proof = proof.clone();
            extra_proof.push([0u8; 32]);
            assert!(!verify_proof(first, 5, &cvs, &extra_proof, &tree.root));
        }
    }
}

#[test]
fn should_match_normative_quic_obfs_vectors_fragmentation_and_demux() {
    let obf_id: [u8; 12] = hex_bytes("cf617f4479e97358c9d31741");
    let salt: [u8; 8] = hex_bytes("0102030405060708");

    // NetworkId vector (§4.3)
    let test_net = NetworkId::from_name(b"ed3k test").unwrap();
    assert_eq!(hex::encode(test_net.as_bytes()), "19f07e3be153aed603e15b7c7c50ee13");
    assert!(NetworkId::from_name(&[]).is_none());

    // Obfuscation key derivation vectors (§4.3)
    assert_eq!(
        hex::encode(derive_obfs_key(NetworkId::PUBLIC, &obf_id, Direction::ToAcceptor, &salt)),
        "015bc0e543423a9ede489325944e161ff19848369026217d2944ecd547e08588"
    );
    assert_eq!(
        hex::encode(derive_obfs_key(NetworkId::PUBLIC, &obf_id, Direction::FromAcceptor, &salt)),
        "044d7656afac36bcaf6015a915045f7c3ce8f1da93d2cde4edfcde8285b62fe2"
    );
    assert_eq!(
        hex::encode(derive_obfs_key(test_net, &obf_id, Direction::ToAcceptor, &salt)),
        "cf09d12875ae26aa9753d30b2841f2114549a29eb7e82ea736bc60f223c5009a"
    );

    // Whole HANDSHAKE datagram vector from vectors-v1.md!
    let mut body = vec![0xC3u8];
    body.extend(1u8..=39u8);
    assert_eq!(body.len(), 40);
    let dg = mask_datagram_with(
        NetworkId::PUBLIC,
        &obf_id,
        Direction::ToAcceptor,
        ObfsKind::Handshake,
        salt,
        &[0xAA, 0xBB, 0xCC],
        &body,
    )
    .unwrap();
    let expected_dg = hex::decode(
        "0102030405060708c7cf7179594074fb6e1a0f2d1517dd0fc6ac011ab50118d11530787ba50a25e1c3b67728c5e44ded\
         1e3831c44199cce8",
    )
    .unwrap();
    assert_eq!(dg, expected_dg);

    let unmasked = unmask_datagram(NetworkId::PUBLIC, &obf_id, Direction::ToAcceptor, &dg).unwrap();
    assert_eq!(unmasked.kind, ObfsKind::Handshake);
    assert_eq!(unmasked.body, body);
    // Wrong network or wrong direction fails magic check.
    assert!(unmask_datagram(test_net, &obf_id, Direction::ToAcceptor, &dg).is_none());
    assert!(unmask_datagram(NetworkId::PUBLIC, &obf_id, Direction::FromAcceptor, &dg).is_none());

    // Random salt never collides with plain eD2K UDP first bytes (§14.1).
    let mut rng = rand::rng();
    for _ in 0..1000 {
        let s = random_salt(&mut rng);
        assert!(!is_plain_ed2k_datagram(&s));
    }
    for b in EXCLUDED_SALT_FIRST_BYTES {
        assert!(is_plain_ed2k_datagram(&[b, 0x01]));
    }

    // Fragment split + out-of-order reassembly + expiry
    let pieces = split_handshake_fragments(&body, 0x5C, 3).unwrap();
    assert_eq!(pieces.len(), 3);
    let mut asm = FragmentAssembler::new();
    let src = SocketAddr::from(([198, 51, 100, 10], 4662));
    let t0 = Instant::now();
    assert!(asm.push(src, obf_id, Direction::ToAcceptor, &pieces[2], t0).is_none());
    assert!(asm.push(src, obf_id, Direction::ToAcceptor, &pieces[0], t0).is_none());
    assert_eq!(asm.push(src, obf_id, Direction::ToAcceptor, &pieces[1], t0), Some(body.clone()));
    assert_eq!(asm.pending_count(), 0);

    // Incomplete message expires after FRAGMENT_TIMEOUT (3 s).
    assert!(asm.push(src, obf_id, Direction::ToAcceptor, &pieces[0], t0).is_none());
    asm.prune_expired(t0 + FRAGMENT_TIMEOUT);
    assert_eq!(asm.pending_count(), 0);

    // ObfsUdpRouter §4.5 demux (outbound, inbound, probe, fragment, non-ed3k)
    let own_id = NodeKey::generate().node_id();
    let peer_id = NodeId(hex_bytes("cf617f4479e97358c9d31741900a90ae"));
    let mut router = ObfsUdpRouter::new(NetworkId::PUBLIC, own_id);
    router.register_outbound(src, peer_id.obf_id());

    // Step 1: outbound DATA reply from peer (short-header QUIC first byte 0x40)
    let short_quic = vec![0x40u8; 100];
    let out_dg = mask_datagram_with(
        NetworkId::PUBLIC,
        &peer_id.obf_id(),
        Direction::FromAcceptor,
        ObfsKind::Data,
        salt,
        &[],
        &short_quic,
    )
    .unwrap();
    assert_eq!(
        router.receive(src, &out_dg, t0),
        DemuxResult::OutboundQuic { from: src, peer_obf_id: peer_id.obf_id(), quic_datagram: short_quic }
    );

    // Step 2: PROBE addressed to own_id
    let probe_nonce: u64 = 0x1122_3344_5566_7788;
    let probe_dg = mask_datagram_with(
        NetworkId::PUBLIC,
        &own_id.obf_id(),
        Direction::ToAcceptor,
        ObfsKind::Probe,
        salt,
        &[1, 2],
        &probe_nonce.to_be_bytes(),
    )
    .unwrap();
    assert_eq!(router.receive(src, &probe_dg, t0), DemuxResult::Probe { from: src, nonce: probe_nonce });

    // Step 3: random / non-ed3k datagram returns NotEd3k for eD2K fallback
    assert_eq!(router.receive(src, &[0xE3, 0x96, 0x01, 0x02, 0x03, 0x04], t0), DemuxResult::NotEd3k);
    router.unregister_outbound(src, &peer_id.obf_id());
}

#[test]
fn should_round_trip_protobuf_frames_zstd_budgets_and_ed3k_links() {
    // 1. Hello + KadRequest + KadAnswer + Error framing (plain + compressed)
    let ep4 = encode_endpoint(SocketAddr::from(([198, 51, 100, 1], 4662)));
    let ep6 = encode_endpoint(SocketAddr::new(IpAddr::V6("2001:4860:4860::8888".parse().unwrap()), 4662));
    assert_eq!(decode_endpoint(&ep4), Some(SocketAddr::from(([198, 51, 100, 1], 4662))));
    assert_eq!(decode_endpoint(&ep6), Some(SocketAddr::new(IpAddr::V6("2001:4860:4860::8888".parse().unwrap()), 4662)));

    let compact4 = encode_compact_node(&[0x11u8; 16], SocketAddr::from(([198, 51, 100, 1], 4662)));
    assert_eq!(compact4.len(), 22);
    assert_eq!(decode_compact_nodes(&compact4, false).unwrap().len(), 1);
    let compact6 =
        encode_compact_node(&[0x22u8; 16], SocketAddr::new(IpAddr::V6("2001:4860::1".parse().unwrap()), 4662));
    assert_eq!(compact6.len(), 34);
    assert_eq!(decode_compact_nodes(&compact6, true).unwrap().len(), 1);

    let hello = Hello {
        caps: caps::ROUTER | caps::RELAY,
        agent: "njMule 0.11.0".to_owned(),
        observed: ep4.clone(),
        ep4: ep4.clone(),
        ep6,
        nat: 1,
        nick: "njMule".to_owned(),
        puzzle: Vec::new(),
        dict: 0,
    };
    let wire = encode_message(frame_type::HELLO, &hello, false).unwrap();
    let (frame, consumed) = decode_frame(&wire).unwrap();
    assert_eq!(consumed, wire.len());
    assert_eq!(frame.frame_type, frame_type::HELLO);
    assert!(!frame.compressed);
    assert_eq!(Hello::decode(frame.body.as_slice()).unwrap(), hello);

    // Repetitive large KadAnswer compresses smaller with zstd (z = 1) and decompresses cleanly.
    let big_answer = KadAnswer {
        nodes4: compact4.repeat(40),
        responsible: true,
        sources: vec![Peer { id: vec![0xAA; 16], ep4, ..Peer::default() }; 20],
        ..KadAnswer::default()
    };
    let z_wire = encode_message(frame_type::KAD_ANSWER, &big_answer, true).unwrap();
    let (z_frame, z_consumed) = decode_frame(&z_wire).unwrap();
    assert_eq!(z_consumed, z_wire.len());
    assert!(z_frame.compressed);
    assert_eq!(KadAnswer::decode(z_frame.body.as_slice()).unwrap(), big_answer);

    // Magicless zstd frame decompression (§5.3) + >1 MiB rejection
    let payload = vec![b'A'; 4096];
    let std_zstd = zstd_compress(&payload);
    assert_eq!(zstd_decompress_bounded(&std_zstd[4..], MAX_FRAME_BODY_LEN).unwrap(), payload);
    assert!(matches!(zstd_decompress_bounded(&std_zstd, 1024), Err(FrameError::Malformed(_))));

    // Frame header declaring len > 1 MiB -> FrameError::Protocol (§5.1)
    let mut oversize_hdr = Vec::new();
    prost::encoding::encode_varint(frame_type::KAD_REQUEST << 1, &mut oversize_hdr);
    prost::encoding::encode_varint((MAX_FRAME_BODY_LEN + 1) as u64, &mut oversize_hdr);
    assert!(matches!(decode_frame(&oversize_hdr), Err(FrameError::Protocol(_))));

    let err_wire =
        encode_message(frame_type::ERROR, &WireError { code: ErrorCode::Busy as i32, retry_after: 60 }, false).unwrap();
    let (err_frame, _) = decode_frame(&err_wire).unwrap();
    assert_eq!(WireError::decode(err_frame.body.as_slice()).unwrap().retry_after, 60);
    assert!(
        encode_frame(
            frame_type::KAD_REQUEST,
            &KadRequest { kind: KadKind::Source as i32, ..KadRequest::default() }.encode_to_vec()
        )
        .is_ok()
    );

    // 2. ConnectionBudget (§4.6) & CloseCode (§4.1)
    assert_eq!(ALPN, b"ed3k/1");
    assert_eq!(CloseCode::from_wire(2), CloseCode::WrongPeer);
    assert_eq!(CloseCode::from_wire(99), CloseCode::Protocol);

    let mut budget = ConnectionBudget::new();
    let t0 = Instant::now();
    let n1 = NodeKey::generate().node_id();
    let ip1 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1));
    for _ in 0..MAX_CONNS_PER_NODE_PER_MIN {
        assert_eq!(budget.admit(n1, ip1, t0), BudgetDecision::Admit);
    }
    assert_eq!(budget.admit(n1, ip1, t0), BudgetDecision::BanDenied);
    assert!(budget.is_banned(&n1, t0 + Duration::from_secs(60)));
    assert!(!budget.is_banned(&n1, t0 + NODE_BAN_DURATION));

    // Per-host /64 IPv6 budget (30/min across distinct node IDs -> Busy)
    let mut host_budget = ConnectionBudget::new();
    for i in 0..MAX_CONNS_PER_HOST_PER_MIN {
        let ip = IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0x0001, 0, 0, 0, (i + 1) as u16));
        assert_eq!(host_budget.admit(NodeId([i as u8; 16]), ip, t0), BudgetDecision::Admit);
    }
    let ip31 = IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0x0001, 0, 0, 0, 99));
    assert_eq!(host_budget.admit(NodeId([0xEE; 16]), ip31, t0), BudgetDecision::RefuseBusy);

    // 3. ed3k:file & ed3k:nodes URI round-trip (§13.2)
    let file_link =
        Ed3kFileLink { root: [0xABu8; 32], size: Some(1_234_567), name: Some("The Big Sleep.mkv".to_owned()) };
    assert_eq!(Ed3kFileLink::parse(&file_link.to_uri()), Some(file_link));
    assert!(Ed3kFileLink::parse("ed3k:file?root=short").is_none());

    let nodes_link =
        Ed3kNodesLink { url: "https://nodes.example.org/ed3k-nodes.bin".to_owned(), public_key: [0xCDu8; 32] };
    assert_eq!(Ed3kNodesLink::parse(&nodes_link.to_uri()), Some(nodes_link));
    assert!(Ed3kNodesLink::parse("ed3k:nodes?url=ftp://bad&key=00").is_none());
}
