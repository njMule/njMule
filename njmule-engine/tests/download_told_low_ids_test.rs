// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Firewalled sources another client tells us of: asked through our server, by Kad or with the help of their own
//! server, taken when they connect, and passed on with the ways to them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use njmule_engine::download::download_manager::{KadCallback, KadSource, LowIdSource};
use njmule_engine::protocol::ed2k::client_messages::FileStatus;
use njmule_engine::protocol::ed2k::hello::{self, Hello};
use njmule_engine::protocol::ed2k::nat_traversal_messages::{OPTION_QUIC, OPTION_UTP};
use njmule_engine::protocol::ed2k::source_exchange::{
    BuddyOffer, BuddyRoute, ExtendedAnswer, ExtendedSource, Route, Source,
};
use njmule_engine::protocol::packet::opcodes::{client, extended};
use njmule_engine::protocol::packet::{Packet, protocol};

use crate::download_lab::{Downloads, Engine, FakeServer, Lab};
use crate::scripted_source::{Link, ScriptedSource};

const OURS: [u8; 16] = [0xab; 16];
const TELLER: [u8; 16] = [0x5f; 16];
const TOLD: [u8; 16] = [0x6f; 16];
const FILE: [u8; 16] = [0x61; 16];
const HIGH_ID: u32 = u32::from_le_bytes([198, 51, 100, 7]);
const LOW_ID: u32 = 1001;
const THEIR_ID: u32 = 4321;
const OUR_SERVER: Ipv4Addr = Ipv4Addr::new(198, 51, 100, 1);
const OTHER_SERVER: Ipv4Addr = Ipv4Addr::new(198, 51, 100, 2);
const SERVER_PORT: u16 = 4661;
const ROUTE: Route = Route { ip: u32::from_be_bytes([203, 0, 113, 5]), udp_port: 4672, kad_port: 4673, buddy: None };
const BUDDY: BuddyRoute = BuddyRoute { ip: u32::from_be_bytes([198, 51, 100, 20]), udp_port: 4674, id: [0x77; 16] };

#[tokio::test]
async fn should_ask_a_source_on_our_server_through_it() {
    let mut told = Told::with_id(HIGH_ID).await;

    told.when_another_client_tells_of(on(OUR_SERVER, Route { buddy: Some(BUDDY), ..ROUTE })).await;

    told.then_our_server_calls(&[THEIR_ID]).await;
    told.then_kad_is_not_asked().await;
}

#[tokio::test]
async fn should_ask_a_source_elsewhere_through_its_buddy() {
    let mut told = Told::with_id(HIGH_ID).await;

    told.when_another_client_tells_of(on(OTHER_SERVER, Route { buddy: Some(BUDDY), ..ROUTE })).await;

    told.then_kad_is_asked_for(KadCallback {
        buddy_ip: BUDDY.ip,
        buddy_port: BUDDY.udp_port,
        buddy_id: Some(BUDDY.id),
        udp_port: ROUTE.kad_port,
    })
    .await;
}

#[tokio::test]
async fn should_ask_a_source_taking_direct_callbacks_by_a_datagram() {
    let mut told = Told::with_id(HIGH_ID).await;
    let mut source = on(OTHER_SERVER, ROUTE);
    source.source.crypt_options = 0x08;

    told.when_another_client_tells_of(source).await;

    let direct = KadCallback { buddy_ip: 0, buddy_port: 0, buddy_id: None, udp_port: ROUTE.kad_port };
    told.then_kad_is_asked_for(direct).await;
}

#[tokio::test]
async fn should_meet_a_source_by_the_server_it_is_on_when_we_are_firewalled_too() {
    for (server, asked) in [(OUR_SERVER, None), (OTHER_SERVER, Some(SocketAddrV4::new(OTHER_SERVER, SERVER_PORT)))] {
        let mut told = Told::introduced_by_servers().await;

        told.when_another_client_tells_of(on(server, ROUTE)).await;

        told.then_we_meet(LowIdSource { server: asked, low_id: THEIR_ID, user_hash: Some(TOLD) }).await;
    }
}

#[tokio::test]
async fn should_meet_a_source_by_its_buddy_rather_than_by_its_server_when_it_goes_through_its_router() {
    for (options, by_buddy) in [(0, false), (OPTION_UTP, true), (OPTION_QUIC, true)] {
        let mut told = Told::introduced_by_servers().await;
        let mut source = on(OUR_SERVER, Route { buddy: Some(BUDDY), ..ROUTE });
        source.source.crypt_options = options;

        told.when_another_client_tells_of(source).await;

        told.then_it_is_met(by_buddy).await;
    }
}

#[tokio::test]
async fn should_leave_a_source_no_way_leads_to() {
    for id in [HIGH_ID, LOW_ID] {
        let mut told = Told::with_id(id).await;

        told.when_another_client_tells_of(on(OTHER_SERVER, ROUTE)).await;

        told.then_nobody_is_asked().await;
    }
}

#[tokio::test]
async fn should_take_a_source_of_another_server_that_we_met() {
    let mut told = Told::introduced_by_servers().await;
    told.given_another_client_told_of(on(OTHER_SERVER, ROUTE)).await;
    told.given_we_met_it().await;

    told.when_it_connects().await;

    told.then_it_is_asked_for_the_file().await;
}

#[tokio::test]
async fn should_pass_on_a_firewalled_source_with_its_server() {
    let mut told = Told::with_id(HIGH_ID).await;
    told.given_another_client_told_of(on(OUR_SERVER, ROUTE)).await;
    told.given_our_server_called_it().await;

    told.when_it_connects_and_has_the_file().await;

    // It is on this computer: its address is not one to tell.
    told.then_it_is_passed_on_with(Route { ip: 0, ..ROUTE }).await;
}

#[tokio::test]
async fn should_hear_of_an_offer_to_be_our_buddy() {
    let mut told = Told::with_id(LOW_ID).await;
    let offer = BuddyOffer { ip: HIGH_ID, tcp_port: 4662, kad_port: 4675 };

    told.when_another_client_offers(offer).await;

    told.then_the_offer_is(offer).await;
}

/// The downloads with a server and Kad as stand-ins, the client that tells of sources and the one it tells of.
struct Told {
    downloads: Downloads,
    teller: ScriptedSource,
    asking: Option<Link>,
    source: ScriptedSource,
    link: Option<Link>,
}

impl Told {
    async fn with_id(our_id: u32) -> Self {
        Self::start(our_id, false).await
    }

    // With a LowID, which our servers help to meet others. So from the start: the downloads look at it now and then.
    async fn introduced_by_servers() -> Self {
        Self::start(LOW_ID, true).await
    }

    async fn start(our_id: u32, introduces: bool) -> Self {
        let engine = Engine { kad_running: true, ..Engine::default() };
        let downloads = Downloads::start_with(OURS, our_id, Downloads::settings(), engine);
        {
            let mut server = downloads.server.lock().unwrap();
            server.server_ip = u32::from(OUR_SERVER);
            server.introduces = introduces;
        }
        downloads
            .run(|lab| {
                lab.ours = lab.ours.with_extended_source_exchange();
                lab.ours.server_ip = u32::from(OUR_SERVER);
            })
            .await;
        let teller = ScriptedSource::new(TELLER, 0, hello::MISC2_SOURCE_EXCHANGE2).await;
        // With an IPv6 address a client exchanges sources the extended way.
        teller.announce_ipv6("2001:db8::50".parse().unwrap());
        downloads.add(teller.link("told.bin", 5000, FILE)).await;
        let source = ScriptedSource::with_udp_port(TOLD, 0, 0, ROUTE.udp_port).await;
        Self { downloads, teller, asking: None, source, link: None }
    }

    async fn given_another_client_told_of(&mut self, source: ExtendedSource) {
        self.when_another_client_tells_of(source).await;
    }

    async fn given_we_met_it(&self) {
        self.wait("met", |server| !server.met.is_empty()).await;
    }

    async fn given_our_server_called_it(&self) {
        self.wait("called", |server| !server.callbacks.is_empty()).await;
    }

    async fn when_another_client_tells_of(&mut self, source: ExtendedSource) {
        self.answer(ExtendedAnswer { file: FILE, sources: vec![source], offer: None }).await;
    }

    async fn when_another_client_offers(&mut self, offer: BuddyOffer) {
        self.answer(ExtendedAnswer { file: FILE, sources: Vec::new(), offer: Some(offer) }).await;
    }

    async fn when_it_connects(&mut self) {
        let server = if self.server(|server| server.introduces) { OTHER_SERVER } else { OUR_SERVER };
        let hello: Hello = self.source.hello_as(TOLD, THEIR_ID, u32::from(server));
        self.link = Some(ScriptedSource::call(self.downloads.port, &hello).await);
    }

    async fn when_it_connects_and_has_the_file(&mut self) {
        self.when_it_connects().await;
        let link = self.link.as_mut().unwrap();
        link.until(protocol::EDONKEY, client::SETREQFILEID).await;
        link.send(&whole_file()).await;
        link.until(protocol::EDONKEY, client::STARTUPLOADREQ).await;
    }

    async fn then_our_server_calls(&self, ids: &[u32]) {
        self.wait("called", |server| !server.callbacks.is_empty()).await;
        assert_eq!(self.server(|server| server.callbacks.clone()), ids);
    }

    async fn then_kad_is_asked_for(&self, callback: KadCallback) {
        self.downloads.wait_for("Kad asked", |lab| !lab.kad_callbacks().is_empty()).await;
        let asked = self.downloads.run(|lab| lab.kad_callbacks()).await;
        let (KadSource { address, user_hash, callback: by, .. }, file) = &asked[0];
        assert_eq!((address.ip(), *user_hash, *file), (&Ipv4Addr::from(ROUTE.ip), Some(TOLD), FILE));
        assert_eq!((asked.len(), *by), (1, Some(callback)));
    }

    async fn then_we_meet(&self, source: LowIdSource) {
        self.wait("met", |server| !server.met.is_empty()).await;
        assert_eq!(self.server(|server| server.met.clone()), [source]);
    }

    async fn then_it_is_met(&self, by_buddy: bool) {
        if by_buddy {
            self.downloads.wait_for("Kad asked", |lab| !lab.kad_callbacks().is_empty()).await;
            assert!(self.server(|server| server.met.is_empty()));
        } else {
            self.wait("met", |server| !server.met.is_empty()).await;
            self.then_kad_is_not_asked().await;
        }
    }

    async fn then_kad_is_not_asked(&self) {
        assert!(self.downloads.run(|lab| lab.kad_callbacks().is_empty()).await);
    }

    // A callback queued on one tick goes out on the next.
    async fn then_nobody_is_asked(&self) {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        self.then_kad_is_not_asked().await;
        assert!(self.server(|server| server.callbacks.is_empty() && server.met.is_empty()));
    }

    async fn then_it_is_asked_for_the_file(&mut self) {
        let asks = self.link.as_mut().unwrap().until(protocol::EDONKEY, client::SETREQFILEID).await;
        assert_eq!(asks.last().unwrap().payload()[..16], FILE);
    }

    async fn then_it_is_passed_on_with(&self, route: Route) {
        let told = self.downloads.run(|lab| lab.manager.exchangeable(&FILE)).await;
        let it = told.iter().find(|told| told.source.user_hash == Some(TOLD)).expect("passed on");
        assert_eq!((it.source.low_id, it.source.server_ip), (THEIR_ID, u32::from(OUR_SERVER)));
        assert_eq!(it.route, Route { kad_port: ROUTE.udp_port, ..route });
    }

    async fn then_the_offer_is(&self, offer: BuddyOffer) {
        self.downloads.wait_for("the offer", |lab| !lab.offers.is_empty()).await;
        assert_eq!(self.downloads.run(|lab: &mut Lab| lab.offers.clone()).await, [offer]);
    }

    // The client that tells of sources is asked for them once it has the file.
    async fn answer(&mut self, answer: ExtendedAnswer) {
        let mut link = self.teller.accept().await;
        link.until(protocol::EMULE, extended::REQUESTSOURCES2).await;
        link.send(&answer.encode(true).unwrap()).await;
        self.asking = Some(link);
    }

    fn server<T>(&self, work: impl FnOnce(&mut FakeServer) -> T) -> T {
        work(&mut self.downloads.server.lock().unwrap())
    }

    async fn wait(&self, what: &str, is: impl Fn(&FakeServer) -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while !self.server(|server| is(server)) {
            assert!(tokio::time::Instant::now() < deadline, "waited in vain: {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

// The told source with its LowID on `server`.
fn on(server: Ipv4Addr, route: Route) -> ExtendedSource {
    let source = Source {
        ip: 0,
        low_id: THEIR_ID,
        port: 4663,
        server_ip: u32::from(server),
        server_port: SERVER_PORT,
        user_hash: Some(TOLD),
        crypt_options: 0,
        ipv6: None,
    };
    ExtendedSource { source, route }
}

fn whole_file() -> Packet {
    FileStatus { file: FILE, part_count: 0, parts: Vec::new() }.encode().unwrap()
}
