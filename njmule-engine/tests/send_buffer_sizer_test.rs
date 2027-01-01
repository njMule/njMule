// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The steps in which the send buffer of a fast upload grows.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::arithmetic_side_effects)]

use std::net::Ipv4Addr;
use std::time::Duration;

use njmule_engine::net::send_buffer_sizer::{MAX_SEND_BUFFER, SendBufferSizer, SizedWriter, WINDOW};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

#[test]
fn should_double_the_buffer_while_it_holds_less_than_half_a_second() {
    let mut sizer = SendBufferSizer::default();
    let mut size = 64 * KIB;
    let mut steps = Vec::new();

    while let Some(next) = sizer.next(size, 2 * MIB as u64, WINDOW) {
        steps.push(next / KIB);
        size = next;
    }

    assert_eq!(steps, [128, 256, 512, 1024]);
}

#[test]
fn should_grow_to_eight_mebibytes_at_most() {
    let mut sizer = SendBufferSizer::default();

    assert_eq!(sizer.next(6 * MIB, 1 << 30, WINDOW), Some(MAX_SEND_BUFFER));
    assert_eq!(sizer.next(MAX_SEND_BUFFER, 1 << 30, WINDOW), None);
}

#[test]
fn should_leave_the_buffer_to_a_system_that_grows_it() {
    let mut sizer = SendBufferSizer::default();
    sizer.next(64 * KIB, 1000, WINDOW);

    for size in [128 * KIB, 64 * KIB] {
        assert_eq!(sizer.next(size, 1 << 30, WINDOW), None, "once it grew, never again: {size}");
    }
}

#[test]
fn should_stop_once_the_system_grants_less_than_asked_for() {
    let mut sizer = SendBufferSizer::default();
    sizer.next(128 * KIB, 1 << 30, WINDOW);

    assert_eq!(sizer.next(200 * KIB, 1 << 30, WINDOW), None);
}

#[tokio::test]
async fn should_send_everything_while_the_buffer_grows() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let (sending, taken) = tokio::join!(TcpStream::connect(listener.local_addr().unwrap()), listener.accept());
    let mut writer = SizedWriter::new(sending.unwrap().into_split().1);
    let before = writer.send_buffer_size().unwrap();
    // A reader slow enough to hold the writer back, over a few windows.
    let reading = tokio::spawn(async move {
        let (mut stream, mut read, mut data) = (taken.unwrap().0, 0, vec![0; MIB]);
        while let Ok(length @ 1..) = stream.read(&mut data).await {
            read += length;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        read
    });

    let data = vec![7; MIB];
    let until = tokio::time::Instant::now() + WINDOW * 3;
    let mut sent = 0;
    while tokio::time::Instant::now() < until {
        writer.write_all(&data).await.unwrap();
        sent += data.len();
    }
    let after = writer.send_buffer_size().unwrap();
    writer.shutdown().await.unwrap();

    assert_eq!(reading.await.unwrap(), sent);
    assert!(after >= before, "{before} bytes before, {after} after");
}
