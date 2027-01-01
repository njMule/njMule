// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Answers of every version and the
//! extended form, and requests.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::net::{Ipv4Addr, Ipv6Addr};

use njmule_engine::protocol::ed2k::hello::{self, Hello, Ours};
use njmule_engine::protocol::ed2k::server_messages::LOW_ID_LIMIT;
use njmule_engine::protocol::ed2k::source_exchange::{
    self, Answer, BuddyOffer, BuddyRoute, EXTENDED_VERSION, ExtendedAnswer, ExtendedSource, MAX_SOURCES, Request,
    Route, Source, VERSION,
};
use njmule_engine::protocol::io::PacketWriter;
use njmule_engine::protocol::packet::{Packet, protocol};

const FILE: [u8; 16] = [0xAB; 16];
const USER: [u8; 16] = [0xCD; 16];

fn ip(a: u8, b: u8, c: u8, d: u8) -> u32 {
    u32::from(Ipv4Addr::new(a, b, c, d))
}

fn ipv6() -> Ipv6Addr {
    "2001:db8::1".parse().unwrap()
}

fn high_id_source(crypt_options: u8) -> Source {
    Source {
        ip: ip(1, 2, 3, 4),
        low_id: 0,
        port: 4662,
        server_ip: ip(9, 9, 9, 9),
        server_port: 4661,
        user_hash: Some(USER),
        crypt_options,
        ipv6: None,
    }
}

fn low_id_source() -> Source {
    Source {
        ip: 0,
        low_id: 1234,
        port: 4663,
        server_ip: 0,
        server_port: 0,
        user_hash: Some(USER),
        crypt_options: 0,
        ipv6: None,
    }
}

// Firewalled on a server and on Kad, with a buddy.
fn firewalled() -> ExtendedSource {
    let source = Source {
        server_ip: ip(9, 9, 9, 9),
        server_port: 4661,
        crypt_options: 0x0B,
        ipv6: Some(ipv6()),
        ..low_id_source()
    };
    let id = std::array::from_fn(|at| u8::try_from(at * 0x11).unwrap());
    let buddy = Some(BuddyRoute { ip: ip(5, 6, 7, 8), udp_port: 4674, id });
    ExtendedSource { source, route: Route { ip: ip(1, 2, 3, 4), udp_port: 4672, kad_port: 4673, buddy } }
}

// A client on a server that takes obfuscation, direct callbacks and connections through its router.
fn hello(client_id: u32) -> Hello {
    let misc_options2 = hello::MISC2_SUPPORTS_CRYPT | hello::MISC2_DIRECT_UDP_CALLBACK;
    let ours = Ours { nick: "told", udp_port: 4673, kad_port: 4674, misc_options1: 0, misc_options2 };
    Hello::of(USER, client_id, 4663, &ours, ip(9, 9, 9, 9), 4661).with_router_traversal()
}

fn extended(hex: &str) -> ExtendedAnswer {
    ExtendedAnswer::decode(&received(hex), true).unwrap()
}

fn answer(version: u8, sources: Vec<Source>) -> Answer {
    Answer { version, file: FILE, sources }
}

fn payload(version: u8, sources: Vec<Source>) -> String {
    hex::encode(answer(version, sources).encode().unwrap().payload())
}

fn received(hex: &str) -> Packet {
    Packet::of(protocol::EMULE, 0x84, hex::decode(hex).unwrap())
}

#[test]
fn should_write_ids_in_ed2k_order_up_to_version_two() {
    let written = payload(2, vec![high_id_source(3)]);

    assert!(written.starts_with(&format!("02{}0100010203043612", "ab".repeat(16))), "{written}");
}

#[test]
fn should_write_ids_in_host_order_from_version_three() {
    let written = payload(4, vec![high_id_source(3)]);

    assert!(written.starts_with(&format!("04{}0100040302013612", "ab".repeat(16))), "{written}");
    assert!(written.ends_with(&format!("{}03", "cd".repeat(16))), "{written}");
}

#[test]
fn should_round_trip_an_answer_in_every_version() {
    for version in 1..=VERSION {
        let sent = answer(version, vec![high_id_source(1), low_id_source()]);

        let decoded = Answer::decode(&sent.encode().unwrap()).unwrap();

        assert_eq!(decoded.version, version);
        assert_eq!((decoded.sources[0].ip, decoded.sources[0].port), (ip(1, 2, 3, 4), 4662), "version {version}");
        assert_eq!(decoded.sources[0].server_ip, ip(9, 9, 9, 9), "version {version}");
        assert!(decoded.sources[1].is_low_id(), "version {version}");
        assert_eq!(decoded.sources[1].low_id, 1234, "version {version}");
        assert_eq!(decoded.sources[0].user_hash, (version >= 2).then_some(USER), "version {version}");
        assert_eq!(decoded.sources[0].crypt_options, u8::from(version >= 4), "version {version}");
    }
}

#[test]
fn should_read_a_low_id_with_its_bytes_swapped_as_a_low_id_not_an_address_ending_in_zero() {
    let ab = "ab".repeat(16);
    let cd = "cd".repeat(16);

    let decoded =
        Answer::decode(&received(&["03", &ab, "0100", "000004d2", "3612", "00000000", "0000", &cd].concat())).unwrap();

    assert!(decoded.sources[0].is_low_id());
    assert_eq!(decoded.sources[0].low_id, 1234);
}

#[test]
fn should_put_the_version_and_options_before_the_file_in_a_request() {
    assert_eq!(hex::encode(source_exchange::request(&FILE).payload()), format!("040000{}", "ab".repeat(16)));
}

#[test]
fn should_decode_a_source_request() {
    assert_eq!(Request::decode(&source_exchange::request(&FILE)), Ok(Request { version: 4, file: FILE }));
}

#[test]
fn should_carry_the_most_sources_its_reader_takes() {
    let sent = answer(4, vec![low_id_source(); MAX_SOURCES]);

    assert_eq!(Answer::decode(&sent.encode().unwrap()).map(|a| a.sources.len()), Ok(MAX_SOURCES));
}

#[test]
fn should_refuse_to_carry_more_sources_than_its_reader_takes() {
    assert!(answer(4, vec![low_id_source(); MAX_SOURCES + 1]).encode().is_err());
}

#[test]
fn should_refuse_an_answer_whose_size_does_not_match() {
    assert!(Answer::decode(&received(&format!("04{}0200{}", "ab".repeat(16), "00".repeat(29)))).is_err());
}

#[test]
fn should_refuse_an_answer_of_an_unknown_version() {
    assert!(Answer::decode(&received(&format!("07{}0000", "ab".repeat(16)))).is_err());
}

#[test]
fn should_read_every_source_as_an_address_or_a_low_id() {
    for version in 1..=VERSION {
        for id in [0u32, 1, 0x00FF_FFFF, 0x0100_0000, 0x0100_0001, 0x1234_5600, 0xFFFF_FFFF, 0x8000_0000, 0xAB00_0000] {
            let mut out = PacketWriter::new();
            out.u8(version).hash16(&FILE).u16(1).bytes(&id.to_le_bytes()).u16(4662).u32(0).u16(0);
            if version >= 2 {
                out.hash16(&USER);
            }
            if version >= 4 {
                out.u8(0);
            }

            let source = Answer::decode(&Packet::written(protocol::EMULE, 0x84, out)).unwrap().sources[0];

            if source.is_low_id() {
                assert!(source.low_id < LOW_ID_LIMIT, "id {id:#x} version {version}");
            } else {
                assert_ne!(source.ip, 0, "id {id:#x} version {version}");
                if version >= 3 {
                    assert_ne!(source.ip & 0xFF, 0, "no address ends in .0: id {id:#x} version {version}");
                }
            }
        }
    }
}

#[test]
fn should_read_an_extended_answer_and_skip_the_tags_it_does_not_know() {
    let decoded = extended(
        &[
            &format!("01{}0100010203043612", "ab".repeat(16)),
            "04",
            // A tag of no client, then the server and the IPv6 address.
            "837705060708",
            "83ba09090909",
            "88bb3512",
            "81ae20010db8000000000000000000000001",
        ]
        .concat(),
    );

    let source = decoded.sources[0].source;
    assert_eq!((source.ip, source.port), (ip(1, 2, 3, 4), 4662));
    assert_eq!(source.server_ip, ip(9, 9, 9, 9));
    assert_eq!(source.ipv6, Some(ipv6()));
    assert_eq!(source.user_hash, None);
}

#[test]
fn should_round_trip_an_extended_answer() {
    let with_ipv6 = Source { ipv6: Some(ipv6()), ..high_id_source(3) };
    let sent = ExtendedAnswer {
        file: FILE,
        sources: vec![with_ipv6.into(), Source::ipv6_only(ipv6(), 4664, None).into(), firewalled()],
        offer: Some(BuddyOffer { ip: ip(7, 7, 7, 7), tcp_port: 4665, kad_port: 4675 }),
    };

    let decoded = ExtendedAnswer::decode(&sent.encode(true).unwrap(), true);

    assert_eq!(decoded, Ok(sent));
}

#[test]
fn should_write_a_low_id_and_the_ways_to_it_in_network_order() {
    let sent = ExtendedAnswer { file: FILE, sources: vec![firewalled()], offer: None };

    let written = hex::encode(sent.encode(true).unwrap().payload());

    let record = [
        "000004d23712",
        "0a", // the LowID, the port and ten tags
        "83ba09090909",
        "88bb3512", // its server
        "81ae20010db8000000000000000000000001",
        "83b001020304",
        "83f940124112", // its address, and its Kad and UDP ports there
        "83fc05060708",
        "88fd4212", // its buddy, by address and id
        "81bf00112233445566778899aabbccddeeff",
        "81bccdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd",
        "89be0b", // its user hash and connect options
    ];
    assert_eq!(written, format!("01{}0100{}", "ab".repeat(16), record.concat()));
}

#[test]
fn should_put_an_offer_last_as_a_source_at_our_own_address() {
    let offer = BuddyOffer { ip: ip(7, 8, 9, 10), tcp_port: 4662, kad_port: 4672 };
    let sent = ExtendedAnswer { file: FILE, sources: Vec::new(), offer: Some(offer) };

    let written = hex::encode(sent.encode(true).unwrap().payload());

    assert_eq!(written, format!("01{}01000708090a36120188bd4012", "ab".repeat(16)));
}

#[test]
fn should_keep_the_user_hash_from_clients_that_give_up_at_a_tag_they_do_not_know() {
    let sent = ExtendedAnswer { file: FILE, sources: vec![firewalled()], offer: None };

    let written = hex::encode(sent.encode(false).unwrap().payload());

    assert!(!written.contains("81bc") && !written.contains("89be"), "{written}");
    assert!(written.contains("81bf"), "the buddy is known to all: {written}");
}

#[test]
fn should_take_the_buddy_of_a_source_only_from_clients_that_tell_usable_ids() {
    let packet = ExtendedAnswer { file: FILE, sources: vec![firewalled()], offer: None }.encode(true).unwrap();

    for (skips_tags, buddy) in [(true, firewalled().route.buddy), (false, None)] {
        let decoded = ExtendedAnswer::decode(&packet, skips_tags).unwrap();

        assert_eq!(decoded.sources[0].route, Route { buddy, ..firewalled().route });
    }
}

#[test]
fn should_leave_out_the_ways_to_a_source_with_an_address_of_its_own() {
    // An address and ports as for a LowID, with the id of a HighID.
    let decoded = extended(&format!("01{}010001020304361202{}", "ab".repeat(16), "83b00506070883f940124112"));

    assert_eq!(decoded.sources[0].route, Route::default());
}

#[test]
fn should_tell_of_a_firewalled_client_what_its_hello_says() {
    let told = ExtendedSource::firewalled(&hello(1234), Ipv4Addr::new(1, 2, 3, 4)).unwrap();

    assert_eq!((told.source.low_id, told.source.port, told.source.user_hash), (1234, 4663, Some(USER)));
    assert_eq!((told.source.server_ip, told.source.server_port), (ip(9, 9, 9, 9), 4661));
    // Obfuscation taken, direct callbacks, uTP and QUIC.
    assert_eq!(told.source.crypt_options, 0x01 | 0x08 | 0x40 | 0x80);
    assert_eq!(told.route, Route { ip: ip(1, 2, 3, 4), udp_port: 4673, kad_port: 4674, buddy: None });
}

#[test]
fn should_not_tell_the_address_of_a_firewalled_client_on_our_own_network() {
    let told = ExtendedSource::firewalled(&hello(1234), Ipv4Addr::new(192, 168, 1, 2)).unwrap();

    assert_eq!((told.route.ip, told.source.crypt_options & 0x08), (0, 0));
}

#[test]
fn should_take_no_client_with_an_address_of_its_own_for_a_firewalled_one() {
    for id in [0, LOW_ID_LIMIT, u32::MAX] {
        assert_eq!(ExtendedSource::firewalled(&hello(id), Ipv4Addr::new(1, 2, 3, 4)), None, "id {id:#x}");
    }
}

#[test]
fn should_leave_sources_at_an_ipv6_address_alone_out_of_an_answer_of_the_other_form() {
    let sent = answer(4, vec![high_id_source(1), Source::ipv6_only(ipv6(), 4664, None)]);

    assert_eq!(Answer::decode(&sent.encode().unwrap()).map(|a| a.sources.len()), Ok(1));
}

#[test]
fn should_ask_for_the_extended_form_with_version_one() {
    let packet = source_exchange::request_in_version(&FILE, EXTENDED_VERSION);

    assert_eq!(hex::encode(packet.payload()), format!("010000{}", "ab".repeat(16)));
}

// Garbage is read or refused as malformed: never a panic.
proptest::proptest! {
    #[test]
    fn should_only_fail_with_decode_exception_on_garbage_read_as_an_extended_answer(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..=200)) {
        let _ = njmule_engine::protocol::ed2k::source_exchange::ExtendedAnswer::decode(&Packet::of(protocol::EMULE, 0x84, data), true);
    }

    #[test]
    fn should_only_fail_with_decode_exception_on_garbage_read_as_an_answer(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..=200)) {
        let _ = njmule_engine::protocol::ed2k::source_exchange::Answer::decode(&Packet::of(protocol::EMULE, 0x84, data));
    }

    #[test]
    fn should_only_fail_with_decode_exception_on_garbage_read_as_a_request(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..=200)) {
        let _ = njmule_engine::protocol::ed2k::source_exchange::Request::decode(&Packet::of(protocol::EMULE, 0x83, data));
    }
}

#[test]
fn should_refuse_to_write_an_answer_of_an_unknown_version() {
    for version in [0, VERSION + 1] {
        assert!(answer(version, vec![low_id_source()]).encode().is_err(), "version {version}");
    }
}

#[test]
fn should_refuse_an_extended_answer_of_more_sources_than_its_reader_takes() {
    let count = u16::try_from(MAX_SOURCES + 1).unwrap();

    let decoded = ExtendedAnswer::decode(
        &received(&format!("01{}{}", hex::encode(FILE), hex::encode(count.to_le_bytes()))),
        true,
    );

    assert!(decoded.is_err());
}
