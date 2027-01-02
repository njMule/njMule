// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The bytes of a file as a player asks for them. Those of an unfinished download go out as far as they are on the
//! disk, and the player waits for the next ones: players ask for everything up to the end of the file at once.

use std::io::{self, SeekFrom};
use std::path::Path;
use std::time::Duration;

use axum::body::Bytes;
use futures_util::stream::{self, Stream};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::api::nj_mule_engine::NjMuleEngine;
use crate::remote::stream_tokens::SEEK_WAIT_TIMEOUT;

const CHUNK: u64 = 64 * 1024;
/// The engine is asked again after this many bytes: the blocks that follow keep their priority while a film plays.
const ASK_EVERY: u64 = 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// What became of the bytes waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Awaited {
    /// So many bytes are on the disk.
    Here(u64),
    /// None came in time.
    Late,
    /// The download is no longer there.
    Gone,
    /// njMule closes.
    Closing,
}

/// The unfinished download whose bytes are streamed.
#[derive(Debug, Clone)]
pub struct Unfinished<E> {
    pub engine: E,
    pub hash: [u8; 16],
    pub closing: watch::Receiver<bool>,
}

impl<E: NjMuleEngine> Unfinished<E> {
    /// How many bytes from `start` up to `end` are on the disk, waiting at most `patience` for the first one.
    pub async fn wait_for(&mut self, start: u64, end: u64, patience: Duration) -> Awaited {
        let give_up = Instant::now().checked_add(patience).unwrap_or_else(Instant::now);
        loop {
            match self.engine.seek_download(self.hash, start, end).await {
                Some(0) => {}
                Some(bytes) => return Awaited::Here(bytes),
                // Once finished it is no download, and its data is all there.
                None => match self.engine.preview_target(self.hash, false).await {
                    Some(target) if target.complete => {
                        return Awaited::Here(end.saturating_sub(start).saturating_add(1));
                    }
                    _ => return Awaited::Gone,
                },
            }
            if *self.closing.borrow() {
                return Awaited::Closing;
            }
            if Instant::now() >= give_up {
                return Awaited::Late;
            }
            tokio::select! {
                () = tokio::time::sleep(LOOK_EVERY) => {}
                changed = self.closing.changed() => if changed.is_err() {
                    return Awaited::Closing;
                }
            }
        }
    }
}

struct Reader<E> {
    file: File,
    position: u64,
    left: u64,
    // Bytes from the position on that are known to be on the disk.
    ready: u64,
    unfinished: Option<Unfinished<E>>,
}

impl<E: NjMuleEngine> Reader<E> {
    async fn next(&mut self) -> io::Result<Bytes> {
        if self.ready == 0 {
            self.ready = self.look_ahead().await?;
        }
        let want = usize::try_from(self.left.min(self.ready).min(CHUNK)).unwrap_or(0);
        let mut buffer = vec![0u8; want];
        let read = self.file.read(&mut buffer).await?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer.truncate(read);
        let read = u64::try_from(read).unwrap_or(u64::MAX);
        self.position = self.position.saturating_add(read);
        self.left = self.left.saturating_sub(read);
        self.ready = self.ready.saturating_sub(read);
        Ok(Bytes::from(buffer))
    }

    async fn look_ahead(&mut self) -> io::Result<u64> {
        let Some(unfinished) = &mut self.unfinished else {
            return Ok(self.left);
        };
        let last = self.position.saturating_add(self.left).saturating_sub(1);
        match unfinished.wait_for(self.position, last, SEEK_WAIT_TIMEOUT).await {
            Awaited::Here(bytes) => Ok(bytes.min(ASK_EVERY)),
            Awaited::Late => Err(io::Error::new(io::ErrorKind::TimedOut, "the next bytes have not been downloaded")),
            Awaited::Gone => Err(io::Error::new(io::ErrorKind::NotFound, "the download no longer exists")),
            Awaited::Closing => Err(io::Error::new(io::ErrorKind::Interrupted, "njMule is closing")),
        }
    }
}

/// `length` bytes of the file at `path` from `start` on, those of an `unfinished` download as they arrive.
pub async fn open<E: NjMuleEngine>(
    path: &Path,
    start: u64,
    length: u64,
    unfinished: Option<Unfinished<E>>,
) -> io::Result<impl Stream<Item = io::Result<Bytes>> + Send + use<E>> {
    let mut file = File::open(path).await?;
    if length > 0 {
        file.seek(SeekFrom::Start(start)).await?;
    }
    let reader = Reader { file, position: start, left: length, ready: 0, unfinished };
    Ok(stream::unfold(Some(reader), |reader| async move {
        let mut reader = reader.filter(|reader| reader.left > 0)?;
        match reader.next().await {
            Ok(bytes) => Some((Ok(bytes), Some(reader))),
            Err(e) => {
                tracing::debug!("A preview ends early: {e}");
                Some((Err(e), None))
            }
        }
    }))
}
