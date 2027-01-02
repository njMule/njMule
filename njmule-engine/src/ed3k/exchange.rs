// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exchanges (`Protocol.md` §5.1, §5.2): one bidirectional QUIC stream each, carrying frames.

use std::sync::Arc;
use std::time::Duration;

use prost::Message;
use quinn::{ReadExactError, RecvStream, SendStream, VarInt};

use crate::ed3k::node::Peer;
use crate::ed3k::transport::CloseCode;
use crate::ed3k::wire::{
    Error, ErrorCode, Frame, FrameError, MAX_FRAME_BODY_LEN, encode_message, frame_type, inflate_body,
};

// Every give-up of an exchange has this code (§5.2).
const GIVEN_UP: VarInt = VarInt::from_u32(0);
const READ_CHUNK: usize = 64 * 1024;
// A varint of 64 bits takes ten bytes at most.
const MAX_VARINT: u32 = 10;
const DELIVERY_WAIT: Duration = Duration::from_secs(5);

/// Why an exchange gives nothing more, or a request was not served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The exchange or its connection ended.
    Ended,
    /// The header of a frame cannot be read: the connection was closed with `PROTOCOL`.
    Protocol,
    /// The body of a frame cannot be read.
    Malformed,
    /// The body of a frame needs what we do not have.
    Unsupported,
    /// The other side answered with an `Error`; the seconds to wait before asking again, 0 when not told.
    Refused(ErrorCode, u32),
    TimedOut,
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ended => f.write_str("the exchange ended"),
            Self::Protocol => f.write_str("a frame header cannot be read"),
            Self::Malformed => f.write_str("a frame cannot be read"),
            Self::Unsupported => f.write_str("a frame needs what we do not have"),
            Self::Refused(code, _) => write!(f, "refused: {code:?}"),
            Self::TimedOut => f.write_str("no answer in time"),
        }
    }
}

/// Keeps the connection of a peer in use.
pub(crate) struct Hold(Arc<Peer>);

impl Hold {
    pub(crate) fn of(peer: &Arc<Peer>) -> Self {
        peer.hold();
        Self(peer.clone())
    }

    pub(crate) fn peer(&self) -> &Arc<Peer> {
        &self.0
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.release();
    }
}

/// One exchange with a peer. Its connection stays open while a half is held.
pub struct Exchange {
    pub reader: Reader,
    pub writer: Writer,
}

/// What the other side sends.
pub struct Reader {
    hold: Hold,
    recv: RecvStream,
}

/// What we send; dropped, it ends our direction.
pub struct Writer {
    hold: Hold,
    send: SendStream,
}

impl Exchange {
    pub(crate) fn new(peer: &Arc<Peer>, send: SendStream, recv: RecvStream) -> Self {
        Self { reader: Reader { hold: Hold::of(peer), recv }, writer: Writer { hold: Hold::of(peer), send } }
    }

    pub fn peer(&self) -> &Arc<Peer> {
        &self.reader.hold.0
    }

    /// Answers with an `Error` and ends the exchange.
    pub async fn refuse(mut self, code: ErrorCode, retry_after: u32) {
        let error = Error { code: code as i32, retry_after };
        if self.writer.write(frame_type::ERROR, &error).await.is_ok() {
            self.writer.finish();
            self.writer.delivered().await;
        }
    }

    /// Answers with one frame and ends the exchange.
    pub async fn answer<M: Message>(mut self, kind: u64, message: &M) {
        if self.writer.write(kind, message).await.is_ok() {
            self.writer.finish();
            self.writer.delivered().await;
        }
    }
}

impl Reader {
    /// The next frame.
    pub async fn read(&mut self) -> Result<Frame, Fault> {
        let result = self.read_frame().await;
        if result == Err(Fault::Protocol) {
            self.hold.0.close(CloseCode::Protocol);
        }
        result
    }

    /// The next frame, decoded as the `kind` it must be; an `Error` in its place is why the request was refused.
    pub async fn expect<M: Message + Default>(&mut self, kind: u64) -> Result<M, Fault> {
        let frame = self.read().await?;
        if frame.frame_type == frame_type::ERROR {
            return Err(refusal(&frame));
        }
        if frame.frame_type != kind {
            return Err(Fault::Malformed);
        }
        M::decode(frame.body.as_slice()).map_err(|_| Fault::Malformed)
    }

    async fn read_frame(&mut self) -> Result<Frame, Fault> {
        // Ended before its first byte, an exchange holds no frame; within a header, a broken one.
        let tag = self.varint(Fault::Ended).await?;
        let length = self.varint(Fault::Protocol).await?;
        let length = usize::try_from(length).ok().filter(|len| *len <= MAX_FRAME_BODY_LEN).ok_or(Fault::Protocol)?;
        let body = self.bytes(length).await?;
        inflate_body(tag, body).map_err(|e| match e {
            FrameError::Protocol(_) => Fault::Protocol,
            FrameError::Malformed(_) => Fault::Malformed,
            FrameError::Unsupported(_) => Fault::Unsupported,
        })
    }

    async fn varint(&mut self, at_end: Fault) -> Result<u64, Fault> {
        let mut value = 0u64;
        for at in 0..MAX_VARINT {
            let mut byte = [0u8];
            match self.recv.read_exact(&mut byte).await {
                Ok(()) => {}
                Err(ReadExactError::FinishedEarly(_)) => return Err(if at == 0 { at_end } else { Fault::Protocol }),
                Err(ReadExactError::ReadError(_)) => return Err(Fault::Ended),
            }
            let [byte] = byte;
            // The tenth byte holds the 64th bit alone.
            if at.saturating_add(1) == MAX_VARINT && byte > 1 {
                return Err(Fault::Protocol);
            }
            value |= u64::from(byte & 0x7F).checked_shl(at.saturating_mul(7)).unwrap_or(0);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Fault::Protocol)
    }

    /// Exactly `length` bytes: those that follow a frame, or make its body. The buffer grows with what arrives.
    pub async fn bytes(&mut self, length: usize) -> Result<Vec<u8>, Fault> {
        let mut out = Vec::new();
        while out.len() < length {
            let wanted = length.saturating_sub(out.len()).min(READ_CHUNK);
            match self.recv.read_chunk(wanted, true).await {
                Ok(Some(chunk)) => {
                    out.extend_from_slice(&chunk.bytes);
                    self.hold.0.used();
                }
                Ok(None) | Err(_) => return Err(Fault::Ended),
            }
        }
        Ok(out)
    }
}

impl Writer {
    pub async fn write<M: Message>(&mut self, kind: u64, message: &M) -> Result<(), Fault> {
        let frame = encode_message(kind, message).map_err(|_| Fault::Malformed)?;
        self.write_bytes(&frame).await
    }

    pub async fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        self.send.write_all(bytes).await.map_err(|_| Fault::Ended)?;
        self.hold.0.used();
        Ok(())
    }

    /// Ends our direction: the other side reads to here.
    pub fn finish(&mut self) {
        let _ = self.send.finish();
    }

    /// Waits a while for the other side to have read what we sent.
    pub async fn delivered(&mut self) {
        let _ = tokio::time::timeout(DELIVERY_WAIT, self.send.stopped()).await;
    }

    pub(crate) fn reset(&mut self) {
        let _ = self.send.reset(GIVEN_UP);
    }
}

/// Why an `Error` frame says a request was refused. A code of no known meaning reads as `UNKNOWN`.
pub fn refusal(frame: &Frame) -> Fault {
    const DAY: u32 = 24 * 60 * 60;
    match Error::decode(frame.body.as_slice()) {
        Ok(error) => {
            Fault::Refused(ErrorCode::try_from(error.code).unwrap_or(ErrorCode::Unknown), error.retry_after.min(DAY))
        }
        Err(_) => Fault::Malformed,
    }
}
