// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A client that may download from us, over the upload side of its link: it asks for a file, its parts and hash set
//! and a place in our queue; with a slot it asks for blocks.

use std::collections::{HashSet, VecDeque};
use std::net::IpAddr;
use std::ops::ControlFlow;

use crate::files::file_types;
use crate::files::hash::ed2k;
use crate::files::shared_files::{SharedFile, SharedFiles};
use crate::peer::peer_link::LinkHandle;
use crate::protocol::ed2k::client_messages::{self, FileName, NameRequest, RequestParts};
use crate::protocol::ed2k::file_description;
use crate::protocol::ed2k::file_entry::FileEntry;
use crate::protocol::ed2k::hello::{self, Hello};
use crate::protocol::ed2k::low_id_messages::UdpCheckRequest;
use crate::protocol::ed2k::source_exchange as exchange;
use crate::protocol::io::{DecodeError, PacketWriter, StringEncoding};
use crate::protocol::packet::opcodes::{client, extended};
use crate::protocol::packet::{Packet, protocol};
use crate::protocol::tag::{Ed2kTagFormat, Tag, TagName, file_tag};
use crate::upload::uploadable::Uploadable;

/// Blocks a client may have waiting at once.
pub const MAX_PENDING_BLOCKS: usize = 32;
/// The largest block a client may ask for.
pub const MAX_BLOCK: u64 = 3 * ed2k::EMBLOCKSIZE;
/// Files neither shared nor downloaded a client may ask us for on one connection before it is dropped.
// The files a client asked for on one connection that are remembered.
const MAX_NAMED: usize = 32;
pub const UNKNOWN_FILES_LIMIT: usize = 6;
/// The answer to a client browsing our files stays below this size, which every client takes.
pub const MAX_SHARED_LIST: usize = 1_000_000;
/// The pseudo-directory a client browsing by directory sees our files in.
pub const FILES_DIRECTORY: &str = "!Other";

/// The shared files a client may browse: refused, or visited lazily without cloning.
pub trait SharedFilesView {
    fn allowed(&self) -> bool;

    fn visit(&self, visitor: &mut dyn FnMut(&SharedFile) -> ControlFlow<()>);
}

impl SharedFilesView for Option<&SharedFiles> {
    fn allowed(&self) -> bool {
        self.is_some()
    }

    fn visit(&self, visitor: &mut dyn FnMut(&SharedFile) -> ControlFlow<()>) {
        if let Some(files) = self {
            for file in files.files() {
                if visitor(file).is_break() {
                    break;
                }
            }
        }
    }
}

impl SharedFilesView for Option<&[SharedFile]> {
    fn allowed(&self) -> bool {
        self.is_some()
    }

    fn visit(&self, visitor: &mut dyn FnMut(&SharedFile) -> ControlFlow<()>) {
        if let Some(files) = self {
            for file in *files {
                if visitor(file).is_break() {
                    break;
                }
            }
        }
    }
}

impl SharedFilesView for Option<Vec<SharedFile>> {
    fn allowed(&self) -> bool {
        self.is_some()
    }

    fn visit(&self, visitor: &mut dyn FnMut(&SharedFile) -> ControlFlow<()>) {
        self.as_deref().visit(visitor);
    }
}

/// The shared files a client may browse; denied when the preferences do not let it look.
pub type Visible<'a> = &'a dyn SharedFilesView;
/// Our file of a hash to upload: a complete one, or a download with its checked parts.
pub type Find<'a> = &'a dyn Fn(&[u8; 16]) -> Option<Uploadable>;

/// One requested block of a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Block {
    pub file: [u8; 16],
    pub start: u64,
    pub end: u64,
}

/// What a session asks of the uploads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// The client asks for an upload of the file.
    Upload([u8; 16]),
    /// The client asks for the file by its name.
    Named([u8; 16]),
    /// The client asked for blocks.
    Blocks,
    /// The client does not want more data now.
    Stopped,
    /// The client broke the rules; the connection is closed.
    Misbehaved,
    /// The client asked for too many files we do not have on its connection, which closes.
    UnknownFiles,
    /// The client asked for blocks of a file we no longer share.
    FileGone,
    /// The client asks for the other sources of a file.
    Sources(exchange::Request),
    /// The client, a Kad node, confirms it reached our TCP port.
    Reached,
    /// The client, a Kad node, asks for the datagram of its UDP firewall test.
    UdpCheck(UdpCheckRequest),
    /// The client asks for the AICH recovery data of a part, which the shared files give.
    Recovery(RecoveryAsked),
}

/// A part of a file whose AICH recovery data a client asks for, for the tree with `master`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryAsked {
    pub file: [u8; 16],
    pub part: u16,
    pub master: [u8; 20],
}

/// The answer to a request of recovery data: the data when there is some, else the file hash alone.
pub fn recovery_answer(asked: &RecoveryAsked, data: Option<&[u8]>) -> Packet {
    let mut out = PacketWriter::new();
    out.hash16(&asked.file);
    if let Some(data) = data {
        out.u16(asked.part).hash20(&asked.master).bytes(data);
    }
    Packet::written(protocol::EMULE, extended::AICHANSWER, out)
}

pub struct UploadSession {
    // The files the client asked for on this connection, the latest last.
    named: VecDeque<[u8; 16]>,
    link: LinkHandle,
    peer: Hello,
    file: Option<[u8; 16]>,
    pending: VecDeque<Block>,
    // Blocks sent in this slot are not sent again.
    sent: HashSet<Block>,
    unknown: HashSet<[u8; 16]>,
    // Our files were listed to the client: once a connection, as the list can take a megabyte.
    listed: bool,
    slot: bool,
    // Whether credits apply to the client: its identity proven, or it does not take part.
    trusted: bool,
    // The client asked for too many files we do not have; told once.
    flooded: bool,
    // The files whose comment the client heard, or would have: once a connection.
    commented: HashSet<[u8; 16]>,
    // What the client told of the file it asked for last.
    told: Option<NameRequest>,
}

impl UploadSession {
    pub fn new(link: LinkHandle, peer: Hello) -> Self {
        Self {
            named: VecDeque::new(),
            link,
            peer,
            file: None,
            pending: VecDeque::new(),
            sent: HashSet::new(),
            unknown: HashSet::new(),
            listed: false,
            slot: false,
            trusted: false,
            flooded: false,
            commented: HashSet::new(),
            told: None,
        }
    }

    /// Whether the client is to hear our comment of `file` now: it takes comments, and was not told on this
    /// connection.
    pub fn comment_once(&mut self, file: &[u8; 16]) -> bool {
        file_description::accepted(&self.peer) && self.commented.insert(*file)
    }

    pub fn user_hash(&self) -> [u8; 16] {
        self.peer.user_hash
    }

    /// What the client told of `file` as it asked for it.
    pub fn told(&self, file: &[u8; 16]) -> Option<&NameRequest> {
        self.told.as_ref().filter(|told| told.file == *file)
    }

    pub fn link(&self) -> &LinkHandle {
        &self.link
    }

    pub fn peer(&self) -> &Hello {
        &self.peer
    }

    pub fn is_trusted(&self) -> bool {
        self.trusted
    }

    pub fn set_trusted(&mut self, trusted: bool) {
        self.trusted = trusted;
    }

    pub fn has_pending_blocks(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The next requested block, if any.
    pub fn next_block(&mut self) -> Option<Block> {
        let block = self.pending.pop_front()?;
        self.sent.insert(block.clone());
        Some(block)
    }

    /// Gives the client its slot.
    pub fn accept(&mut self) {
        self.slot = true;
        self.pending.clear();
        self.sent.clear();
        // What tells the client where it stands goes in order with the data: a client drops the data that comes after
        // the end of its slot.
        self.link.send_data(Packet::empty(protocol::EDONKEY, client::ACCEPTUPLOADREQ));
    }

    /// Tells the client its place in our queue.
    pub fn send_rank(&self, rank: u32) {
        let mut out = PacketWriter::new();
        out.u16(u16::try_from(rank).unwrap_or(u16::MAX)).bytes(&[0; 10]);
        self.link.send_data(Packet::written(protocol::EMULE, extended::QUEUERANKING, out));
    }

    /// Takes the slot away; the client goes back to waiting at `rank`.
    pub fn end_slot(&mut self, rank: u32) {
        if self.slot {
            self.slot = false;
            self.pending.clear();
            self.link.send_data(Packet::empty(protocol::EDONKEY, client::OUTOFPARTREQS));
        }
        self.send_rank(rank);
    }

    /// Handles a packet of the upload side; `find` gives our complete file of a hash, `visible` the files the client
    /// may browse.
    pub fn received(
        &mut self,
        packet: &Packet,
        ours: &Hello,
        find: Find<'_>,
        visible: Visible<'_>,
    ) -> Result<Option<Request>, DecodeError> {
        let request = self.request(packet, ours, find, visible)?;
        if self.flooded {
            self.flooded = false;
            return Ok(Some(Request::UnknownFiles));
        }
        Ok(request)
    }

    fn request(
        &mut self,
        packet: &Packet,
        ours: &Hello,
        find: Find<'_>,
        visible: Visible<'_>,
    ) -> Result<Option<Request>, DecodeError> {
        match (packet.protocol(), packet.opcode()) {
            (protocol::EDONKEY, client::HELLO) => {
                let again = Hello::decode(packet)?;
                // Becoming another client on the same connection would take over that client's place and slot.
                if again.user_hash != self.peer.user_hash {
                    return Ok(Some(Request::Misbehaved));
                }
                self.peer = again;
                if let Ok(answer) = ours.to_peer_at(&self.link.remote().ip()).encode(true) {
                    self.link.send(answer);
                }
            }
            (protocol::EDONKEY, client::REQUESTFILENAME) => {
                let request = NameRequest::decode(packet)?;
                let hash = request.file;
                self.told = Some(request);
                if let Some(file) = self.lookup(&hash, find) {
                    self.name(hash);
                    self.send_or_log((FileName { file: hash, name: file.name }).encode());
                    return Ok(Some(Request::Named(hash)));
                }
            }
            (protocol::EDONKEY, client::SETREQFILEID) => {
                let hash = client_messages::file_of(packet)?;
                let found = self.lookup(&hash, find);
                self.file = found.as_ref().map(|file| file.hash);
                if let Some(file) = found {
                    self.name(hash);
                    self.send_or_log(file.status().encode());
                } else {
                    self.link.send(client_messages::for_file(client::FILEREQANSNOFIL, &hash));
                }
            }
            (protocol::EDONKEY, client::HASHSETREQUEST) => {
                let hash = client_messages::file_of(packet)?;
                if let Some(file) = self.lookup(&hash, find).filter(|file| !file.part_hashes.is_empty()) {
                    self.send_or_log((client_messages::HashSet { file: hash, parts: file.part_hashes }).encode());
                }
            }
            (protocol::EDONKEY, client::STARTUPLOADREQ) => {
                if packet.length() >= 16 {
                    let hash = client_messages::file_of(packet)?;
                    if let Some(file) = self.lookup(&hash, find) {
                        self.name(file.hash);
                        self.file = Some(file.hash);
                    }
                }
                return Ok(self.file.map(Request::Upload));
            }
            (protocol::EDONKEY, client::REQUESTPARTS) | (protocol::EMULE, extended::REQUESTPARTS_I64) => {
                return Ok(self.blocks(&RequestParts::decode(packet)?, find));
            }
            (protocol::EDONKEY, client::CANCELTRANSFER | client::END_OF_DOWNLOAD) => {
                self.slot = false;
                self.pending.clear();
                return Ok(Some(Request::Stopped));
            }
            (protocol::EDONKEY, client::ASKSHAREDFILES) => self.shared_files_asked(None, visible),
            (protocol::EDONKEY, client::ASKSHAREDDIRS) => self.shared_directories_asked(visible),
            (protocol::EDONKEY, client::ASKSHAREDFILESDIR) => {
                let mut input = packet.reader();
                let length = usize::from(input.u16()?);
                let directory = input.bytes(length)?.to_vec();
                self.shared_files_asked(Some(directory), visible);
            }
            (protocol::EMULE, extended::PUBLICIP_REQ) => {
                if let IpAddr::V4(ip) = self.link.remote().ip() {
                    self.link.send(Packet::of(protocol::EMULE, extended::PUBLICIP_ANSWER, ip.octets().to_vec()));
                }
            }
            (protocol::EMULE, extended::REQUESTSOURCES2) => {
                return Ok(Some(Request::Sources(exchange::Request::decode(packet)?)));
            }
            (protocol::EMULE, extended::KAD_FWTCPCHECK_ACK) => return Ok(Some(Request::Reached)),
            (protocol::EMULE, extended::FWCHECKUDPREQ) => {
                return Ok(Some(Request::UdpCheck(UdpCheckRequest::decode(packet)?)));
            }
            (protocol::EMULE, extended::AICHFILEHASHREQ) => {
                let hash = client_messages::file_of(packet)?;
                if let Some(master) = find(&hash).and_then(|file| file.aich_hash) {
                    let mut out = PacketWriter::new();
                    out.hash16(&hash).bytes(&master);
                    self.link.send(Packet::written(protocol::EMULE, extended::AICHFILEHASHANS, out));
                }
            }
            (protocol::EMULE, extended::AICHREQUEST) => {
                let mut input = packet.reader();
                let file = input.hash16()?;
                let part = input.u16()?;
                let master = input.hash20()?;
                return Ok(Some(Request::Recovery(RecoveryAsked { file, part, master })));
            }
            _ => {}
        }
        Ok(None)
    }

    // Real paths stay private: every file shows in one pseudo-directory, the one of single shared files.
    fn shared_directories_asked(&self, visible: Visible<'_>) {
        if !visible.allowed() {
            self.link.send(Packet::empty(protocol::EDONKEY, client::ASKSHAREDDENIEDANS));
            return;
        }
        let mut out = PacketWriter::new();
        out.u32(1);
        if out.string16(FILES_DIRECTORY, StringEncoding::Utf8).is_ok() {
            self.link.send(Packet::written(protocol::EDONKEY, client::ASKSHAREDDIRSANS, out));
        }
    }

    // The files the preferences let this client see, all of them or those of `directory`, echoed as asked. A client not
    // allowed gets an empty list or, for a directory, a refusal.
    fn shared_files_asked(&mut self, directory: Option<Vec<u8>>, visible: Visible<'_>) {
        if !visible.allowed() && directory.is_some() {
            self.link.send(Packet::empty(protocol::EDONKEY, client::ASKSHAREDDENIEDANS));
            return;
        }
        if self.listed {
            tracing::debug!("{} asked for our files again", self.link.remote());
            return;
        }
        self.listed = true;
        let empty = !visible.allowed() || directory.as_deref().is_some_and(|dir| dir != FILES_DIRECTORY.as_bytes());
        let large = self.peer.misc_options2() & hello::MISC2_LARGE_FILES != 0;
        let list = if empty {
            let mut out = PacketWriter::new();
            out.u32(0);
            out
        } else {
            listing_view(visible, large)
        };
        tracing::debug!("Our files listed to {}", self.peer.nick().unwrap_or("?"));
        match directory {
            None => {
                self.link.send(Packet::written(protocol::EDONKEY, client::ASKSHAREDFILESANSWER, list));
            }
            Some(directory) => {
                let mut out = PacketWriter::new();
                out.u16(u16::try_from(directory.len()).unwrap_or(0)).bytes(&directory).bytes(&list.into_byte_array());
                self.link.send(Packet::written(protocol::EDONKEY, client::ASKSHAREDFILESDIRANS, out));
            }
        }
    }

    // Only blocks of the file in upload, of at most three block sizes, and of parts we can send, are taken.
    fn blocks(&mut self, request: &RequestParts, find: Find<'_>) -> Option<Request> {
        let file = self.file.filter(|file| self.slot && *file == request.file)?;
        let Some(found) = find(&file).filter(Uploadable::is_shareable) else {
            return Some(Request::FileGone);
        };
        for range in request.ranges.iter().filter(|range| !range.is_empty()) {
            let block = Block { file, start: range.start, end: range.end };
            if range.end.saturating_sub(range.start) > MAX_BLOCK || !found.has(range.start, range.end) {
                tracing::debug!("Refusing block {}-{} to {}", range.start, range.end, self.link.remote());
                continue;
            }
            if !self.pending.contains(&block) && !self.sent.contains(&block) && self.pending.len() < MAX_PENDING_BLOCKS
            {
                self.pending.push_back(block);
            }
        }
        (!self.pending.is_empty()).then_some(Request::Blocks)
    }

    /// Whether the client asked for `file` of ours on this connection, by name, status or upload.
    pub fn asked(&self, file: &[u8; 16]) -> bool {
        self.named.contains(file)
    }

    fn name(&mut self, file: [u8; 16]) {
        self.named.retain(|named| *named != file);
        self.named.push_back(file);
        if self.named.len() > MAX_NAMED {
            self.named.pop_front();
        }
    }

    // Files above 4 GB only for clients that can take them; a client asking for many files we do not have floods us. A
    // download with nothing to give yet is ours, but no file to answer with.
    fn lookup(&mut self, hash: &[u8; 16], find: Find<'_>) -> Option<Uploadable> {
        let found = find(hash);
        if found.is_none() && self.unknown.insert(*hash) && self.unknown.len() >= UNKNOWN_FILES_LIMIT {
            tracing::debug!("{} asked for {} files we do not have", self.link.remote(), self.unknown.len());
            self.link.close();
            self.flooded = true;
        }
        let large = self.peer.misc_options2() & hello::MISC2_LARGE_FILES != 0;
        found.filter(|file| file.is_shareable() && (large || file.size <= ed2k::OLD_MAX_FILE_SIZE))
    }

    fn send_or_log(&self, packet: Result<Packet, crate::protocol::io::EncodeError>) {
        match packet {
            Ok(packet) => {
                self.link.send(packet);
            }
            Err(e) => tracing::warn!("Cannot answer {}: {e}", self.link.remote()),
        }
    }
}

/// `<u32 count>` and the entries of `files`, large ones only for a client that takes them; the list stops growing
/// past [`MAX_SHARED_LIST`] bytes.
pub fn listing(files: &[SharedFile], large: bool) -> PacketWriter {
    listing_view(&Some(files), large)
}

fn listing_view(visible: Visible<'_>, large: bool) -> PacketWriter {
    let mut entries = PacketWriter::new();
    let mut count = 0u32;
    visible.visit(&mut |file| {
        if entries.size() > MAX_SHARED_LIST {
            return ControlFlow::Break(());
        }
        if file.size > ed2k::OLD_MAX_FILE_SIZE && !large {
            return ControlFlow::Continue(());
        }
        let mut tags = vec![
            Tag::String { name: TagName::id(file_tag::FILENAME), value: file.name.clone() },
            Tag::Int { name: TagName::id(file_tag::FILESIZE), value: file.size },
        ];
        if let Some(kind) = file_types::of(&file.name) {
            tags.push(Tag::String { name: TagName::id(file_tag::FILETYPE), value: kind.to_owned() });
        }
        let entry = FileEntry { hash: file.hash, client_id: 0, port: 0, tags };
        if entry.write(&mut entries, Ed2kTagFormat::New).is_ok() {
            count = count.saturating_add(1);
        }
        ControlFlow::Continue(())
    });
    let mut out = PacketWriter::new();
    out.u32(count).bytes(&entries.into_byte_array());
    out
}
