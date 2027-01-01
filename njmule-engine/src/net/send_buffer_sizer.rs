// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Grows the send buffer of a connection step by step while the buffer holds a fast upload back. Systems that size it by
//! themselves are left to it: a size set by hand ends that for the connection, and may be smaller than what it grew to.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use socket2::SockRef;
use tokio::io::AsyncWrite;
use tokio::net::tcp::OwnedWriteHalf;

/// The buffer grows to this much at most.
pub const MAX_SEND_BUFFER: usize = 8 * 1024 * 1024;
/// How long the rate of a connection is measured before each step.
pub const WINDOW: Duration = Duration::from_secs(1);

// The buffer should hold what goes out in half a second, as long as the farthest clients take to answer.
const HELD_MILLIS: u128 = 500;

/// Decides the steps of one connection.
#[derive(Debug, Default)]
pub struct SendBufferSizer {
    first_seen: Option<usize>,
    set: Option<usize>,
    settled: bool,
}

impl SendBufferSizer {
    /// The size to set after a window in which the buffer, now of `size` bytes, held back a connection that sent `bytes`
    /// in `elapsed`; none when it is to stay as it is.
    pub fn next(&mut self, size: usize, bytes: u64, elapsed: Duration) -> Option<usize> {
        let first = *self.first_seen.get_or_insert(size);
        // The system grows it by itself, or does not grant what was asked for.
        self.settled |= match self.set {
            None => size > first,
            Some(set) => size < set,
        };
        let held = u128::from(bytes).saturating_mul(HELD_MILLIS).checked_div(elapsed.as_millis()).unwrap_or(0);
        let wanted = usize::try_from(held).unwrap_or(MAX_SEND_BUFFER);
        if self.settled || wanted <= size || size >= MAX_SEND_BUFFER {
            return None;
        }
        let step = size.saturating_mul(2).min(MAX_SEND_BUFFER);
        self.set = Some(step);
        Some(step)
    }
}

/// The sending half of a TCP connection, whose buffer grows with its rate.
pub struct SizedWriter {
    half: OwnedWriteHalf,
    sizer: SendBufferSizer,
    since: Instant,
    sent: u64,
    held_back: bool,
}

impl SizedWriter {
    pub fn new(half: OwnedWriteHalf) -> Self {
        Self { half, sizer: SendBufferSizer::default(), since: Instant::now(), sent: 0, held_back: false }
    }

    pub fn send_buffer_size(&self) -> io::Result<usize> {
        SockRef::from(self.half.as_ref()).send_buffer_size()
    }

    fn wrote(&mut self, written: &Poll<io::Result<usize>>) {
        match written {
            Poll::Ready(Ok(bytes)) => self.sent = self.sent.saturating_add(u64::try_from(*bytes).unwrap_or(0)),
            Poll::Ready(Err(_)) => return,
            Poll::Pending => self.held_back = true,
        }
        let elapsed = self.since.elapsed();
        if elapsed < WINDOW {
            return;
        }
        if self.held_back
            && let Ok(size) = self.send_buffer_size()
            && let Some(wanted) = self.sizer.next(size, self.sent, elapsed)
            && let Err(e) = SockRef::from(self.half.as_ref()).set_send_buffer_size(wanted)
        {
            tracing::debug!("Cannot grow a send buffer to {wanted}: {e}");
        }
        self.since = Instant::now();
        self.sent = 0;
        self.held_back = false;
    }
}

impl AsyncWrite for SizedWriter {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.half).poll_write(cx, data);
        self.wrote(&written);
        written
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.half).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.half).poll_shutdown(cx)
    }
}
