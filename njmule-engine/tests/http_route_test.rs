// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The client leaves from the interface chosen, as a server on the
//! loopback sees it, and through a proxy of either version of SOCKS.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use njmule_engine::config::bind_interface::Binding;
use njmule_engine::config::proxy_settings::{ProxySettings, ProxyType};
use njmule_engine::net::routes::Routes;
use njmule_engine::net::{http_route, tcp_connector};

#[tokio::test]
async fn should_leave_from_the_chosen_interface() {
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    let seen = thread::spawn(move || {
        let (mut client, from) = server.accept().unwrap();
        let mut request = [0; 1024];
        let _ = client.read(&mut request).unwrap();
        client.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap();
        from.ip()
    });
    let routes = Routes::new(ProxySettings::default, || Binding::Bound(Ipv4Addr::LOCALHOST));

    let http = http_route::client(&routes).await.unwrap();

    http.get(format!("http://127.0.0.1:{port}/")).send().await.unwrap();
    assert_eq!(seen.join().unwrap(), IpAddr::V4(Ipv4Addr::LOCALHOST));
}

#[tokio::test]
async fn should_start_no_client_while_the_chosen_interface_is_gone() {
    let routes = Routes::new(ProxySettings::default, || Binding::Missing("wg0".to_owned()));

    let failure = http_route::client(&routes).await.err().unwrap();

    assert!(failure.to_string().contains("wg0"), "{failure}");
}

// A SOCKS 4a proxy that answers every web request itself, and tells the hosts it was asked for. It refuses version 5 in
// version 0, or hangs up on it.
fn given_a_socks4_proxy_that_answers(hangs_up: bool) -> (ProxySettings, Arc<Mutex<Vec<String>>>) {
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    thread::spawn(move || {
        for client in server.incoming() {
            let mut client = client.unwrap();
            let mut version = [0; 1];
            if client.read_exact(&mut version).is_err() {
                continue;
            }
            if version != [4] {
                // The whole greeting is read: closing on the rest of it would reset the connection.
                let mut methods = [0; 2];
                client.read_exact(&mut methods).unwrap();
                if !hangs_up {
                    client.write_all(&[0, 91]).unwrap();
                }
                continue;
            }
            let mut head = [0; 7];
            client.read_exact(&mut head).unwrap();
            assert!(until_zero(&mut client).is_empty(), "no user id");
            let host = if head[3..6] == [0, 0, 0] {
                until_zero(&mut client)
            } else {
                Ipv4Addr::new(head[3], head[4], head[5], head[6]).to_string()
            };
            seen.lock().unwrap().push(host);
            client.write_all(&[0, 90, 0, 0, 0, 0, 0, 0]).unwrap();
            let mut request = [0; 1024];
            let _ = client.read(&mut request).unwrap();
            client.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let proxy = ProxySettings { kind: ProxyType::Socks, host: "127.0.0.1".to_owned(), port, ..Default::default() };
    (proxy, asked)
}

fn until_zero(client: &mut TcpStream) -> String {
    let mut read = Vec::new();
    let mut one = [0; 1];
    while client.read_exact(&mut one).is_ok() && one != [0] {
        read.push(one[0]);
    }
    String::from_utf8(read).unwrap()
}

#[tokio::test]
async fn should_reach_a_web_server_through_a_socks4_proxy_that_looks_its_name_up() {
    for (host, hangs_up) in [("lists.example.test", false), ("198.51.100.7", false), ("lists.example.test", true)] {
        let (proxy, asked) = given_a_socks4_proxy_that_answers(hangs_up);
        let routes = Routes::new(move || proxy.clone(), || Binding::Any);

        let answer = http_route::client(&routes).await.unwrap().get(format!("http://{host}/")).send().await.unwrap();

        assert_eq!(answer.status().as_u16(), 204);
        assert_eq!(*asked.lock().unwrap(), [host]);
    }
}

#[tokio::test]
async fn should_connect_to_a_named_host_through_a_socks4_proxy() {
    let (proxy, asked) = given_a_socks4_proxy_that_answers(false);
    let routes = Routes::new(move || proxy.clone(), || Binding::Any);

    tcp_connector::open_host("mail.example.test", 25, Duration::from_secs(5), &routes).await.unwrap();

    assert_eq!(*asked.lock().unwrap(), ["mail.example.test"]);
}
