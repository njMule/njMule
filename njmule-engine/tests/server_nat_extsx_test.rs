// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for server-assisted NAT traversal wire codecs (`ed2k-server`, Lugdunum, foreign callbacks,
//! `PR_NAT`, `SERVER_NATT_KEEPALIVE` token/HMAC proof), `OP_BUDDYCLAIM` and `0xB2` failure/handoff/echo/TLV extensions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};

use njmule_engine::config::obfuscation_mode::ObfuscationMode;
use njmule_engine::protocol::ed2k::nat_traversal_messages::{
    AddrEcho, FAIL_RATE_LIMITED, FailureFrame, HANDOFF_FLAG_ANSWER, HANDOFF_FLAG_CAPS, Handoff, OPTION_QUIC,
    decode_rendezvous_ipv6_tlv, encode_rendezvous_ipv6_tlv,
};
use njmule_engine::protocol::ed2k::server_messages::{TCP_LOWID_HOLEPUNCH, TCP_NAT_PR_V4};
use njmule_engine::protocol::ed2k::server_nat_messages::{
    BuddyClaim, BuddyRefuseReason, HolePunchFail, HolePunchInfo, HolePunchRequest, HolePunchRole, NatCallbackRequest,
    NatCallbackRequested, NatWake, PrNatMessage, ServerNatTags, ServerNattKeepAlive,
};
use njmule_engine::protocol::io::{PacketWriter, StringEncoding};
use njmule_engine::protocol::packet::opcodes::server;
use njmule_engine::protocol::packet::{Packet, protocol};
use njmule_engine::protocol::tag::tag_codec::write_ed2k_list;
use njmule_engine::protocol::tag::{Ed2kTagFormat, Tag, TagName, server_tag};

#[test]
fn should_round_trip_ed2k_server_lugdunum_foreign_and_pr_nat_messages() {
    let hash_a = [0xAAu8; 16];
    let hash_b = [0xBBu8; 16];
    let token = [0x5Au8; 16];

    // 1. LOWID_HOLEPUNCH_REQUEST (0x60)
    let req = HolePunchRequest { target_id: 123_456, udp_port: 4672 };
    assert_eq!(HolePunchRequest::decode(&req.encode()).unwrap(), req);

    // 2. LOWID_HOLEPUNCH_INFO (0x61) — 25, 29, 30, and 36-byte variants
    let base_info = HolePunchInfo {
        peer_ip: u32::from(Ipv4Addr::new(198, 51, 100, 12)),
        peer_tcp_port: 4662,
        peer_udp_port: 4672,
        peer_hash: hash_a,
        role: HolePunchRole::Initiator,
        peer_id: None,
        peer_crypt: None,
        own_endpoint: None,
    };
    let p25 = base_info.encode();
    assert_eq!(p25.payload().len(), 25);
    assert_eq!(HolePunchInfo::decode(&p25).unwrap(), base_info);

    let full_info = HolePunchInfo {
        role: HolePunchRole::Responder,
        peer_id: Some(77_777),
        peer_crypt: Some(0x41),
        own_endpoint: Some((u32::from(Ipv4Addr::new(203, 0, 113, 9)), 55_001)),
        ..base_info
    };
    let p36 = full_info.encode();
    assert_eq!(p36.payload().len(), 36);
    assert_eq!(HolePunchInfo::decode(&p36).unwrap(), full_info);

    // Invalid role byte is rejected.
    let mut bad_role = p25.payload().to_vec();
    bad_role[24] = 9;
    assert!(HolePunchInfo::decode(&Packet::of(protocol::EDONKEY, server::LOWID_HOLEPUNCH_INFO, bad_role)).is_err());

    // 3. LOWID_HOLEPUNCH_FAIL (0x62)
    let fail = HolePunchFail { target_id: 123_456, reason: 2 };
    assert_eq!(HolePunchFail::decode(&fail.encode()).unwrap(), fail);

    // 4. SERVER_NATT_KEEPALIVE (0x9F) — plain, token, HMAC-SHA256 proof
    let plain = ServerNattKeepAlive::Plain(hash_a);
    assert_eq!(plain.encode().payload().len(), 16);
    assert_eq!(ServerNattKeepAlive::decode(&plain.encode()).unwrap(), plain);
    assert!(!plain.verify_proof(&token));

    let tok = ServerNattKeepAlive::Token { user_hash: hash_a, token };
    assert_eq!(tok.encode().payload().len(), 32);
    assert_eq!(ServerNattKeepAlive::decode(&tok.encode()).unwrap(), tok);

    let proof = ServerNattKeepAlive::proof(hash_a, &token, 42);
    assert_eq!(proof.encode().payload().len(), 36);
    let decoded_proof = ServerNattKeepAlive::decode(&proof.encode()).unwrap();
    assert_eq!(decoded_proof, proof);
    assert!(decoded_proof.verify_proof(&token));
    assert!(!decoded_proof.verify_proof(&[0x11u8; 16]));

    // Bad keepalive tail length is rejected.
    assert!(ServerNattKeepAlive::decode(&Packet::of(protocol::EDONKEY, 0x9F, [0u8; 20])).is_err());

    // 5. SERVERIDENT NAT-T tags (ST_NATT_TOKEN 0xAC, ST_NATT_PROOF 0xA9)
    let tags = [
        Tag::Hash { name: TagName::id(server_tag::NATT_TOKEN), value: token },
        Tag::Int { name: TagName::id(server_tag::NATT_PROOF), value: 1 },
    ];
    let mut out = PacketWriter::new();
    out.hash16(&hash_b).u32(0x0102_0304).u16(4661).count32(tags.len()).unwrap();
    write_ed2k_list(&mut out, &tags, Ed2kTagFormat::New, StringEncoding::Utf8).unwrap();
    let ident_pkt = Packet::written(protocol::EDONKEY, server::SERVERIDENT, out);
    let natt_tags = ServerNatTags::decode_from_server_ident(&ident_pkt).unwrap();
    assert_eq!(natt_tags, ServerNatTags { token: Some(token), proof_required: true, registry_port: None });
    assert!(matches!(natt_tags.build_keepalive(hash_a, 7), ServerNattKeepAlive::Proof { counter: 7, .. }));
    assert!(matches!(
        ServerNatTags { token: Some(token), ..ServerNatTags::default() }.build_keepalive(hash_a, 1),
        ServerNattKeepAlive::Token { .. }
    ));
    assert!(matches!(ServerNatTags::default().build_keepalive(hash_a, 1), ServerNattKeepAlive::Plain(_)));

    // 6. Lugdunum & foreign callback (0xA6, 0xA7, 0x37)
    let same = NatCallbackRequest::SameServer { target_id: 42, our_id: 99 };
    assert_eq!(NatCallbackRequest::decode(&same.encode()).unwrap(), same);

    let foreign = NatCallbackRequest::Foreign { target_id: 42, crypt_options: 0x01, our_hash: hash_a };
    assert_eq!(NatCallbackRequest::decode(&foreign.encode()).unwrap(), foreign);

    // Truncated foreign callback (our_id == 0 without tail) fails.
    assert!(NatCallbackRequest::decode(&Packet::of(protocol::EDONKEY, 0xA6, [42, 0, 0, 0, 0, 0, 0, 0])).is_err());

    let cb_with_hash = NatCallbackRequested {
        ip: u32::from(Ipv4Addr::new(198, 51, 100, 40)),
        udp_port: 12_345,
        requester_id: 0,
        flags: 0x81,
        user_hash: Some(hash_b),
    };
    assert!(cb_with_hash.is_foreign_wake());
    assert_eq!(NatCallbackRequested::decode(&cb_with_hash.encode_tcp()).unwrap(), cb_with_hash);
    assert_eq!(NatCallbackRequested::decode(&cb_with_hash.encode_udp()).unwrap(), cb_with_hash);

    let cb_no_hash = NatCallbackRequested { requester_id: 500, flags: 0x01, user_hash: None, ..cb_with_hash };
    assert!(!cb_no_hash.is_foreign_wake());
    assert_eq!(NatCallbackRequested::decode(&cb_no_hash.encode_udp()).unwrap(), cb_no_hash);

    // 7. NAT_WAKE (0x46)
    let wake = NatWake { families: NatWake::FAMILY_IPV4 | NatWake::FAMILY_IPV6 };
    assert!(wake.wants_ipv4() && wake.wants_ipv6());
    assert_eq!(NatWake::decode(&wake.encode()).unwrap(), wake);

    // 8. PR_NAT (0xF1) all message variants
    let v4 = SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 5), 40_000);
    let v6_ip: Ipv6Addr = "2001:db8:4677::12".parse().unwrap();
    let v6 = SocketAddrV6::new(v6_ip, 40_001, 0, 0);
    let pr_nat_cases = [
        PrNatMessage::Register(hash_a),
        PrNatMessage::RegisterAckV4(v4),
        PrNatMessage::RegisterAckV6(v6),
        PrNatMessage::KeepAlive,
        PrNatMessage::Ping,
        PrNatMessage::Sync { ip: *v4.ip(), udp_port: 40_000, conn_ack: 101, peer_hash: None },
        PrNatMessage::Sync { ip: *v4.ip(), udp_port: 40_000, conn_ack: 102, peer_hash: Some(hash_b) },
        PrNatMessage::SyncEx { ip: *v4.ip(), udp_port: 40_000, conn_ack: 103, peer_hash: hash_b },
        PrNatMessage::SyncIpv6 { ip: v6_ip, udp_port: 40_001, conn_ack: 104, peer_hash: hash_b },
        PrNatMessage::Sync2 { our_hash: hash_a, conn_ack: 105, peer_hash: hash_b },
        PrNatMessage::Failed { reason: 3, peer_hash: hash_b },
    ];
    for msg in pr_nat_cases {
        let datagram = msg.encode_datagram();
        assert_eq!(datagram[0], protocol::NAT);
        assert_eq!(PrNatMessage::decode_datagram(&datagram).unwrap(), msg);
    }
    assert!(PrNatMessage::decode_datagram(&[0xE3, 1, 0, 0, 0, 0xE6]).is_err());
    assert!(PrNatMessage::decode_datagram(&[protocol::NAT, 50, 0, 0, 0, 0xE6]).is_err());

    // 9. OP_BUDDYCLAIM (0xBD)
    for claim in [
        BuddyClaim::Claim(hash_a),
        BuddyClaim::Accept,
        BuddyClaim::Refuse(BuddyRefuseReason::Busy),
        BuddyClaim::Refuse(BuddyRefuseReason::NotEligible),
        BuddyClaim::Refuse(BuddyRefuseReason::AlreadyServed),
    ] {
        assert_eq!(BuddyClaim::decode(&claim.encode()).unwrap(), claim);
    }
    assert!(BuddyClaim::decode(&Packet::of(protocol::EMULE, 0xBD, [9])).is_err());
    assert!(BuddyClaim::decode(&Packet::of(protocol::EMULE, 0xBD, [2, 9])).is_err());
}

#[test]
fn should_round_trip_failure_handoff_echo_and_ipv6_tlv() {
    let hash = [0x33u8; 16];
    let ip6: Ipv6Addr = "2001:4860:4860::8888".parse().unwrap();

    // FailureFrame (0xB2 0x04)
    let ff = FailureFrame { id: hash, reason: FAIL_RATE_LIMITED };
    assert_eq!(FailureFrame::decode(&ff.encode()).unwrap(), ff);
    assert!(FailureFrame::decode(&FailureFrame { id: [0; 16], reason: 1 }.encode()).is_err());

    // Handoff (0xB2 0x11)
    let handoff = Handoff {
        flags: HANDOFF_FLAG_CAPS | HANDOFF_FLAG_ANSWER,
        client_id: 55_555,
        user_hash: hash,
        connect_options: OPTION_QUIC | 0x01,
        tcp_port: 4662,
        ipv6: Some(ip6),
    };
    let decoded = Handoff::decode(&handoff.encode()).unwrap();
    assert!(decoded.is_answer());
    assert!(decoded.has_caps());
    assert!(decoded.supports_quic());
    assert_eq!(decoded.ipv6, Some(ip6));

    let handoff_v4 = Handoff { ipv6: None, flags: 0, ..handoff };
    let decoded_v4 = Handoff::decode(&handoff_v4.encode()).unwrap();
    assert!(!decoded_v4.supports_quic());
    assert_eq!(decoded_v4.ipv6, None);

    // AddrEcho (0xC5 0xAB)
    let echo = AddrEcho { ip: u32::from(Ipv4Addr::new(198, 51, 100, 77)), port: 44_321 };
    assert_eq!(AddrEcho::decode(&echo.encode()).unwrap(), echo);

    // IPv6 TLV extension block
    let mut block = vec![0x99, 2, 0xAB, 0xCD]; // unknown TLV skipped
    block.extend(encode_rendezvous_ipv6_tlv(ip6, 51_234));
    assert_eq!(decode_rendezvous_ipv6_tlv(&block), Some((ip6, 51_234)));

    // Truncated / lone trailing byte voids the entire block.
    block.push(0x01);
    assert_eq!(decode_rendezvous_ipv6_tlv(&block), None);
}

#[tokio::test]
async fn should_handle_server_nat_notices_over_session() {
    use crate::scripted_server::{Harness, ScriptedServer, connected};
    use njmule_engine::persist::format::server_met::Server;
    use njmule_engine::server::server_session::Notice;

    let server = ScriptedServer::start(12_345, TCP_LOWID_HOLEPUNCH | TCP_NAT_PR_V4).await;
    let mut harness = Harness::new(ObfuscationMode::Disabled);
    let target = Server { ip: u32::from(Ipv4Addr::LOCALHOST), port: server.port(), tags: Vec::new() };
    harness.servers.add(target.clone());
    harness.connect(Some(target));
    let _ = harness.until(connected).await;

    // 1. SERVERIDENT carrying ST_NATT_TOKEN & ST_NATT_PROOF emits Notice::ServerNatConfig.
    let token = [0x42u8; 16];
    let tags = [
        Tag::Hash { name: TagName::id(server_tag::NATT_TOKEN), value: token },
        Tag::Int { name: TagName::id(server_tag::NATT_PROOF), value: 1 },
    ];
    let mut ident_out = PacketWriter::new();
    ident_out.hash16(&[0x10u8; 16]).u32(0x0100_007F).u16(server.port()).count32(tags.len()).unwrap();
    write_ed2k_list(&mut ident_out, &tags, Ed2kTagFormat::New, StringEncoding::Utf8).unwrap();
    server.send(&[Packet::written(protocol::EDONKEY, server::SERVERIDENT, ident_out)]).await;
    let natt_notice = harness.until(|n| matches!(n, Notice::ServerNatConfig(_))).await;
    assert!(matches!(natt_notice, Notice::ServerNatConfig(t) if t.token == Some(token) && t.proof_required));

    // 2. Server pushes 0x61, 0x62, 0x37, 0x46 -> matching Notices emitted.
    let hp_info = HolePunchInfo {
        peer_ip: u32::from(Ipv4Addr::new(198, 51, 100, 7)),
        peer_tcp_port: 4662,
        peer_udp_port: 4672,
        peer_hash: [0x22u8; 16],
        role: HolePunchRole::Initiator,
        peer_id: Some(99_999),
        peer_crypt: Some(0x01),
        own_endpoint: None,
    };
    server.send(&[hp_info.encode()]).await;
    assert!(matches!(
        harness.until(|n| matches!(n, Notice::LowIdHolePunchInfo(_))).await,
        Notice::LowIdHolePunchInfo(got) if got == hp_info
    ));

    let hp_fail = HolePunchFail { target_id: 99_999, reason: 1 };
    server.send(&[hp_fail.encode()]).await;
    assert!(matches!(
        harness.until(|n| matches!(n, Notice::LowIdHolePunchFail(_))).await,
        Notice::LowIdHolePunchFail(got) if got == hp_fail
    ));

    let nat_cb = NatCallbackRequested {
        ip: u32::from(Ipv4Addr::new(198, 51, 100, 8)),
        udp_port: 55_555,
        requester_id: 0,
        flags: 0x80,
        user_hash: Some([0x33u8; 16]),
    };
    server.send(&[nat_cb.encode_tcp()]).await;
    assert!(matches!(
        harness.until(|n| matches!(n, Notice::NatCallbackRequested(_))).await,
        Notice::NatCallbackRequested(got) if got == nat_cb
    ));

    let wake = NatWake { families: NatWake::FAMILY_IPV4 | NatWake::FAMILY_IPV6 };
    server.send(&[wake.encode()]).await;
    assert!(matches!(
        harness.until(|n| matches!(n, Notice::NatWake(_))).await,
        Notice::NatWake(got) if got == wake
    ));
}

#[tokio::test]
async fn should_be_introduced_by_a_server_told_that_we_meet_firewalled_clients() {
    for (traversal_port, introduced) in [(0, false), (4672, true)] {
        let (server, mut harness) = given_a_session(12_345, TCP_LOWID_HOLEPUNCH, traversal_port).await;

        let home = harness.session.introducer();

        assert_eq!(home.is_some(), introduced);
        assert!(home.is_none_or(|home| home.our_id == 12_345 && home.flags == TCP_LOWID_HOLEPUNCH));
        assert!(home.is_none_or(|home| !home.took_callbacks), "the short form of the id");
        harness.disconnect();
        assert_eq!(harness.session.introducer(), None);
        drop(server);
    }
}

#[tokio::test]
async fn should_need_no_introduction_with_a_high_id() {
    let (_server, harness) = given_a_session(crate::scripted_server::HIGH_ID, TCP_LOWID_HOLEPUNCH, 4672).await;

    let home = harness.session.introducer();

    assert_eq!(home, None);
}

async fn given_a_session(
    client_id: u32,
    flags: u32,
    traversal_port: u16,
) -> (crate::scripted_server::ScriptedServer, crate::scripted_server::Harness) {
    use crate::scripted_server::{Harness, ScriptedServer, connected};

    let server = ScriptedServer::start(client_id, flags).await;
    let mut harness = Harness::new(ObfuscationMode::Disabled);
    harness.traversal_port = traversal_port;
    let target = njmule_engine::persist::format::server_met::Server {
        ip: u32::from(Ipv4Addr::LOCALHOST),
        port: server.port(),
        tags: Vec::new(),
    };
    harness.servers.add(target.clone());
    harness.connect(Some(target));
    let _ = harness.until(connected).await;
    (server, harness)
}
