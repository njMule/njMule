// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for server-assisted NAT traversal wire codecs (`ed2k-server`, Lugdunum, foreign callbacks,
//! `PR_NAT`, `SERVER_NATT_KEEPALIVE` token/HMAC proof), `ServerNatCoordinator` path ordering /
//! fallback / limits / split-NAT key IPs, `ExtSX` LowID route tags + buddy offers, `OP_BUDDYCLAIM`
//! over TCP, and `0xB2` failure/handoff/echo/TLV extensions.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::time::{Duration, Instant};

use njmule_engine::config::obfuscation_mode::ObfuscationMode;
use njmule_engine::net::tcp_connection::TcpConnection;
use njmule_engine::peer::buddy_link::BuddyLink;
use njmule_engine::peer::peer_link::{self, Side};
use njmule_engine::peer::server_nat_coordinator::{
    ATTEMPT_TIMEOUT, ECHO_PRIORITY_WINDOW, ENDPOINT_STRETCH_TIMEOUT, FAILED_TARGET_COOLDOWN, FAILURE_FRAME_GAP,
    FailureOutcome, KEY_IP_TTL, KeyIpSource, MAX_CONCURRENT_ATTEMPTS, NatPath, PathCapabilities, RETRY_LATER_COOLDOWN,
    SERVER_KEEPALIVE_INTERVAL, ServerNatCoordinator, TARGET_PER_IP_GAP, crypt_compatible,
};
use njmule_engine::protocol::ed2k::hello::{Hello, MOD_MISC_EXTENDED_SX, MOD_MISC_EXTXS_SKIPTAGS, Ours};
use njmule_engine::protocol::ed2k::nat_traversal_messages::{
    AddrEcho, FAIL_NO_SHARED_TRANSPORT, FAIL_NO_SUCH_BUDDY, FAIL_RATE_LIMITED, FailureFrame, HANDOFF_FLAG_ANSWER,
    HANDOFF_FLAG_CAPS, Handoff, OPTION_QUIC, decode_rendezvous_ipv6_tlv, encode_rendezvous_ipv6_tlv,
};
use njmule_engine::protocol::ed2k::server_messages::{
    TCP_LOWID_HOLEPUNCH, TCP_NAT_PR_V4, TCP_NAT_PR_V6, TCP_NATT_EXTENSION,
};
use njmule_engine::protocol::ed2k::server_nat_messages::{
    BuddyClaim, BuddyRefuseReason, HolePunchFail, HolePunchInfo, HolePunchRequest, HolePunchRole, NatCallbackRequest,
    NatCallbackRequested, NatWake, PrNatMessage, ServerNatTags, ServerNattKeepAlive,
};
use njmule_engine::protocol::ed2k::source_exchange::{Answer, ExtendedAnswer, ExtendedSource, LowIdRoute, Source};
use njmule_engine::protocol::io::{PacketWriter, StringEncoding};
use njmule_engine::protocol::packet::opcodes::server;
use njmule_engine::protocol::packet::{Packet, frame_limits, protocol};
use njmule_engine::protocol::tag::tag_codec::write_ed2k_list;
use njmule_engine::protocol::tag::{Ed2kTagFormat, Tag, TagName, server_tag};
use njmule_engine::server::server_udp::ServerUdp;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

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
    assert_eq!(natt_tags, ServerNatTags { token: Some(token), proof_required: true });
    assert!(matches!(natt_tags.build_keepalive(hash_a, 7), ServerNattKeepAlive::Proof { counter: 7, .. }));
    assert!(matches!(
        ServerNatTags { token: Some(token), proof_required: false }.build_keepalive(hash_a, 1),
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

#[test]
fn should_encode_and_decode_extsx_lowid_routes_relay_safety_and_buddy_offer() {
    let file = [0x12u8; 16];
    let buddy_id = [0x7Eu8; 16];
    let peer_v6: Ipv6Addr = "2001:4860:4860::1".parse().unwrap();
    let buddy_v6: Ipv6Addr = "2001:4860:4860::2".parse().unwrap();

    // Hello advertises MOD_MISC_EXTXS_SKIPTAGS (bit 5) alongside MOD_MISC_EXTENDED_SX.
    let hello = Hello::of(
        [1u8; 16],
        100,
        4662,
        &Ours { nick: "nj", udp_port: 4672, kad_port: 4672, misc_options1: 0, misc_options2: 0 },
        0,
        0,
    )
    .with_ipv6(&peer_v6);
    assert!(hello.supports_extended_source_exchange());
    assert!(hello.supports_extxs_skiptags());
    assert_eq!(hello.mod_misc_options() & (MOD_MISC_EXTENDED_SX | MOD_MISC_EXTXS_SKIPTAGS), 0x21);

    let ext_only = Hello::of(
        [2u8; 16],
        100,
        4662,
        &Ours { nick: "nj", udp_port: 4672, kad_port: 4672, misc_options1: 0, misc_options2: 0 },
        0,
        0,
    )
    .with_extended_source_exchange()
    .with_router_traversal();
    assert!(ext_only.supports_extxs_skiptags());
    assert!(ext_only.supports_quic_traversal());

    let low_source_relayable = ExtendedSource {
        source: Source {
            ip: 0,
            low_id: 98_765,
            port: 4662,
            server_ip: u32::from(Ipv4Addr::new(198, 51, 100, 10)),
            server_port: 4661,
            user_hash: None,
            crypt_options: 0,
            ipv6: Some(peer_v6),
        },
        route: Some(LowIdRoute {
            direct_ip: u32::from(Ipv4Addr::new(198, 51, 100, 20)),
            udp_port: 4672,
            kad_port: 4673,
            buddy_ip: u32::from(Ipv4Addr::new(198, 51, 100, 30)),
            buddy_ipv6: Some(buddy_v6),
            buddy_udp_port: 5672,
            buddy_id: Some(buddy_id),
            relayable_buddy_id: true,
        }),
    };

    // Unverified buddy_id (relayable_buddy_id == false) MUST NOT be written on the wire.
    let low_source_unrelayable = ExtendedSource {
        source: Source {
            ip: 0,
            low_id: 54_321,
            port: 4662,
            server_ip: 0,
            server_port: 0,
            user_hash: None,
            crypt_options: 0,
            ipv6: None,
        },
        route: Some(LowIdRoute {
            buddy_ip: u32::from(Ipv4Addr::new(198, 51, 100, 31)),
            buddy_udp_port: 5673,
            buddy_id: Some([0xEEu8; 16]),
            relayable_buddy_id: false,
            ..LowIdRoute::default()
        }),
    };

    let answer = ExtendedAnswer {
        file,
        sources: vec![low_source_relayable, low_source_unrelayable],
        buddy_offer_kad_port: Some(4672),
    };
    let packet = answer.encode().unwrap();

    // Decoded from a bit-5 peer: relayable_buddy_id preserved on entry 0; entry 1 has no buddy_id on wire.
    let decoded = ExtendedAnswer::decode(&packet, true).unwrap();
    assert_eq!(decoded.file, file);
    assert_eq!(decoded.buddy_offer_kad_port, Some(4672));
    assert_eq!(decoded.sources.len(), 2);
    assert_eq!(decoded.sources[0].source.low_id, 98_765);
    assert!(decoded.sources[0].source.is_low_id());
    let r0 = decoded.sources[0].route.unwrap();
    assert_eq!(r0.direct_ip, u32::from(Ipv4Addr::new(198, 51, 100, 20)));
    assert_eq!((r0.udp_port, r0.kad_port), (4672, 4673));
    assert_eq!(r0.buddy_ipv6, Some(buddy_v6));
    assert_eq!(r0.buddy_id, Some(buddy_id));
    assert!(r0.relayable_buddy_id);

    let r1 = decoded.sources[1].route.unwrap();
    assert_eq!(r1.buddy_id, None);
    assert!(!r1.relayable_buddy_id);

    // Decoded from a non-bit-5 peer: buddy_id is NOT marked relayable.
    let decoded_untrusted = ExtendedAnswer::decode(&packet, false).unwrap();
    assert!(!decoded_untrusted.sources[0].route.unwrap().relayable_buddy_id);

    // Plain Answer::decode_extended omits the trailing buddy-offer record and normalizes htonl(LowID).
    let plain = Answer::decode_extended(&packet).unwrap();
    assert_eq!(plain.sources.len(), 2);
    assert_eq!(plain.sources[0].low_id, 98_765);
    assert_eq!(plain.sources[1].low_id, 54_321);
}

#[test]
fn should_order_paths_fallback_enforce_limits_and_track_split_nat_key_ips() {
    // 1. Ordered path selection
    let all_caps = PathCapabilities {
        same_server_flags: TCP_LOWID_HOLEPUNCH | TCP_NAT_PR_V4 | TCP_NAT_PR_V6 | TCP_NATT_EXTENSION,
        same_server_lugdunum: true,
        foreign_server_natt: true,
        has_kad_buddy: true,
        has_direct_udp: true,
    };
    assert_eq!(
        all_caps.ordered_paths(),
        vec![
            NatPath::Ed2kServer,
            NatPath::PrNat,
            NatPath::Lugdunum,
            NatPath::ForeignCallback,
            NatPath::KadBuddy,
            NatPath::DirectUdp,
        ]
    );

    // 2. Crypt compatibility
    assert!(crypt_compatible(ObfuscationMode::Disabled, 0x01));
    assert!(!crypt_compatible(ObfuscationMode::Disabled, 0x05));
    assert!(crypt_compatible(ObfuscationMode::Supported, 0x05));
    assert!(crypt_compatible(ObfuscationMode::Requested, 0x00));
    assert!(!crypt_compatible(ObfuscationMode::Required, 0x00));
    assert!(crypt_compatible(ObfuscationMode::Required, 0x01));

    // 3. Fallback before endpoint, timeout stretching after endpoint, cooldowns & limits
    let mut coord = ServerNatCoordinator::new();
    let t0 = Instant::now();
    let peer = [0x44u8; 16];
    let caps = PathCapabilities {
        same_server_flags: TCP_LOWID_HOLEPUNCH | TCP_NAT_PR_V4,
        has_kad_buddy: true,
        ..PathCapabilities::default()
    };
    assert_eq!(coord.start_requester(peer, &caps, t0), Some(NatPath::Ed2kServer));
    assert_eq!(coord.active_count(), 1);

    // Path 0 fails before endpoint -> falls back to PrNat.
    assert_eq!(
        coord.report_failure(&peer, None, t0 + Duration::from_secs(2)),
        FailureOutcome::Fallback(NatPath::PrNat)
    );
    assert_eq!(coord.active_attempt(&peer).unwrap().current_path(), Some(NatPath::PrNat));

    // Timeout on PrNat without endpoint -> falls back to KadBuddy.
    let poll = coord.poll_timeouts(t0 + Duration::from_secs(2) + ATTEMPT_TIMEOUT);
    assert_eq!(poll.fallbacks, vec![(peer, NatPath::KadBuddy)]);
    assert!(poll.failed.is_empty());

    // Failure frame reason 2 (rate limited) on final path -> RetryLater (10 min cooldown).
    let t_end = t0 + Duration::from_secs(50);
    assert_eq!(coord.report_failure(&peer, Some(FAIL_RATE_LIMITED), t_end), FailureOutcome::RetryLater);
    assert_eq!(coord.start_requester(peer, &caps, t_end + Duration::from_secs(60)), None);
    assert_eq!(
        coord.start_requester(peer, &caps, t_end + RETRY_LATER_COOLDOWN + Duration::from_secs(1)),
        Some(NatPath::Ed2kServer)
    );

    // Endpoint arrives -> stretches deadline to 25 s; FAIL_NO_SHARED_TRANSPORT ends session immediately.
    let t_ep = t_end + RETRY_LATER_COOLDOWN + Duration::from_secs(40);
    assert!(coord.endpoint_arrived(&peer, SocketAddr::from(([198, 51, 100, 9], 4672)), t_ep));
    assert_eq!(coord.active_attempt(&peer).unwrap().deadline, t_ep + ENDPOINT_STRETCH_TIMEOUT);
    assert_eq!(
        coord.report_failure(&peer, Some(FAIL_NO_SHARED_TRANSPORT), t_ep + Duration::from_secs(1)),
        FailureOutcome::FailedSession
    );
    assert_eq!(coord.start_requester(peer, &caps, t_ep + RETRY_LATER_COOLDOWN), None);

    // 4. Target admission, per-IP 5 s gap, 30 min failed-target cooldown, and failure frame rate limit (3 s)
    let peer_t = [0x55u8; 16];
    let peer_t2 = [0x56u8; 16];
    let ip_t = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 50));
    assert!(coord.admit_target(peer_t, ip_t, NatPath::Ed2kServer, None, t0));
    assert!(!coord.admit_target(peer_t2, ip_t, NatPath::Ed2kServer, None, t0 + Duration::from_secs(2)));
    assert!(coord.admit_target(peer_t2, ip_t, NatPath::Ed2kServer, None, t0 + TARGET_PER_IP_GAP));
    assert!(coord.mark_connected(&peer_t2, t0 + TARGET_PER_IP_GAP + Duration::from_secs(1)));

    // Target failure -> 30 min cooldown.
    let poll_t = coord.poll_timeouts(t0 + ATTEMPT_TIMEOUT);
    assert_eq!(poll_t.failed, vec![peer_t]);
    assert!(!coord.admit_target(
        peer_t,
        ip_t,
        NatPath::Ed2kServer,
        None,
        t0 + ATTEMPT_TIMEOUT + Duration::from_secs(60)
    ));
    assert!(coord.admit_target(
        peer_t,
        ip_t,
        NatPath::Ed2kServer,
        None,
        t0 + ATTEMPT_TIMEOUT + FAILED_TARGET_COOLDOWN + Duration::from_secs(1)
    ));
    assert!(coord.mark_connected(&peer_t, t0 + ATTEMPT_TIMEOUT + FAILED_TARGET_COOLDOWN + Duration::from_secs(2)));

    // Failure frame rate-limit (1 per addr / 3 s) & FAIL_NO_SUCH_BUDDY.
    let addr = SocketAddr::from(([198, 51, 100, 88], 4672));
    assert!(coord.allow_failure_frame(addr, t0));
    assert!(!coord.allow_failure_frame(addr, t0 + Duration::from_secs(1)));
    assert!(coord.allow_failure_frame(addr, t0 + FAILURE_FRAME_GAP));
    assert_eq!(FAIL_NO_SUCH_BUDDY, 3);

    // 5. Concurrency cap (MAX_CONCURRENT_ATTEMPTS = 32)
    let mut cap_coord = ServerNatCoordinator::new();
    for i in 0..MAX_CONCURRENT_ATTEMPTS {
        let mut h = [0u8; 16];
        h[0] = (i + 1) as u8;
        assert!(cap_coord.start_requester(h, &caps, t0).is_some());
    }
    assert_eq!(cap_coord.start_requester([0xFFu8; 16], &caps, t0), None);

    // 6. Keepalive cadence & proof counter
    let token = [0x99u8; 16];
    coord.set_server_nat_tags(ServerNatTags { token: Some(token), proof_required: true });
    let ka1 = coord.next_keepalive([0x11u8; 16], false, t0).unwrap();
    assert!(ka1.verify_proof(&token));
    assert!(coord.next_keepalive([0x11u8; 16], false, t0 + Duration::from_secs(5)).is_none());
    let ka2 = coord.next_keepalive([0x11u8; 16], false, t0 + SERVER_KEEPALIVE_INTERVAL).unwrap();
    assert!(ka2.verify_proof(&token));
    assert_ne!(ka1, ka2);

    // 7. Split TCP/UDP key IP priority (echo < 60 s beats server) & 1 h TTL
    let our_ip_addr = Ipv4Addr::new(203, 0, 113, 1);
    let our_ip = Some(our_ip_addr);
    let split_srv = Ipv4Addr::new(203, 0, 113, 2);
    let split_echo = Ipv4Addr::new(203, 0, 113, 3);
    assert!(coord.record_key_ip(ip_t, split_srv, our_ip, KeyIpSource::Server, t0));
    assert_eq!(coord.key_ip_for(ip_t, t0), Some(split_srv));
    assert!(coord.record_key_ip(ip_t, split_echo, our_ip, KeyIpSource::PeerEcho, t0 + Duration::from_secs(5)));
    assert_eq!(coord.key_ip_for(ip_t, t0 + Duration::from_secs(6)), Some(split_echo));
    // Server update within 60 s of echo is ignored.
    assert!(!coord.record_key_ip(ip_t, split_srv, our_ip, KeyIpSource::Server, t0 + Duration::from_secs(20)));
    // Server update after 60 s is accepted.
    assert!(coord.record_key_ip(
        ip_t,
        split_srv,
        our_ip,
        KeyIpSource::Server,
        t0 + Duration::from_secs(5) + ECHO_PRIORITY_WINDOW
    ));
    // Expired after 1 h.
    assert_eq!(coord.key_ip_for(ip_t, t0 + Duration::from_secs(5) + ECHO_PRIORITY_WINDOW + KEY_IP_TTL), None);
    // Matching our public IP clears any override.
    assert!(coord.record_key_ip(ip_t, split_srv, our_ip, KeyIpSource::Server, t0));
    assert!(!coord.record_key_ip(ip_t, our_ip_addr, our_ip, KeyIpSource::Server, t0));
    assert_eq!(coord.key_ip_for(ip_t, t0), None);
}

#[tokio::test]
async fn should_handle_tcp_buddy_claim_accept_and_refuse_reasons() {
    use njmule_engine::net::tcp_connection::FrameReader;

    let clock = Instant::now();
    let mut buddy = BuddyLink::new(Box::new(move || clock), Box::new(|_| false));
    buddy.set_served_limit(1);

    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await.unwrap();
    let addr = listener.local_addr().unwrap();

    // Open connection #1
    let (client1, server1) = tokio::join!(TcpStream::connect(addr), listener.accept());
    let (c1_read, _c1_write) = client1.unwrap().into_split();
    let mut reader1 = FrameReader::new(c1_read, None);
    let (s1, s1_remote) = server1.unwrap();
    let (s1_in, s1_out) = s1.into_split();
    let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
    let link1 =
        peer_link::start(1, TcpConnection::over(s1_in, s1_out, s1_remote, None, frame_limits::client), ev_tx.clone());
    let ip1 = u32::from(Ipv4Addr::new(198, 51, 100, 1));

    // Verify peer_link routes OP_BUDDYCLAIM to Side::Buddy.
    assert_eq!(peer_link::side_of(&BuddyClaim::Claim([1u8; 16]).encode()), Side::Buddy);

    // Not open -> NotEligible.
    assert_eq!(
        buddy.handle_tcp_buddy_claim(link1.clone(), ip1, BuddyClaim::Claim([1u8; 16]), false),
        BuddyClaim::Refuse(BuddyRefuseReason::NotEligible)
    );
    let p_not_elig = tokio::time::timeout(Duration::from_secs(2), reader1.read_packet(&frame_limits::client))
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(BuddyClaim::decode(&p_not_elig).unwrap(), BuddyClaim::Refuse(BuddyRefuseReason::NotEligible));

    // Open -> Accept.
    assert_eq!(
        buddy.handle_tcp_buddy_claim(link1.clone(), ip1, BuddyClaim::Claim([1u8; 16]), true),
        BuddyClaim::Accept
    );
    let p_accept = tokio::time::timeout(Duration::from_secs(2), reader1.read_packet(&frame_limits::client))
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(BuddyClaim::decode(&p_accept).unwrap(), BuddyClaim::Accept);

    // Same IP again -> AlreadyServed.
    assert_eq!(
        buddy.handle_tcp_buddy_claim(link1, ip1, BuddyClaim::Claim([2u8; 16]), true),
        BuddyClaim::Refuse(BuddyRefuseReason::AlreadyServed)
    );

    // Different IP while limit (1) is full -> Busy.
    let (client2, server2) = tokio::join!(TcpStream::connect(addr), listener.accept());
    let (c2_read, _c2_write) = client2.unwrap().into_split();
    let mut reader2 = FrameReader::new(c2_read, None);
    let (s2, s2_remote) = server2.unwrap();
    let (s2_in, s2_out) = s2.into_split();
    let link2 = peer_link::start(2, TcpConnection::over(s2_in, s2_out, s2_remote, None, frame_limits::client), ev_tx);
    assert_eq!(
        buddy.handle_tcp_buddy_claim(
            link2,
            u32::from(Ipv4Addr::new(198, 51, 100, 2)),
            BuddyClaim::Claim([3u8; 16]),
            true
        ),
        BuddyClaim::Refuse(BuddyRefuseReason::Busy)
    );
    let p_busy = tokio::time::timeout(Duration::from_secs(2), reader2.read_packet(&frame_limits::client))
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(BuddyClaim::decode(&p_busy).unwrap(), BuddyClaim::Refuse(BuddyRefuseReason::Busy));
}

#[tokio::test]
async fn should_exchange_pr_nat_datagrams_over_server_udp() {
    let (tx_a, mut rx_a) = mpsc::unbounded_channel();
    let (tx_b, mut rx_b) = mpsc::unbounded_channel();
    let udp_a = ServerUdp::open(0, tx_a).await.unwrap();
    let udp_b = ServerUdp::open(0, tx_b).await.unwrap();
    let addr_a = SocketAddr::from((Ipv4Addr::LOCALHOST, udp_a.port()));
    let addr_b = SocketAddr::from((Ipv4Addr::LOCALHOST, udp_b.port()));

    let reg = PrNatMessage::Register([0xABu8; 16]);
    udp_a.send_pr_nat(addr_b, &reg).unwrap();
    let (_from, pkt) = tokio::time::timeout(Duration::from_secs(2), rx_b.recv()).await.unwrap().unwrap();
    assert_eq!(PrNatMessage::from_packet(&pkt).unwrap(), reg);

    let ack = PrNatMessage::RegisterAckV4(SocketAddrV4::new(Ipv4Addr::new(198, 51, 100, 9), 4672));
    udp_b.send_pr_nat(addr_a, &ack).unwrap();
    let (_from2, pkt2) = tokio::time::timeout(Duration::from_secs(2), rx_a.recv()).await.unwrap().unwrap();
    assert_eq!(PrNatMessage::from_packet(&pkt2).unwrap(), ack);

    udp_a.close().await;
    udp_b.close().await;
}

#[tokio::test]
async fn should_handle_server_nat_notices_and_holepunch_request_over_session() {
    use crate::scripted_server::{Harness, ScriptedServer, WAIT, connected};
    use njmule_engine::persist::format::server_met::Server;
    use njmule_engine::server::server_session::Notice;

    let server = ScriptedServer::start(12_345, TCP_LOWID_HOLEPUNCH | TCP_NAT_PR_V4).await;
    let mut harness = Harness::new(ObfuscationMode::Disabled);
    let target = Server { ip: u32::from(Ipv4Addr::LOCALHOST), port: server.port(), tags: Vec::new() };
    harness.servers.add(target.clone());
    harness.connect(Some(target));
    let _ = harness.until(connected).await;

    // 1. Send LOWID_HOLEPUNCH_REQUEST (0x60) over live session.
    assert!(harness.session.request_lowid_holepunch(99_999, 4672));
    let req_pkt = server.next(server::LOWID_HOLEPUNCH_REQUEST, WAIT).await.unwrap();
    assert_eq!(HolePunchRequest::decode(&req_pkt).unwrap(), HolePunchRequest { target_id: 99_999, udp_port: 4672 });

    // 2. SERVERIDENT carrying ST_NATT_TOKEN & ST_NATT_PROOF emits Notice::ServerNatConfig.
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

    // 3. Server pushes 0x61, 0x62, 0x37, 0x46 -> matching Notices emitted.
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
