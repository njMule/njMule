// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

//! The `ed3k` Kad network without a wire: words and targets, the routing table, records and their store, the walk of a
//! lookup, and what tells us how others see us.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use njmule_engine::ed3k::identity::{NodeId, NodeKey, RoutingId};
use njmule_engine::ed3k::kad::{
    BUCKET_K, Ed3kRoutingTable, FamilyRoutingTable, KAD_DAT_FILE, OFFLINE_SILENCE, RETRY_FAILURE_GAP, alias_target,
    ed2k_alias_target, file_target, gate_target, is_private_ip, is_routable_ip, keyword_target, publish_keywords,
    set_head_target, tokenise_name,
};
use njmule_engine::ed3k::lookup::{Found, Goal, Walk, diverse};
use njmule_engine::ed3k::nat::{FamilyNatTracker, NatClass};
use njmule_engine::ed3k::pairs::{Pairs, Trust};
use njmule_engine::ed3k::records::{Checking, From, RecordStore, SIGNED_LIFETIME, checked, sign};
use njmule_engine::ed3k::transfer::{decode_piece_bitmap, download_cap_for_upload_limit, encode_piece_bitmap};
use njmule_engine::ed3k::wire::{FileInfo, KadKind, Peer, Query, Record, Signed, StoreResult};
use tempfile::TempDir;

fn hex_bytes<const N: usize>(text: &str) -> [u8; N] {
    hex::decode(text).unwrap().try_into().unwrap()
}

#[test]
fn should_match_normative_ed3k_tokeniser_and_kad_target_vectors() {
    // §10.1 target vectors from ed3k-spec/tests/vectors-v1.md
    let sample_pub: [u8; 32] = hex_bytes("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    let sample_id = NodeId::from_public_key(&sample_pub);
    let sample_root = *blake3::hash(b"ed3k test vector").as_bytes();
    assert_eq!(hex::encode(file_target(&sample_root)), "453b9482e0d4f14e084be18f10b4b16b");
    assert_eq!(hex::encode(set_head_target(&sample_pub, b"sid1")), "db35cab4ac16050fa47f13fbcc4fe600");
    assert_eq!(hex::encode(gate_target(&sample_id)), "65c28351371c965dc864a4e0f14ef72d");

    let mut alias_hash = [0u8; 16];
    for (i, b) in alias_hash.iter_mut().enumerate() {
        *b = 0x5A ^ (i as u8);
    }
    assert_eq!(hex::encode(ed2k_alias_target(&alias_hash, 16)), "9f8d46b06d714c56e4648bf6aa932c32");
    assert!(alias_target("ed2k", b"id").is_some());

    // Keyword target vectors from vectors-v1.md
    let kw_vectors = [
        ("the", "ebac9c8ff16567f5ea601eb083446933"),
        ("big", "4f39e4225918bc8b814d4a22f5b293ac"),
        ("sleep", "f797b920611f6bebcb89cad846086177"),
        ("1946", "44ea18a56cdfdd6ea2cd49ecc0ace001"),
        ("1080p", "3f2df8c6648f2a1c8ba36b380a91d5c1"),
        ("ça", "d5f217031899040bcd0304b1c67536b2"),
        ("va", "5ce5a7ac339dee564ffbc48b031bfc35"),
        ("été", "aa5038d6eb60080247c35b751a004695"),
        ("strasse", "6fbd6277e369c70ebb8f1ed7f00c02af"),
        ("final", "7c1c05bfcc0e8de2e77021cf8408423e"),
        ("tokyo", "fa5db173fc4ae2f9bf101849de1f8ed9"),
        ("story", "4fb0dea3e88250d48db1ab4145d6009d"),
        ("東京", "988b051341ac734878ffb07e7c97c1d9"),
        ("京物", "c5ad4b45ff9cc3d17e09986f98e6711a"),
        ("物語", "bbcb1d1e2730b4a844019e9d9d67e705"),
    ];
    for (word, expected) in kw_vectors {
        assert_eq!(hex::encode(keyword_target(0, word)), expected, "keyword target mismatch for {word}");
    }

    // Normative tokeniser edge cases from Protocol.md §10.1 & vectors-v1.md
    assert_eq!(
        tokenise_name("The.Big_Sleep (1946) [1080p].mkv").keywords,
        vec!["the", "big", "sleep", "1946", "1080p"]
    );
    assert_eq!(tokenise_name("Ça-va_ÉTÉ.MP3").keywords, vec!["ça", "va", "été"]);
    assert_eq!(tokenise_name("Straße.\u{FB01}nal.txt").keywords, vec!["strasse", "final"]);
    assert_eq!(tokenise_name("東京物語 Tokyo Story.avi").keywords, vec!["東京", "京物", "物語", "tokyo", "story"]);
    assert_eq!(tokenise_name("Avi.Love.avi").keywords, vec!["love"]);
    assert_eq!(tokenise_name("AC/DC").keywords, vec!["ac", "dc"]);
    assert_eq!(publish_keywords("AC/DC"), vec!["ac", "dc"]);
    assert!(tokenise_name("a.b").keywords.is_empty());
    assert_eq!(tokenise_name("notes.").keywords, vec!["notes"]);
    assert_eq!(tokenise_name("archive.tar.backup123").keywords, vec!["archive", "tar", "backup123"]);
    assert_eq!(tokenise_name("co\u{00AD}op.TXT").keywords, vec!["coop"]);
    assert_eq!(tokenise_name("e\u{0301}te\u{0301} à la carte").keywords, vec!["été", "à", "la", "carte"]);
    assert_eq!(tokenise_name("ＦＵＬＬ\u{3000}Ｗｉｄｔｈ").keywords, vec!["full", "width"]);
    assert_eq!(tokenise_name("İstanbul").keywords, vec!["i\u{0307}stanbul"]);
    assert_eq!(tokenise_name("x² ½").keywords, vec!["x2"]);
    assert_eq!(tokenise_name("don't").keywords, vec!["don"]);
    assert_eq!(tokenise_name("abc東京物def.mkv").keywords, vec!["abc", "東京", "京物", "def"]);
    assert_eq!(tokenise_name("x東y").keywords, vec!["東"]);
    assert_eq!(tokenise_name("ｶﾞｰﾄﾞ").keywords, vec!["ガー", "ード"]);
    assert_eq!(tokenise_name("映画.日本語").keywords, vec!["映画"]);
    assert_eq!(tokenise_name("song.m\u{200D}p3").keywords, vec!["song"]);
}

fn at(ip: [u8; 4]) -> SocketAddr {
    SocketAddr::from((ip, 4662))
}

fn a_node() -> NodeId {
    NodeKey::generate().node_id()
}

// ---- the routing table

struct TableTest {
    table: FamilyRoutingTable,
    now: Instant,
    taken: Vec<bool>,
    dropped: Vec<bool>,
}

impl TableTest {
    fn new() -> Self {
        let now = Instant::now();
        Self { table: FamilyRoutingTable::new(RoutingId([0; 16]), false, now), now, taken: vec![], dropped: vec![] }
    }

    fn given_a_contact(&mut self, id: NodeId, ip: [u8; 4]) {
        assert!(self.table.insert_verified(id, at(ip), false, self.now));
    }

    fn when_routers_are_met_at(&mut self, addresses: &[[u8; 4]]) {
        for ip in addresses {
            self.taken.push(self.table.insert_verified(a_node(), at(*ip), false, self.now));
        }
    }

    fn when_a_node_fails_after(&mut self, id: NodeId, ip: [u8; 4], times: &[Duration]) {
        for after in times {
            self.dropped.push(self.table.record_failure(&id, at(ip), self.now + *after));
        }
    }

    fn then_taken(&self, taken: &[bool]) {
        assert_eq!(self.taken, taken);
    }

    fn then_dropped(&self, dropped: &[bool]) {
        assert_eq!(self.dropped, dropped);
    }
}

#[test]
fn should_take_one_contact_per_host_and_ten_per_site() {
    let mut test = TableTest::new();
    test.given_a_contact(a_node(), [93, 184, 216, 1]);

    // The same host, then a site filled by the eleventh.
    test.when_routers_are_met_at(&[[93, 184, 216, 1]]);
    for last in 2..=60 {
        test.when_routers_are_met_at(&[[93, 184, 216, last]]);
    }

    assert!(!test.taken[0]);
    assert!(test.table.len() <= 10, "{} contacts of one site", test.table.len());
    assert!(test.table.closest(&[0; 16], usize::MAX).len() <= BUCKET_K);
}

#[test]
fn should_drop_a_contact_after_a_second_failure_five_minutes_later() {
    let mut test = TableTest::new();
    let id = a_node();
    test.given_a_contact(id, [93, 184, 216, 34]);

    test.when_a_node_fails_after(
        id,
        [93, 184, 216, 34],
        &[Duration::from_secs(10), Duration::from_secs(60), Duration::from_secs(10) + RETRY_FAILURE_GAP],
    );

    test.then_dropped(&[false, false, true]);
}

#[test]
fn should_keep_another_node_off_the_host_of_a_dropped_contact() {
    let mut test = TableTest::new();
    let id = a_node();
    test.given_a_contact(id, [93, 184, 216, 34]);
    test.table.remove(&id, test.now);

    test.when_routers_are_met_at(&[[93, 184, 216, 34]]);

    test.then_taken(&[false]);
    assert!(test.table.insert_verified(id, at([93, 184, 216, 34]), false, test.now), "the same node comes back");
}

#[test]
fn should_drop_nobody_while_our_own_network_is_down() {
    let mut test = TableTest::new();
    let id = a_node();
    test.given_a_contact(id, [93, 184, 216, 34]);

    for site in 1..=4 {
        test.when_a_node_fails_after(a_node(), [81, 2, site, 1], &[OFFLINE_SILENCE]);
    }
    test.when_a_node_fails_after(id, [93, 184, 216, 34], &[OFFLINE_SILENCE, OFFLINE_SILENCE + RETRY_FAILURE_GAP]);

    assert!(test.table.is_offline());
    assert_eq!(test.table.len(), 1);
}

#[test]
fn should_keep_the_contacts_of_both_families_over_a_restart() {
    let now = Instant::now();
    let directory = TempDir::new().unwrap();
    let file = directory.path().join(KAD_DAT_FILE);
    let mut table = Ed3kRoutingTable::new(a_node(), false, now);
    let (first, second) = (a_node(), a_node());
    let ipv6: SocketAddr = "[2001:4860:4860::8888]:4662".parse().unwrap();
    table.v4.insert_verified(first, at([93, 184, 216, 34]), false, now);
    table.v6.insert_verified(second, ipv6, false, now);

    table.save_kad_dat(&file).unwrap();

    let kept = Ed3kRoutingTable::load_kad_dat(&file).unwrap();
    assert_eq!(kept, [(first, at([93, 184, 216, 34])), (second, ipv6)]);
}

#[test]
fn should_tell_public_addresses_from_those_set_apart() {
    for (address, routable, private) in [
        ("93.184.216.34", true, false),
        ("10.0.0.1", false, true),
        ("127.0.0.1", false, true),
        ("169.254.3.4", false, true),
        ("100.64.0.1", false, false),
        ("198.18.0.1", false, false),
        ("192.88.99.1", false, false),
        ("198.51.100.1", false, false),
        ("224.0.0.1", false, false),
        ("2001:4860:4860::8888", true, false),
        ("::1", false, true),
        ("fe80::1", false, true),
        ("fd00::1", false, true),
        ("2001::1", false, false),
        ("2001:db8::1", false, false),
        ("2002:5db8:d822::1", false, false),
        ("3fff::1", false, false),
        ("4000::1", false, false),
        ("::ffff:93.184.216.34", false, false),
    ] {
        let ip: IpAddr = address.parse().unwrap();
        assert_eq!((is_routable_ip(ip), is_private_ip(ip)), (routable, private), "{address}");
    }
}

// ---- records

const NOW: u64 = 1_791_849_600;

struct RecordTest {
    store: RecordStore,
    results: Vec<StoreResult>,
}

fn keyword_record(key: &NodeKey, word: &str, name: &str, root: u8, expires: u64) -> Signed {
    let info = FileInfo { root: vec![root; 32], size: 100, name: name.to_owned(), ..FileInfo::default() };
    let record = Record { expires, file: Some(info), ..Record::default() };
    sign(key, KadKind::Keyword, &keyword_target(0, word), &record)
}

fn from(key: &NodeKey, ip: [u8; 4]) -> From {
    From { id: key.node_id(), key: key.public_key_bytes(), address: at(ip) }
}

impl RecordTest {
    fn new() -> Self {
        Self { store: RecordStore::new([7; 32]), results: vec![] }
    }

    fn when_stored(&mut self, key: &NodeKey, ip: [u8; 4], name: &str, root: u8, expires: u64) {
        let signed = keyword_record(key, "sleep", name, root, expires);
        let target = keyword_target(0, "sleep");
        let result = self.store.store_signed(KadKind::Keyword, &target, &signed, None, &from(key, ip), NOW);
        self.results.push(result);
    }

    fn when_a_source_is_stored(&mut self, ip: [u8; 4]) {
        let key = NodeKey::generate();
        let acceptable = |address: SocketAddr| is_routable_ip(address.ip());
        let result =
            self.store.store_source(&[1; 16], &Peer::default(), Some("a.iso"), &from(&key, ip), &acceptable, NOW);
        self.results.push(result);
    }

    fn then_results(&self, expected: &[StoreResult]) {
        assert_eq!(self.results, expected);
    }

    fn then_found(&self, kind: KadKind, target: [u8; 16], query: &Query, count: usize) {
        let page = self.store.search(kind, &target, query, NOW);
        assert_eq!(page.signed.len() + page.sources.len(), count);
    }
}

#[test]
fn should_match_the_normative_signed_record() {
    let key = NodeKey::from_seed(&hex_bytes("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"));
    let root = blake3::hash(b"ed3k test vector").as_bytes().to_vec();
    let info = FileInfo { root, size: 16, name: "The.Big_Sleep (1946) [1080p].mkv".to_owned(), ..FileInfo::default() };
    let record = Record { expires: 1_791_936_000, file: Some(info), ..Record::default() };
    let target = keyword_target(0, "sleep");

    let signed = sign(&key, KadKind::Keyword, &target, &record);

    assert_eq!(
        hex::encode(&signed.sigs[0].sig),
        "b1c5bcac6211b9e588444546096a6b4a817476d8103a32084162df8641ce5f8b\
         7960c6196eec9e53ef5430e4ba978024b30bec48f02861507ce71c8d67b25102"
    );
    let read = checked(&signed, &key.public_key_bytes(), KadKind::Keyword, &target, NOW, Checking::Storing);
    assert_eq!(read, Some(record));
}

#[test]
fn should_refuse_records_that_break_a_rule() {
    let key = NodeKey::generate();
    let target = keyword_target(0, "sleep");
    let good = || keyword_record(&key, "sleep", "the big sleep.mkv", 1, NOW + 100);
    let signature = good().sigs[0].clone();
    let cases = [
        ("another word", keyword_record(&key, "sleep", "the big nap.mkv", 1, NOW + 100)),
        ("its extension", keyword_record(&key, "sleep", "the big.sleep", 1, NOW + 100)),
        ("over", keyword_record(&key, "sleep", "the big sleep.mkv", 1, NOW)),
        ("too long", keyword_record(&key, "sleep", "the big sleep.mkv", 1, NOW + SIGNED_LIFETIME + 3_601)),
        ("unsigned", Signed { sigs: vec![], ..good() }),
        ("signed twice", Signed { sigs: vec![signature.clone(), signature.clone()], ..good() }),
        ("of no algorithm", {
            let mut signed = good();
            signed.sigs[0].alg = 0;
            signed
        }),
        ("signed by another", keyword_record(&NodeKey::generate(), "sleep", "the big sleep.mkv", 1, NOW + 100)),
        ("too large", {
            let name = format!("sleep {}", "n".repeat(300));
            keyword_record(&key, "sleep", &name, 1, NOW + 100)
        }),
    ];
    let read =
        |signed: &Signed| checked(signed, &key.public_key_bytes(), KadKind::Keyword, &target, NOW, Checking::Storing);

    assert!(read(&good()).is_some());
    for (why, signed) in cases {
        assert!(read(&signed).is_none(), "{why}");
    }
}

#[test]
fn should_keep_every_file_of_one_publisher_under_a_word() {
    let mut test = RecordTest::new();
    let key = NodeKey::generate();

    test.when_stored(&key, [93, 184, 216, 34], "the big sleep.mkv", 1, NOW + 100);
    test.when_stored(&key, [93, 184, 216, 34], "sleep.pdf", 2, NOW + 100);
    test.when_stored(&key, [93, 184, 216, 34], "the big sleep.mkv", 1, NOW + 100);
    test.when_stored(&key, [93, 184, 216, 34], "the big sleep.mkv", 1, NOW + 200);

    test.then_results(&[StoreResult::Stored, StoreResult::Stored, StoreResult::Older, StoreResult::Stored]);
    let target = keyword_target(0, "sleep");
    test.then_found(KadKind::Keyword, target, &Query::default(), 2);
    test.then_found(KadKind::Keyword, target, &Query { all: vec!["big".to_owned()], ..Query::default() }, 1);
    test.then_found(KadKind::Keyword, target, &Query { none: vec!["big".to_owned()], ..Query::default() }, 1);
    test.then_found(KadKind::Keyword, target, &Query { ext: "pdf".to_owned(), ..Query::default() }, 1);
    test.then_found(KadKind::Keyword, target, &Query { min_size: 101, ..Query::default() }, 0);
}

#[test]
fn should_keep_three_publishers_of_a_file_from_different_sites() {
    let mut test = RecordTest::new();

    for site in 1..=6 {
        test.when_stored(&NodeKey::generate(), [93, 184, site, 34], "the big sleep.mkv", 1, NOW + 100);
        test.when_stored(&NodeKey::generate(), [93, 184, site, 35], "the big sleep.mkv", 1, NOW + 100);
    }

    test.then_results(&[StoreResult::Stored; 12]);
    test.then_found(KadKind::Keyword, keyword_target(0, "sleep"), &Query::default(), 3);
}

#[test]
fn should_take_eight_sources_from_one_host() {
    let mut test = RecordTest::new();

    for _ in 0..9 {
        test.when_a_source_is_stored([93, 184, 216, 34]);
    }
    test.when_a_source_is_stored([192, 168, 1, 1]);

    let mut expected = vec![StoreResult::Stored; 8];
    expected.extend([StoreResult::Rejected; 2]);
    test.then_results(&expected);
    test.then_found(KadKind::Source, [1; 16], &Query::default(), 8);
}

// ---- the walk of a lookup

struct WalkTest {
    walk: Walk,
    asked: Vec<u8>,
}

// A node whose distance to the target of these tests is its number.
fn numbered(number: u8, address: SocketAddr) -> Found {
    let mut id = [0; 16];
    id[15] = number;
    Found { id: NodeId(id), address, routing: RoutingId(id) }
}

impl WalkTest {
    fn given_nodes(goal: Goal, nodes: impl IntoIterator<Item = Found>) -> Self {
        let mut walk = Walk::new([0; 16], goal, false);
        for node in nodes {
            walk.add(node);
        }
        Self { walk, asked: vec![] }
    }

    // Everybody answers that it is responsible, and names nobody.
    fn when_all_answer(&mut self) {
        while let Some(node) = self.walk.next_to_ask() {
            self.asked.push(node.id.0[15]);
            self.walk.answered(&node.id, true);
        }
    }

    fn then_asked(&self, asked: &[u8]) {
        assert_eq!(self.asked, asked);
    }

    fn then_closest(&self, closest: &[u8]) {
        let found: Vec<u8> = self.walk.closest().iter().map(|id| id.0[15]).collect();
        assert_eq!(found, closest);
    }
}

fn elsewhere(number: u8) -> SocketAddr {
    at([number + 10, number, 1, 1])
}

#[test]
fn should_end_a_search_once_the_four_closest_and_one_more_answered() {
    let nodes = (1..=20).rev().map(|number| numbered(number, elsewhere(number)));
    let mut test = WalkTest::given_nodes(Goal::SEARCH, nodes);

    test.when_all_answer();

    test.then_asked(&[1, 2, 3, 4, 5]);
    test.then_closest(&[1, 2, 3, 4]);
}

#[test]
fn should_ask_three_nodes_at_a_time() {
    let mut test = WalkTest::given_nodes(Goal::SEARCH, (1..=20).map(|number| numbered(number, elsewhere(number))));

    let asked: Vec<u8> = std::iter::from_fn(|| test.walk.next_to_ask()).map(|node| node.id.0[15]).collect();

    assert_eq!(asked, [1, 2, 3]);
}

#[test]
fn should_not_let_one_network_fill_the_closest_set() {
    // The closest four share a /16: two of them at most are asked and kept.
    let close = (1..=4).map(|number| numbered(number, at([50, 50, number, 1])));
    let others = (5..=9).map(|number| numbered(number, elsewhere(number)));
    let mut test = WalkTest::given_nodes(Goal::SEARCH, close.chain(others));

    test.when_all_answer();

    test.then_closest(&[1, 2, 5, 6]);
}

#[test]
fn should_take_few_contacts_of_one_network_from_an_answer() {
    let same_site = (1..=5).map(|number| numbered(number, at([50, 50, 50, number])));
    let same_block = (6..=12).map(|number| numbered(number, at([60, 60, number, 1])));
    let answerers_own = numbered(13, at([93, 184, 216, 34]));
    let contacts = same_site.chain(same_block).chain([answerers_own]).collect();

    let taken: Vec<u8> = diverse(contacts, at([93, 184, 216, 34])).iter().map(|found| found.id.0[15]).collect();

    assert_eq!(taken, [1, 2, 6, 7, 8, 9]);
}

// ---- how others see us

struct NatTest {
    nat: FamilyNatTracker,
    now: Instant,
}

const OURS: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), 4662);

impl NatTest {
    fn new() -> Self {
        Self { nat: FamilyNatTracker::new(), now: Instant::now() }
    }

    fn when_nodes_see_us_at(&mut self, ports: &[u16]) {
        for (site, port) in (1u8..).zip(ports) {
            let reporter = IpAddr::from([81, 2, site, 1]);
            self.nat.observe(reporter, SocketAddr::new(OURS.ip(), *port), self.now);
        }
    }

    fn then_class(&self, class: NatClass, endpoint: Option<SocketAddr>) {
        assert_eq!((self.nat.class(), self.nat.adopted_endpoint()), (class, endpoint));
    }
}

#[test]
fn should_adopt_the_endpoint_three_sites_name() {
    for (ports, class, endpoint) in [
        (&[4662, 4662][..], NatClass::Unknown, None),
        (&[4662, 4662, 4662], NatClass::Cone, Some(OURS)),
        (&[4662, 4662, 4662, 9], NatClass::Cone, Some(OURS)),
        (&[1, 2, 3], NatClass::Symmetric, None),
    ] {
        let mut test = NatTest::new();

        test.when_nodes_see_us_at(ports);

        test.then_class(class, endpoint);
    }
}

#[test]
fn should_be_open_once_probes_of_two_sites_came_and_until_two_miss() {
    let mut test = NatTest::new();
    test.when_nodes_see_us_at(&[4662, 4662, 4662]);

    test.nat.probe_came(IpAddr::from([81, 2, 1, 1]), test.now);
    test.then_class(NatClass::Cone, Some(OURS));
    test.nat.probe_came(IpAddr::from([81, 2, 1, 2]), test.now);
    test.then_class(NatClass::Cone, Some(OURS));
    test.nat.reached_unasked(IpAddr::from([81, 2, 2, 1]), test.now);
    test.then_class(NatClass::Open, Some(OURS));
    test.nat.probe_missed();
    test.then_class(NatClass::Open, Some(OURS));
    test.nat.probe_missed();

    test.then_class(NatClass::Cone, Some(OURS));
    assert!(test.nat.is_proven_closed());
}

// ---- the two hashes of a file, and what both sides of a transfer share

#[test]
fn should_trust_a_root_the_bytes_proved_and_never_again_a_false_one() {
    let directory = TempDir::new().unwrap();
    let pairs = Pairs::open(directory.path());
    let (file, size) = ([9; 16], 100);
    pairs.claim(file, size, [1; 32]);
    pairs.claim(file, size, [2; 32]);
    assert_eq!(pairs.root(file, size), Some(([1; 32], Trust::Claimed)));

    pairs.settle(file, size, [1; 32], Trust::False);
    pairs.settle(file, size, [2; 32], Trust::Trusted);
    pairs.settle(file, size, [1; 32], Trust::Trusted);

    for pairs in [pairs, Pairs::open(directory.path())] {
        pairs.claim(file, size, [1; 32]);
        assert_eq!(pairs.root(file, size), Some(([2; 32], Trust::Trusted)));
        assert_eq!(pairs.root(file, size + 1), None);
    }
}

#[test]
fn should_read_missing_bits_of_a_piece_bitmap_as_each_side_means_them() {
    let partial = vec![true, false, true, false, false, false, false, false, true];
    for (pieces, missing_are_held, bytes) in
        [(vec![true; 10], true, vec![]), (partial.clone(), false, vec![0b101, 1]), (partial, true, vec![0b101])]
    {
        let written = encode_piece_bitmap(&pieces, missing_are_held);

        assert_eq!(written, bytes);
        assert_eq!(decode_piece_bitmap(&written, pieces.len(), missing_are_held), pieces);
    }
}

#[test]
fn should_bound_the_download_rate_of_who_uploads_little() {
    for (upload, download) in [(0, None), (3, Some(9)), (8, Some(32)), (15, Some(75)), (20, None)] {
        assert_eq!(download_cap_for_upload_limit(upload), download);
    }
}
