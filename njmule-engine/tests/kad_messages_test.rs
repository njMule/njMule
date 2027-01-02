// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Ids by words, addresses in host order,
//! round trips of every message, answers and keyword publishes split to their size and counts too large for their
//! fields.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::net::Ipv4Addr;

use njmule_engine::kad::uint128::UInt128;
use njmule_engine::protocol::crypt::datagram_obfuscation;
use njmule_engine::protocol::kad::kad_messages::{
    self, Answer, BootstrapAnswer, Contact, Entry, FirewallCheck, Hello, KeywordPublish, KeywordSearch,
    MAX_LOOKUP_CONTACTS, MAX_PUBLISH_PACKETS, MAX_PUBLISHED_FILES, PublishAnswer, Request, SearchAnswer, Sender,
    SourcePublish, SourceSearch, VERSION,
};
use njmule_engine::protocol::packet::opcodes::kad;
use njmule_engine::protocol::packet::{Packet, packing, protocol, udp_framing};
use njmule_engine::protocol::tag::{Tag, TagName};

const ID: UInt128 = UInt128(0x0011_2233_4455_6677_8899_AABB_CCDD_EEFF);
const OTHER: UInt128 = UInt128(0xFFEE_DDCC_BBAA_9988_7766_5544_3322_1100);

fn host(a: u8, b: u8, c: u8, d: u8) -> u32 {
    u32::from(Ipv4Addr::new(a, b, c, d))
}

fn contact() -> Contact {
    Contact { id: OTHER, ip: host(1, 2, 3, 4), udp_port: 4672, tcp_port: 4662, version: 10 }
}

fn named(id: UInt128, name: &str) -> Entry {
    Entry { id, tags: vec![Tag::String { name: TagName::id(0x01), value: name.to_owned() }] }
}

fn entry() -> Entry {
    named(OTHER, "a file name.iso")
}

fn empty_entry() -> Entry {
    Entry { id: OTHER, tags: Vec::new() }
}

fn hello() -> Hello {
    Hello {
        sender: Sender { id: ID, tcp_port: 4662, version: VERSION },
        tags: vec![Tag::Int { name: TagName::id(0xFC), value: 4672 }],
    }
}

fn split(results: &[Entry]) -> Vec<Packet> {
    SearchAnswer::split(OTHER, ID, results, 1420).unwrap()
}

fn results_in(answers: &[Packet]) -> usize {
    answers.iter().map(|p| SearchAnswer::decode(p).unwrap().results.len()).sum()
}

#[test]
fn should_encode_ids_by_words_and_addresses_in_host_order() {
    let packet = Answer { target: ID, contacts: vec![contact()] }.encode().unwrap();

    assert_eq!(
        hex::encode(packet.payload()),
        [
            "33221100", "77665544", "bbaa9988", "ffeeddcc", "01", "ccddeeff", "8899aabb", "44556677", "00112233",
            "04030201", "4012", "3612", "0a",
        ]
        .concat()
    );
}

#[test]
fn should_round_trip_an_answer() {
    let sent = Answer { target: ID, contacts: vec![contact()] };

    assert_eq!(Answer::decode(&sent.encode().unwrap()), Ok(sent));
}

#[test]
fn should_round_trip_a_lookup_request_for_one_to_thirty_one_contacts() {
    for count in [1, 11, MAX_LOOKUP_CONTACTS] {
        let sent = Request { count, target: ID, receiver: OTHER };

        assert_eq!(Request::decode(&sent.encode().unwrap()), Ok(sent), "count {count}");
    }
}

#[test]
fn should_refuse_a_lookup_request_for_any_other_number_of_contacts() {
    for count in [0, MAX_LOOKUP_CONTACTS + 1, 0x20, 0xFF] {
        let error = Request { count, target: ID, receiver: OTHER }.encode().unwrap_err();

        assert!(error.to_string().contains(&format!("count {count}")), "{error}");
    }
}

#[test]
fn should_round_trip_a_hello() {
    assert_eq!(Hello::decode(&hello().encode(false).unwrap()), Ok(hello()));
}

#[test]
fn should_give_the_hello_answer_its_own_opcode() {
    assert_eq!(hello().encode(true).unwrap().opcode(), 0x19);
}

#[test]
fn should_round_trip_a_bootstrap_answer() {
    let sent = BootstrapAnswer {
        sender: Sender { id: ID, tcp_port: 4662, version: 10 },
        contacts: vec![Contact { id: OTHER, ip: host(5, 6, 7, 8), udp_port: 1, tcp_port: 2, version: 9 }],
    };

    assert_eq!(BootstrapAnswer::decode(&sent.encode().unwrap()), Ok(sent));
}

#[test]
fn should_round_trip_a_hello_ack() {
    assert_eq!(kad_messages::decode_hello_ack(&kad_messages::hello_ack(&ID)), Ok(ID));
}

#[test]
fn should_round_trip_a_pong() {
    assert_eq!(kad_messages::decode_pong(&kad_messages::pong(4672)), Ok(4672));
}

#[test]
fn should_round_trip_a_firewall_answer() {
    let ip = host(9, 8, 7, 6);

    assert_eq!(kad_messages::decode_firewall_answer(&kad_messages::firewall_answer(ip)), Ok(ip));
}

#[test]
fn should_round_trip_a_firewall_check() {
    let sent = FirewallCheck { tcp_port: 4662, user_hash: OTHER, connect_options: 1 };

    assert_eq!(FirewallCheck::decode(&sent.encode()), Ok(sent));
}

#[test]
fn should_round_trip_a_keyword_search() {
    let sent = KeywordSearch { target: ID, start: 0, expression: vec![1, 3, 0, b'a', b'b', b'c'] };

    assert_eq!(KeywordSearch::decode(&sent.encode()), Ok(sent));
}

#[test]
fn should_flag_the_start_of_a_keyword_search() {
    let packet = KeywordSearch { target: ID, start: 0, expression: vec![1, 3, 0, b'a', b'b', b'c'] }.encode();

    assert!(hex::encode(packet.payload()).contains("0080"));
}

#[test]
fn should_round_trip_a_source_search() {
    let sent = SourceSearch { target: ID, start: 0, size: 5_000_000_000 };

    assert_eq!(SourceSearch::decode(&sent.encode()), Ok(sent));
}

#[test]
fn should_round_trip_a_keyword_publish() {
    let sent = KeywordPublish { keyword: ID, files: vec![entry()] };

    assert_eq!(KeywordPublish::decode(&sent.encode().unwrap()), Ok(sent));
}

#[test]
fn should_round_trip_a_source_publish() {
    let sent = SourcePublish { file: ID, source: OTHER, tags: entry().tags };

    assert_eq!(SourcePublish::decode(&sent.encode().unwrap()), Ok(sent));
}

#[test]
fn should_round_trip_a_publish_answer() {
    let sent = PublishAnswer { target: ID, load: 7 };

    assert_eq!(PublishAnswer::decode(&sent.encode()), Ok(sent));
}

/// Files published under a keyword, and the packets they go out in.
struct Publishing {
    files: Vec<Entry>,
    packets: Vec<Packet>,
    taken: usize,
}

impl Publishing {
    fn new() -> Self {
        Self { files: Vec::new(), packets: Vec::new(), taken: 0 }
    }

    // Ids and names that packing hardly makes smaller.
    fn given_files_with_names_of(&mut self, count: usize, name_length: usize) {
        for _ in 0..count {
            let name: String = (0..name_length).map(|_| char::from(rand::random_range(b'a'..=b'z'))).collect();
            self.files.push(named(UInt128(rand::random()), &name));
        }
    }

    fn given_files_that_pack_well(&mut self, count: usize) {
        self.files.extend((0..count).map(|_| entry()));
    }

    fn given_a_file_that_cannot_be_written(&mut self) {
        self.files.push(named(OTHER, &"x".repeat(0x10000)));
    }

    fn when_they_are_split(&mut self) {
        (self.packets, self.taken) = KeywordPublish::split(ID, &self.files);
    }

    fn then_the_packets_carry_files(&self, counts: &[usize]) {
        let carried: Vec<usize> = self.packets.iter().map(|packet| files_in(packet).len()).collect();
        assert_eq!(carried, counts);
    }

    fn then_there_are_as_many_packets_as_a_node_takes(&self) {
        assert_eq!(self.packets.len(), MAX_PUBLISH_PACKETS);
    }

    fn then_the_packets_carry_the_first_files_in_order(&self) {
        let carried: Vec<Entry> = self.packets.iter().flat_map(files_in).collect();
        assert_eq!(carried, self.files[..self.taken]);
    }

    fn then_files_were_taken(&self, taken: usize) {
        assert_eq!(self.taken, taken);
    }

    fn then_files_are_left(&self) {
        assert!(self.taken > 0 && self.taken < self.files.len(), "{} taken", self.taken);
    }

    fn then_no_datagram_is_larger_than(&self, bytes: usize) {
        for packet in &self.packets {
            assert!(datagram(packet) <= bytes, "a datagram of {} bytes", datagram(packet));
        }
    }

    // One more file would not have fitted.
    fn then_every_packet_but_the_last_is_full(&self, bytes: usize) {
        let mut next = 0;
        for packet in &self.packets[..self.packets.len() - 1] {
            let more = next + files_in(packet).len() + 1;
            let fuller = KeywordPublish { keyword: ID, files: self.files[next..more].to_vec() }.encode().unwrap();
            assert!(datagram(&fuller) > bytes, "room for another file");
            next = more - 1;
        }
    }
}

fn files_in(packet: &Packet) -> Vec<Entry> {
    KeywordPublish::decode(packet).unwrap().files
}

// The bytes of the IPv4 datagram that carries `packet` to a node, packed and obfuscated.
fn datagram(packet: &Packet) -> usize {
    let framed = udp_framing::encode(&packing::for_datagram(packet));
    let id = Some(&[7; 16]);
    20 + 8 + datagram_obfuscation::encrypt_for_kad(&framed, id, 1, 2, &mut rand::rng()).unwrap().len()
}

#[test]
fn should_split_a_keyword_publish_into_full_datagrams_of_1420_bytes_at_most() {
    let mut publishing = Publishing::new();
    publishing.given_files_with_names_of(150, 60);

    publishing.when_they_are_split();

    publishing.then_no_datagram_is_larger_than(1420);
    publishing.then_every_packet_but_the_last_is_full(1420);
    publishing.then_there_are_as_many_packets_as_a_node_takes();
    publishing.then_the_packets_carry_the_first_files_in_order();
    publishing.then_files_are_left();
}

#[test]
fn should_put_at_most_fifty_files_in_a_keyword_publish() {
    let mut publishing = Publishing::new();
    publishing.given_files_that_pack_well(MAX_PUBLISHED_FILES + 1);

    publishing.when_they_are_split();

    publishing.then_the_packets_carry_files(&[MAX_PUBLISHED_FILES, 1]);
    publishing.then_files_were_taken(MAX_PUBLISHED_FILES + 1);
}

#[test]
fn should_publish_a_file_too_large_for_a_datagram_alone() {
    let mut publishing = Publishing::new();
    publishing.given_files_that_pack_well(1);
    publishing.given_files_with_names_of(1, 4000);
    publishing.given_files_that_pack_well(1);

    publishing.when_they_are_split();

    publishing.then_the_packets_carry_files(&[1, 1, 1]);
    publishing.then_files_were_taken(3);
}

#[test]
fn should_leave_out_of_a_keyword_publish_a_file_that_cannot_be_written() {
    let mut publishing = Publishing::new();
    publishing.given_files_that_pack_well(2);
    publishing.given_a_file_that_cannot_be_written();
    publishing.given_files_that_pack_well(3);

    publishing.when_they_are_split();

    publishing.then_the_packets_carry_files(&[2, 3]);
    publishing.then_files_were_taken(6);
}

#[test]
fn should_split_many_results_into_answers_that_fit_their_size() {
    let answers = split(&vec![entry(); 100]);

    assert!(answers.len() > 1);
    assert!(answers.iter().all(|p| p.length() + 2 <= 1420));
    assert!(answers.iter().all(|p| SearchAnswer::decode(p).unwrap().target == ID));
    assert_eq!(results_in(&answers), 100);
}

#[test]
fn should_leave_out_an_entry_too_large_for_an_answer() {
    let small = named(OTHER, "a.iso");
    let huge = named(ID, &"x".repeat(2000));

    let answers = split(&[small.clone(), huge, small]);

    assert!(answers.iter().all(|p| p.length() + 2 <= 1420));
    assert_eq!(results_in(&answers), 2);
}

#[test]
fn should_make_no_answer_of_an_entry_too_large_alone() {
    assert!(split(&[named(ID, &"x".repeat(2000))]).is_empty());
}

#[test]
fn should_encode_an_answer_of_255_contacts() {
    assert!(Answer { target: ID, contacts: vec![contact(); 255] }.encode().is_ok());
}

#[test]
fn should_refuse_to_encode_an_answer_of_256_contacts() {
    assert!(Answer { target: ID, contacts: vec![contact(); 256] }.encode().is_err());
}

#[test]
fn should_refuse_to_encode_a_bootstrap_answer_of_65536_contacts() {
    let sent =
        BootstrapAnswer { sender: Sender { id: ID, tcp_port: 4662, version: 10 }, contacts: vec![contact(); 0x10000] };

    assert!(sent.encode().is_err());
}

#[test]
fn should_refuse_to_encode_a_search_answer_of_65536_results() {
    assert!(SearchAnswer { sender: OTHER, target: ID, results: vec![empty_entry(); 0x10000] }.encode().is_err());
}

#[test]
fn should_refuse_to_encode_a_keyword_publish_of_65536_files() {
    assert!(KeywordPublish { keyword: ID, files: vec![empty_entry(); 0x10000] }.encode().is_err());
}

#[test]
fn should_refuse_an_answer_with_more_contacts_than_bytes() {
    let packet =
        Packet::of(protocol::KAD, 0x29, hex::decode(format!("{}02{}", "00".repeat(16), "00".repeat(25))).unwrap());

    assert!(Answer::decode(&packet).is_err());
}

#[test]
fn should_refuse_a_lookup_request_for_no_contacts() {
    assert!(Request::decode(&Packet::of(protocol::KAD, 0x21, vec![0; 33])).is_err());
}

// Every decoder reads garbage or refuses it as malformed: never a panic.
proptest::proptest! {
    #[test]
    fn should_only_fail_with_decode_exception_on_garbage(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..=120)) {
        use njmule_engine::protocol::kad::kad_messages as messages;
        let received = Packet::of(protocol::KAD, 0x01, data);
        let _ = messages::Answer::decode(&received);
        let _ = messages::Request::decode(&received);
        let _ = messages::Hello::decode(&received);
        let _ = messages::BootstrapAnswer::decode(&received);
        let _ = messages::SearchAnswer::decode(&received);
        let _ = messages::KeywordPublish::decode(&received);
        let _ = messages::SourcePublish::decode(&received);
        let _ = messages::KeywordSearch::decode(&received);
        let _ = messages::SourceSearch::decode(&received);
        let _ = messages::PublishAnswer::decode(&received);
        let _ = messages::FirewallCheck::decode(&received);
    }
}

#[test]
fn should_write_the_empty_kad_requests() {
    assert_eq!(kad_messages::bootstrap_request(), Packet::empty(protocol::KAD, kad::BOOTSTRAP_REQ));
    assert_eq!(kad_messages::ping(), Packet::empty(protocol::KAD, kad::PING));
}

#[test]
fn should_fit_an_entry_in_an_answer_only_with_room_for_the_answer_around_it() {
    // The answer's sender, target and count take 36 bytes.
    let size = entry().size().unwrap();

    assert!(SearchAnswer::fits(&entry(), 36 + size).unwrap());
    assert!(!SearchAnswer::fits(&entry(), 35 + size).unwrap());
}
