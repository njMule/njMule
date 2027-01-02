// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The network side of the engine: the server list, the session with a server and the UDP status of the others, the
//! searches, the downloads and the uploads with the connections to other clients. One task owns all of it; the API,
//! the connection tasks, the disk threads and the timers reach it through its queues.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rand::SeedableRng;
use rand::rngs::StdRng;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::api::category::{self, Category};
use crate::api::download_info::{DownloadInfo, DownloadPriority, DownloadStatus, PreviewTarget, SourceInfo};
use crate::api::ed2k_link::FileLink;
use crate::api::engine_event::EngineEvent;
use crate::api::engine_status::EngineStatus;
use crate::api::file_comment::FileComment;
use crate::api::file_history::FileHistory;
use crate::api::friend::Friend;
use crate::api::kad_contact_info::KadContactInfo;
use crate::api::kad_info::KadInfo;
use crate::api::kad_note::KadNote;
use crate::api::kad_search_info::KadSearchInfo;
use crate::api::known_client::KnownClient;
use crate::api::log_line::Level as LogLevel;
use crate::api::nj_mule_engine::AddDownloadError;
use crate::api::peer_comment::PeerComment;
use crate::api::peer_info::{Identification as PeerIdentification, PeerInfo};
use crate::api::port_test::PortTest;
use crate::api::saved_search::SavedSearch;
use crate::api::search_request;
use crate::api::search_result::{Media, SearchResult};
use crate::api::server_info::ServerInfo;
use crate::api::shared_directory::SharedDirectory;
use crate::api::shared_file_info::SharedFileInfo;
use crate::api::spam_marks::SpamMarks;
use crate::api::upload_info::{BanInfo, UploadInfo, UploadState};
use crate::api::upload_priority::UploadPriority;
use crate::config::bind_interface::Binding;
use crate::config::obfuscation_mode::ObfuscationMode;
use crate::config::preferences::Preferences;
use crate::config::schedule::{Rule, Schedule};
use crate::config::shared_files_visibility::SharedFilesVisibility;
use crate::download::download_manager::{
    self, Action, Behaviour, Credited, DownloadEvent, DownloadManager, KadLink, LowIdSource, ServerLink,
};
use crate::download::download_session;
use crate::download::finished_downloads::FinishedDownloads;
use crate::download::import_parts::PartTaken;
use crate::ed3k::host::{HostRequest, News};
use crate::ed3k::session::Handle;
use crate::engine::address_watch::{AddressWatch, Reaction};
use crate::engine::default_lists;
use crate::engine::heartbeat::{Beat, Heartbeat};
use crate::engine::ip_filter_lists;
use crate::engine::keep_awake::KeepAwake;
use crate::engine::port_check::PortCheck;
use crate::engine::reachability_watch::{self, ReachabilityWatch};
use crate::engine::scheduler::{self, Change, Scheduler};
use crate::engine::switches::Switches;
use crate::engine::totals::{self, Totals};
use crate::engine::{ServerContext, Shared};
use crate::files::cancelled_files::{self, CancelledFiles};
use crate::files::container_sniffer::{self, ContainerVerdict};
use crate::files::file_comments::{self, FileComments};
use crate::files::hash::file_hasher::FileHashes;
use crate::files::part_file::PartFile;
use crate::files::part_file_storage::DiskDone;
use crate::files::share_exclude::ShareExcludeFilter;
use crate::files::shared_files::{AfterHash, Contents, Finished, Found, Listing, SharedFiles};
use crate::kad::kad_node::KadNode;
use crate::kad::kad_socket::Incoming;
use crate::net::relay_keeper::{Level, RelayKeeper};
use crate::net::tcp_connection::TcpConnection;
use crate::net::{doh_resolver, public_ipv6, tcp_connector, traffic, web_lists};
use crate::peer::client_history::ClientHistory;
use crate::peer::identities::{self, Identities, Session, Trust};
use crate::peer::identity_handshake::{Identity, Outcome as Identification};
use crate::peer::nat_traversal::RoutedConnection;
use crate::peer::peer_link::{self, LinkEvent, LinkHandle, LinkId, Side};
use crate::peer::server_nat::{Now as IntroducedNow, ServerNat, Target};
use crate::peer::{peer_greetings, peer_software};
use crate::persist::format::ip_filter_dat::Range;
use crate::persist::format::known_met::KnownFile;
use crate::persist::format::server_met::Server;
use crate::persist::format::{known2_met, nodes_dat};
use crate::persist::schedule_codec;
use crate::persist::{atomic_files, categories_codec};
use crate::protocol::crypt::stream_obfuscation::MAX_SERVER_PADDING;
use crate::protocol::ed2k::client_messages;
use crate::protocol::ed2k::hello::Hello;
use crate::protocol::ed2k::server_datagrams;
use crate::protocol::ed2k::server_messages::{self, CallbackRequested, Endpoint, IdChange, LOW_ID_LIMIT};
use crate::protocol::packet::opcodes::{client, extended, server_udp};
use crate::protocol::packet::{Packet, frame_limits, protocol};
use crate::protocol::tag::server_tag;
use crate::search::fake_file_detector::{self, Assessment, AssessmentInput, FakeRules};
use crate::search::search_manager::{
    Effect as SearchEffect, KadSearches, LookedUp, Scope, SearchManager, SpamRater, StartError, Timer,
};
use crate::search::search_parser;
use crate::search::seen_file_index::{self, SeenFileIndex};
use crate::search::spam_filter::{self, SpamFilter};
use crate::search::stored_searches;
use crate::security::connection_guard::{Admission, ConnectionGuard, Limits, Permit};
use crate::security::ip_filter::IpFilter;
use crate::server::file_publisher::{FilePublisher, Offer};
use crate::server::global_sources::{Asking, GlobalSources};
use crate::server::server_list::{self, Address, Priority, ServerList};
use crate::server::server_pinger::{self, Effect, ServerPinger};
use crate::server::server_route::ServerRoute;
use crate::server::server_session::{Context, Notice, Outcome, ServerSession};
use crate::server::server_udp::ServerUdp;
use crate::social::friends::Friends;
use crate::social::messaging::{self, Messaging};
use crate::upload::client_analyzer::{ClientAnalyzer, SourceStandings};
use crate::upload::credits::{self, Credits};
use crate::upload::queue_store;
use crate::upload::upload_manager::{self, BlockRead, UploadManager};
use crate::upload::upload_session;
use crate::upload::uploadable::Uploadable;
use crate::upload::wait_times::WaitTimes;
use crate::upnp::{gluetun_port_sync, port_forwarding};
use crate::util::instants;
use crate::util::ipv6;

mod chats;
pub(crate) mod ed3k;
mod filter;
mod forwarding;
mod kad;
mod ports;
mod server_nat;
mod shares;

use kad::KadSide;
pub use kad::{kad_options, kept_kad_sources};
use ports::KadRound;
use shares::SharesSide;

/// How long changes of the list wait to be saved together.
const SAVE_DELAY: Duration = Duration::from_secs(30);
/// A client called back is not called again before this.
const CALLBACK_REPEAT: Duration = Duration::from_secs(60);
/// Callbacks open at once at most.
const MAX_CALLBACKS_OPEN: usize = 8;
// Crypt options of a callback request: the client asks for or requires obfuscation.
const CRYPT_REQUESTED_OR_REQUIRED: u8 = 0x06;
// The links of the downloads deleted for receiving nothing, in the config directory.
const DELETED_LINKS_FILE: &str = "deleted-downloads.txt";

/// Where the outcome of a search for notes comes: the notes then known, or why Kad could not search.
pub type NotesOutcome = oneshot::Receiver<Result<Vec<KadNote>, String>>;

/// What the API changes in a download.
#[derive(Debug)]
pub enum DownloadChange {
    /// Pauses it and forgets its sources.
    Stop,
    /// Takes it back after a cancel, while its files are kept.
    Restore,
    PreviewFirst(bool),
    AutoSwap(bool),
    Priority(DownloadPriority),
    Category(u32),
    Rename(String),
    /// A source the user typed.
    AddSource(SocketAddr),
    /// Asks the source for this download, when it is free to move.
    SwapSource(SocketAddr),
}

use self::ed3k::IpBlocks;

/// What the API asks the network side.
#[derive(Debug)]
pub enum Command {
    ImportServers(Vec<Server>, oneshot::Sender<usize>),
    ConnectServer(Option<Address>, oneshot::Sender<Result<(), ConnectError>>),
    DisconnectServer(oneshot::Sender<()>),
    Servers(oneshot::Sender<Vec<ServerInfo>>),
    SetStaticServer(Address, bool, oneshot::Sender<bool>),
    /// A search where the scope says, or where the networks connected allow when there is none.
    StartSearch(String, Option<Scope>, oneshot::Sender<Result<u64, StartError>>),
    MoreResults(u64, oneshot::Sender<MoreAnswer>),
    /// Whether the server holds more results of a search, which `MoreResults` asks for.
    HasMoreResults(u64, oneshot::Sender<bool>),
    StopSearch(u64, oneshot::Sender<()>),
    /// Rates results for spam by the marks as they are now; off in the preferences, nothing is spam.
    RateSpam(Vec<SearchResult>, oneshot::Sender<Vec<SearchResult>>),
    /// Evaluates search results for fake-file heuristics and previously seen hashes.
    AssessSearchResults(Vec<SearchResult>, u64, oneshot::Sender<Vec<(Assessment, bool)>>),
    /// Evaluates downloads for fake-file heuristics and sniffed container headers.
    AssessDownloads(Vec<DownloadInfo>, oneshot::Sender<Vec<(Assessment, ContainerVerdict)>>),
    /// Marks results as spam, or as not spam, and keeps the marks.
    MarkSpam(Vec<SearchResult>, bool, oneshot::Sender<SpamMarks>),
    SpamMarks(oneshot::Sender<SpamMarks>),
    FileHistory(oneshot::Sender<FileHistory>),
    SharedFiles(oneshot::Sender<Vec<SharedFileInfo>>),
    /// Renames a shared file; false for a file not shared, why not for a name refused or a move that fails.
    RenameSharedFile([u8; 16], String, oneshot::Sender<Result<bool, String>>),
    /// Sets the upload priority of a shared file; false for a file not shared.
    SetUploadPriority([u8; 16], UploadPriority, oneshot::Sender<bool>),
    /// Sets the per-file PowerShare mode of a shared file; false for a file not shared.
    SetPowerShare([u8; 16], crate::upload::power_share::PowerShareFileMode, oneshot::Sender<bool>),
    /// The folders shared alone, then those shared with their subfolders.
    SharedDirectories(oneshot::Sender<Vec<SharedDirectory>>),
    /// Shares a folder, with its subfolders or alone; why not for a private one.
    ShareDirectory(PathBuf, bool, oneshot::Sender<Result<(), String>>),
    UnshareDirectory(PathBuf, oneshot::Sender<Result<(), String>>),
    /// Individual files shared outside shared folders.
    SharedSingleFiles(oneshot::Sender<Vec<PathBuf>>),
    /// Shares an individual file, or lifts a per-file exclusion.
    ShareFile(PathBuf, oneshot::Sender<Result<(), String>>),
    /// Unshares an individual file, or excludes a file inside a shared folder.
    UnshareFile(PathBuf, oneshot::Sender<Result<bool, String>>),
    /// Excludes a file inside a shared folder (for profile import).
    ExcludeFile(PathBuf, oneshot::Sender<Result<bool, String>>),
    AddDownload(Box<FileLink>, Option<u32>, Option<bool>, oneshot::Sender<Result<DownloadInfo, AddDownloadError>>),
    Downloads(oneshot::Sender<Vec<DownloadInfo>>),
    Sources(oneshot::Sender<Vec<SourceInfo>>),
    /// The clients we upload to, then those waiting for their slot, the next one first.
    Uploads(oneshot::Sender<Vec<UploadInfo>>),
    Bans(oneshot::Sender<Vec<BanInfo>>),
    /// Lifts the ban on an address; false when it was not banned.
    Unban(IpAddr, oneshot::Sender<bool>),
    PauseDownload([u8; 16], oneshot::Sender<Option<DownloadInfo>>),
    ResumeDownload([u8; 16], oneshot::Sender<Option<DownloadInfo>>),
    CancelDownload([u8; 16], oneshot::Sender<bool>),
    ClearCompleted(oneshot::Sender<usize>),
    ClearCompletedOne([u8; 16], oneshot::Sender<bool>),
    /// A change to a download: whether it was made (false for an unknown download), or why it was refused.
    ChangeDownload([u8; 16], DownloadChange, oneshot::Sender<Result<bool, String>>),
    /// Moves the sources shared with other downloads to this one (`true`) or this one's to the others: how many.
    SwapSources([u8; 16], bool, oneshot::Sender<usize>),
    DownloadData([u8; 16], oneshot::Sender<Option<PathBuf>>),
    PreviewTarget([u8; 16], bool, oneshot::Sender<Option<PreviewTarget>>),
    SeekDownload([u8; 16], u64, u64, oneshot::Sender<Option<u64>>),
    ImportPartsTargets(oneshot::Sender<Vec<crate::download::import_parts::ImportPartsTarget>>),
    SupplyHashSet([u8; 16], Vec<[u8; 16]>, oneshot::Sender<bool>),
    ImportPart([u8; 16], usize, Vec<u8>, oneshot::Sender<PartTaken>),
    PeerComments([u8; 16], oneshot::Sender<Vec<PeerComment>>),
    /// Downloads and uploads in detail, for diagnosing tests.
    Describe(oneshot::Sender<String>),
    Status(oneshot::Sender<Box<EngineStatus>>),
    Categories(oneshot::Sender<Vec<Category>>),
    /// The searches left open at the last exit.
    SavedSearches(oneshot::Sender<Vec<SavedSearch>>),
    /// Keeps these searches for the next start, in place of those kept before.
    SaveSearches(Vec<SavedSearch>, oneshot::Sender<Result<(), String>>),
    /// Replaces the categories, which must be valid and have different ids; answers why not.
    SetCategories(Vec<Category>, oneshot::Sender<Result<(), String>>),
    /// The rules of the schedule.
    Schedule(oneshot::Sender<Schedule>),
    /// The rule of the schedule in force, if any.
    ActiveRule(oneshot::Sender<Option<Rule>>),
    /// The preferences in force: those saved, with what the rule in force changes in them.
    Effective(oneshot::Sender<Preferences>),
    /// Our rating and comment of a file, if any.
    FileComment([u8; 16], oneshot::Sender<Option<FileComment>>),
    /// Our friends, in the order they were added.
    Friends(oneshot::Sender<Vec<Friend>>),
    /// Adds a friend, or changes its name and address.
    AddFriend(Friend, oneshot::Sender<Result<(), String>>),
    /// Removes a friend, and the friend slot with it; false when it is none.
    RemoveFriend([u8; 16], oneshot::Sender<Result<bool, String>>),
    /// The friend served first, if any.
    FriendSlot(oneshot::Sender<Option<[u8; 16]>>),
    /// Gives the friend slot to a friend, or takes it back with none; false for one who is no friend.
    SetFriendSlot(Option<[u8; 16]>, oneshot::Sender<bool>),
    /// Keeps our rating and comment of a file; an empty one takes it away.
    SetFileComment([u8; 16], FileComment, oneshot::Sender<Result<(), String>>),
    /// Saves the schedule and puts it in place of the one before; answers it as kept, or why it cannot be.
    SetSchedule(Schedule, oneshot::Sender<Result<Schedule, String>>),
    /// Tests our ports, a test already running on them going on; answers the test as it stands.
    TestPorts(oneshot::Sender<PortTest>),
    /// The test of our ports running or run last; none before the first.
    PortTest(oneshot::Sender<Option<PortTest>>),
    /// Adds a server the user gave; false when it is known already.
    AddServer(Address, oneshot::Sender<bool>),
    /// Removes a server, from the static list too; false when it is unknown.
    RemoveServer(Address, oneshot::Sender<bool>),
    /// Sets the priority a server is tried with; false when it is unknown.
    SetServerPriority(Address, Priority, oneshot::Sender<bool>),
    /// Replaces the IP filter with these ranges, kept in its file; answers how many it has, or why not.
    SetIpFilter(Vec<Range>, oneshot::Sender<Result<usize, String>>),
    /// Says hello to a client and runs the identification: told once its outcome is known, the connection closes or
    /// the wait is over.
    Hello(SocketAddr, oneshot::Sender<io::Result<PeerInfo>>),
    /// Sends a chat message to the client listening at the address, connecting first if needed; answers once taken.
    SendMessage(SocketAddr, String, oneshot::Sender<()>),
    KnownClients(oneshot::Sender<Vec<KnownClient>>),
    Kad(oneshot::Sender<Option<KadInfo>>),
    KadContacts(oneshot::Sender<Vec<KadContactInfo>>),
    KadSearches(oneshot::Sender<Vec<KadSearchInfo>>),
    /// The notes Kad gave on a file so far.
    KadNotes([u8; 16], oneshot::Sender<Vec<KadNote>>),
    /// Starts a search for the notes on a file and hands over where its outcome comes; none for a file neither
    /// downloaded nor shared.
    SearchKadNotes([u8; 16], oneshot::Sender<Option<NotesOutcome>>),
    ConnectKad(oneshot::Sender<()>),
    DisconnectKad(oneshot::Sender<()>),
    /// Whether Kad runs, and so checks again whether other nodes reach us.
    RecheckKad(oneshot::Sender<bool>),
    /// Joins Kad through a node; false while Kad does not run.
    BootstrapKad(SocketAddrV4, oneshot::Sender<bool>),
    AddKadContacts(Box<nodes_dat::Contents>, oneshot::Sender<io::Result<usize>>),
    /// Remembers another client's records of its files, and of their AICH trees; answers how many were new.
    AddKnownFiles(Vec<KnownFile>, Vec<known2_met::Entry>, oneshot::Sender<usize>),
    /// Where another client's download is copied before it is adopted.
    TempDir(oneshot::Sender<PathBuf>),
    /// Takes over another client's download, its part.met and data copied into our temp folder, in a category.
    AdoptDownload(PathBuf, PathBuf, u32, oneshot::Sender<io::Result<DownloadInfo>>),
    /// What the `ed3k` node asks.
    Ed3k(HostRequest),
    /// The `ed3k` node started, or stopped.
    Ed3kRuns(Option<Handle>),
    /// Which hosts the IP filter blocks.
    IpBlocks(oneshot::Sender<IpBlocks>),
    Stop(oneshot::Sender<()>),
}

/// What a request for more results of a search comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoreAnswer {
    Asked,
    /// The search cannot get more results now.
    Refused,
    /// No such search.
    Unknown,
}

/// Why a connection cannot be asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// The address is refused: a LAN address while they are filtered.
    Refused(String),
    /// No server is known to connect to.
    NoServer,
}

// What timers and helper tasks report.
#[derive(Debug)]
enum Tick {
    Ping,
    Save,
    // The `ed3k` node listens at another port, or at none for Kad to take the one it had.
    Ed3kPortChanged,
    Ed3kLeftPort,
    // The wait for the identification of a client we said hello to is over.
    ProbeOver(LinkId),
    Search(Timer),
    Hashing(Found),
    Hashed(Found, Result<FileHashes, String>, AfterHash),
    // What a shared file holds was read.
    ContentsRead([u8; 16], Option<Contents>),
    // Background write of `known.met` / `known2_64.met` finished.
    SharesSaved,
    // Background write of `clients.met` finished.
    CreditsSaved { failed: bool },
    // Background write of `upload_wait_times.dat` finished.
    WaitTimesSaved { failed: bool },
    SeenFilesNotSaved,
    // Background write of `nodes.dat` and the Kad index files finished.
    KadSaved,
    // What a scan of the shared folders read.
    Listed(Listing),
    // A shared folder changed.
    SharesChanged,
    // The preferences changed.
    PreferencesChanged,
    // What the router made of the mappings asked in a run: the outcome, the router and a line for the log.
    Forwarded(u64, port_forwarding::Outcome, String, String),
    // An update from the Gluetun VPN sidecar port sync task.
    Gluetun(u64, gluetun_port_sync::GluetunUpdate),
    // A UDP test helper's link ended, after asking it for its datagram or not.
    KadUdpCheckEnded(u32, bool),
    // Kad's socket left its port: Kad starts again.
    KadStart,
    // The server UDP socket moved off Kad's port: attach the new one and start Kad.
    ServerUdpMoved(Option<UdpSocket>),
    // The lists of the preferences fetched for the IP filter, or why none could be.
    IpFilterFetched(Result<Vec<Range>, String>),
    // The connection with a firewalled client a server introduced opened, or not.
    Met(Target, bool),
    // A connection we opened through the routers may still be without a greeting.
    Greet(LinkId),
}

/// How often the clients with a slot are saved, to be called again after a restart.
const SLOTS_SAVE_INTERVAL: Duration = Duration::from_secs(600);
/// How often what the uploads count of the downloads is brought up to date.
const UPKEEP_INTERVAL: Duration = Duration::from_secs(10);
// How often the files seen in searches are saved.
const SEEN_SAVE_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How long the client at the other end of a connection we opened through the routers may take to greet us first.
const GREETING_AWAITED: Duration = Duration::from_secs(2);
/// How often the network interface of the preferences is looked at: it may go, as a VPN that drops, come back, or
/// come back with another address.
const BIND_CHECK_SECONDS: u32 = 10;
/// How often the keep-awake helper is updated while files are transferred.
const KEEP_AWAKE_SECONDS: u32 = 30;

// What the connections to other clients bring.
enum PeerEvent {
    // A client's connection the guard admitted, plain or obfuscated, with its permit.
    Accepted(Box<tcp_connector::Connection>, Permit),
    Connected(SocketAddr, Box<io::Result<tcp_connector::Connection>>),
    // A client we call for the upload slot its turn brought, by user hash.
    UploadCall([u8; 16], Box<io::Result<tcp_connector::Connection>>),
    // A client we call back on a server's request.
    CalledBack(SocketAddr, Box<io::Result<tcp_connector::Connection>>),
    Resolved([u8; 16], Vec<SocketAddr>),
    // The connection of a hello asked through the API, and who waits for the answer.
    Probed(Box<io::Result<tcp_connector::Connection>>, oneshot::Sender<io::Result<PeerInfo>>),
    // The connection to a node that offered to be our Kad buddy, by the buddy link's attempt.
    BuddyDialed(u64, Box<io::Result<tcp_connector::Connection>>),
    // Our own connection for a chat with the client listening at the address.
    ChatConnected(SocketAddr, Box<io::Result<tcp_connector::Connection>>),
    // A connection through the routers, and whether we say hello first: we took it.
    Routed(Box<RoutedConnection>, bool),
}

// How long a client we call for its upload slot has to accept the connection.
const UPLOAD_CALL_TIMEOUT: Duration = Duration::from_secs(45);

/// How often the offer of our files, the downloads and the other servers are looked at.
const SECOND: Duration = Duration::from_secs(1);

// A connection with another client, and what it said of itself once it greeted us.
struct Peer {
    handle: LinkHandle,
    hello: Option<Hello>,
    // The secure identification of the client, once it greeted us.
    identity: Option<Session>,
    incoming: bool,
    // Through the routers: either side's hello may come first, and only a hello gets our answer.
    routed: bool,
    // The address of a client we call back, free to be called again once it answered our hello or left.
    called_back: Option<SocketAddr>,
    // The user hash of a client we called for its upload slot, until it answers our hello.
    upload_for: Option<[u8; 16]>,
    // Held while the connection lives: the guard counts it.
    _permit: Option<Permit>,
    // What a friend asks that others may not, held until its identity is proven or fails: user hashes travel in clear,
    // and clients ask for our files or write before their signature comes.
    held: Vec<Packet>,
}

/// Packets of a friend held at most while its identity is being proven.
const MAX_HELD: usize = 16;

// A hello of ours asked through the API: the client's answer, then the identification.
struct Probe {
    handle: LinkHandle,
    hello: Option<Hello>,
    identity: Option<Session>,
    answer: Option<oneshot::Sender<io::Result<PeerInfo>>>,
}

// What the network side gets on its queues.
struct Queues {
    commands: mpsc::UnboundedReceiver<Command>,
    outcomes: mpsc::UnboundedReceiver<Outcome>,
    ticks: mpsc::UnboundedReceiver<Tick>,
    datagrams: mpsc::UnboundedReceiver<(SocketAddr, Packet)>,
    links: mpsc::UnboundedReceiver<LinkEvent>,
    peers: mpsc::UnboundedReceiver<PeerEvent>,
    disk: mpsc::UnboundedReceiver<DiskDone>,
    reads: mpsc::UnboundedReceiver<BlockRead>,
    kad: mpsc::UnboundedReceiver<Incoming>,
}

// Shared read-mostly state consulted by `ConnectionGuard` from the accept loop.
struct GuardState {
    banned: HashMap<IpAddr, Instant>,
    // The server we are on and those we log in to, several at once at times: they test our port.
    servers: HashSet<u32>,
    kad_awaited: HashSet<u32>,
    limits: Limits,
}

impl Default for GuardState {
    fn default() -> Self {
        Self { banned: HashMap::new(), servers: HashSet::new(), kad_awaited: HashSet::new(), limits: Limits::DEFAULT }
    }
}

pub struct Network {
    shared: Arc<Shared>,
    servers: ServerList,
    session: ServerSession,
    pinger: ServerPinger,
    pinging: Option<JoinHandle<()>>,
    saving: Option<JoinHandle<()>>,
    udp: Option<ServerUdp>,
    // Admits the connections clients open to us.
    guard: Arc<ConnectionGuard>,
    guard_state: Arc<RwLock<GuardState>>,
    // Keeps the server socket on the UDP relay of a SOCKS5 proxy, when the preferences have one.
    server_relay: Option<RelayKeeper>,
    datagrams: mpsc::UnboundedSender<(SocketAddr, Packet)>,
    accepting: Option<JoinHandle<()>>,
    following: Option<JoinHandle<()>>,
    // The preferences in force, the saved ones with the limits of the scheduler's rule, as the network last applied
    // them: those it reads.
    applied: Preferences,
    scheduler: Scheduler,
    since_schedule_check: u32,
    // The IP filter, which the guard, the server list, the downloads and Kad read from their tasks too.
    ip_filter: watch::Sender<Arc<IpFilter>>,
    // When the lists of the preferences are next looked at, whether they are being fetched, and when the last update
    // that failed was tried.
    ip_filter_check_at: Instant,
    ip_filter_updating: bool,
    ip_filter_tried: Option<Instant>,
    // The test of our ports running or run last, and the Kad node it counts on.
    port_check: Option<PortCheck>,
    // The router asked to forward our ports, and how it answered.
    upnp: forwarding::Upnp,
    // Optional Gluetun VPN sidecar port sync.
    gluetun: forwarding::Gluetun,
    port_check_kad: Option<KadRound>,
    // The interface the sockets are on, and the seconds since it was last looked at.
    binding: Binding,
    since_bind_check: u32,
    // The UDP keys of the servers asked obfuscated, by address and port, for their answers.
    server_udp_keys: Arc<Mutex<HashMap<(u32, u16), u32>>>,
    // Firewalled clients met with the help of servers, and the servers that send to the client UDP port for it.
    server_nat: ServerNat,
    introducers: server_nat::Introducers,
    next_upkeep: Instant,
    heartbeat: Heartbeat,
    // Whether the clients that had a slot when njMule stopped were called, and when those with one are saved next.
    slots_recalled: bool,
    next_slots_save: Instant,
    ticks: mpsc::UnboundedSender<Tick>,
    random: StdRng,
    callbacks: HashMap<SocketAddr, Instant>,
    calling: HashSet<SocketAddr>,
    our_ip: u32,
    // The categories downloads may be in, by id, also read by the download queue to pick each file's incoming folder.
    categories: Vec<Category>,
    categories_live: Arc<Mutex<Vec<Category>>>,
    // The all-time totals before this session, and when it started.
    totals: Totals,
    started: Instant,
    // Our public IPv6 address, which clients may reach us at; checked again with the interface.
    our_ipv6: Option<Ipv6Addr>,
    addresses: AddressWatch,
    reachability: ReachabilityWatch,
    since_reachability_tick: u64,
    last_high_id_at: Option<Instant>,
    last_kad_firewalled: bool,
    keep_awake: KeepAwake,
    since_keep_awake: u32,
    searches: SearchManager,
    known_searches: HashSet<u64>,
    spam: SpamFilter,
    seen_files: SeenFileIndex,
    fake_rules: FakeRules,
    sniff_cache: HashMap<[u8; 16], ContainerVerdict>,
    cancelled: CancelledFiles,
    // Our ratings and comments of files, which Kad notes and the clients asking for a file carry.
    comments: Arc<Mutex<FileComments>>,
    friends: Friends,
    // The friend served first, for this run only; only friends get it.
    friend_slot: Option<[u8; 16]>,
    messaging: Messaging,
    // Our own connections for chats.
    chats: HashMap<LinkId, LinkHandle>,
    shared_files: SharedFiles,
    shares: SharesSide,
    publisher: FilePublisher,
    downloads: DownloadManager,
    finished: FinishedDownloads,
    uploads: UploadManager,
    // Background write of `clients.met` in flight, serialized so only one runs at a time.
    credits_saving: Option<JoinHandle<()>>,
    // Background write of `upload_wait_times.dat` in flight, serialized so only one runs at a time.
    wait_times_saving: Option<JoinHandle<()>>,
    seen_saving: Option<JoinHandle<()>>,
    next_seen_save: Instant,
    global: GlobalSources,
    peers: HashMap<LinkId, Peer>,
    probes: HashMap<LinkId, Probe>,
    next_link: LinkId,
    // Our key, which clients ask us to prove we own; the keys they proved to own are kept with the uploads' credits.
    identities: Identities,
    // The clients met, by user hash.
    history: ClientHistory,
    link_events: mpsc::UnboundedSender<LinkEvent>,
    peer_events: mpsc::UnboundedSender<PeerEvent>,
    kad: KadSide,
    // The `ed3k` node, while it runs.
    ed3k: Option<Handle>,
    // The `ed3k` index node of the server we are connected to, as it names it.
    server_index_node: Option<String>,
    default_lists: bool,
    automatic_connections: bool,
    probe_ipv6: bool,
}

/// Starts the network side; it runs until it is asked to stop.
pub async fn start(
    shared: Arc<Shared>,
    commands: mpsc::UnboundedReceiver<Command>,
    udp: Option<UdpSocket>,
    listener: Option<TcpListener>,
    switches: Switches,
) -> io::Result<JoinHandle<()>> {
    let dirs = &shared.dirs;
    let server_met = dirs.config.join(server_list::FILE_NAME);
    atomic_files::cleanup_interrupted_write(&server_met);
    let new_profile = !server_met.exists() && !atomic_files::bak_path(&server_met).exists();
    let mut servers = ServerList::load(&server_met).unwrap_or_else(|e| {
        tracing::warn!("Cannot read the server list: {e}");
        ServerList::default()
    });
    if let Err(e) = servers.load_statics(&dirs.config.join(server_list::STATIC_FILE_NAME)) {
        tracing::warn!("Cannot read the static servers: {e}");
    }
    let (outcomes_in, outcomes) = mpsc::unbounded_channel();
    let (ticks_in, ticks) = mpsc::unbounded_channel();
    let (datagrams_in, datagrams) = mpsc::unbounded_channel();
    let server_udp_keys: Arc<Mutex<HashMap<(u32, u16), u32>>> = Arc::default();
    let server_nat = ServerNat::new(shared.user_hash);
    // The preferences as they change; a command that comes first applies them itself.
    let mut changes = shared.preferences.subscribe();
    let applied = changes.borrow_and_update().clone();
    let told = ticks_in.clone();
    let following = tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            if told.send(Tick::PreferencesChanged).is_err() {
                return;
            }
        }
    });
    let binding = shared.routes.binding();
    let preferences = shared.preferences.borrow().clone();
    // A scan at the start shares the files known from before at once, the others once hashed.
    let mut shared_files = SharedFiles::load(&dirs.config);
    shared_files.set_exclude(ShareExcludeFilter::parse(&applied.share_exclude).unwrap_or_default());
    let shares = SharesSide::new(ticks_in.clone(), preferences.hashing_disk_load, &dirs.config);
    let (links_in, links) = mpsc::unbounded_channel();
    let (peers_in, peers) = mpsc::unbounded_channel();
    let (disk_in, disk) = mpsc::unbounded_channel();
    let (reads_in, reads) = mpsc::unbounded_channel();
    let (kad_in, kad) = mpsc::unbounded_channel();
    let temp = preferences.temp_dir.clone().unwrap_or_else(|| dirs.temp.clone());
    let categories = categories_codec::load(&dirs.config.join(categories_codec::FILE_NAME)).unwrap_or_else(|e| {
        tracing::warn!("Cannot read the categories: {e}");
        Vec::new()
    });
    let categories_live = Arc::new(Mutex::new(categories.clone()));
    let watched_incoming = shared.preferences.subscribe();
    let dirs_incoming = dirs.clone();
    let categories_incoming = Arc::clone(&categories_live);
    let incoming = Box::new(move |file: &PartFile| {
        let category_id = file.category();
        if category_id != category::NONE
            && let Some(dir) = categories_incoming
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .find(|c| c.id == category_id)
                .and_then(|c| c.incoming.clone())
        {
            return dir;
        }
        watched_incoming.borrow().effective_incoming_dir(&dirs_incoming)
    });
    let watched = shared.preferences.subscribe();
    let min_free = Box::new(move || u64::from(watched.borrow().min_free_space_mib).saturating_mul(1024 * 1024));
    let deleted_links = dirs.config.join(DELETED_LINKS_FILE);
    let ip_filter = watch::Sender::new(Arc::new(filter::load_ip_filter(&dirs.config, &preferences)));
    let lan = shared.preferences.subscribe();
    let blocked = filter::ip_test(&ip_filter);
    servers.filter(move |ip| blocked(ip) || (lan.borrow().filter_lan_addresses && server_list::is_lan(ip)));
    // A profile that never had a server list starts from the shipped one; an emptied list stays empty.
    if new_profile && switches.default_lists {
        servers.add_all(default_lists::servers());
    }
    let mut random = StdRng::from_rng(&mut rand::rng());
    let cancelled_file = dirs.config.join(cancelled_files::FILE_NAME);
    let mut cancelled = CancelledFiles::load(&cancelled_file, &mut random).unwrap_or_else(|e| {
        tracing::warn!("Cannot read {}, starting with an empty cancelled list: {e}", cancelled_file.display());
        CancelledFiles::empty(cancelled_file)
    });
    if !preferences.remember_cancelled_files
        && let Err(e) = cancelled.clear()
    {
        tracing::warn!("Cannot clear {}: {e}", cancelled_files::FILE_NAME);
    }
    let hooks = download_manager::Hooks {
        blocked: Box::new(filter::ip_test(&ip_filter)),
        keep_link: Box::new(move |link| keep_link(&deleted_links, link)),
    };
    let mut downloads = DownloadManager::open_with(&temp, incoming, min_free, disk_in, Box::new(Instant::now), hooks)?;
    downloads.set_categories(categories.clone());
    let scheduler = Scheduler::load(dirs.config.join(schedule_codec::FILE_NAME));
    let finished = FinishedDownloads::load(&dirs.config);
    let spam_file = dirs.config.join(spam_filter::FILE_NAME);
    let spam = SpamFilter::load(&spam_file).unwrap_or_else(|e| {
        tracing::warn!("Cannot read {}: {e}", spam_file.display());
        SpamFilter::default()
    });
    let comments_file = dirs.config.join(file_comments::FILE_NAME);
    let comments = FileComments::load(&comments_file).unwrap_or_else(|e| {
        tracing::warn!("Cannot read {}, no file comments: {e}", comments_file.display());
        FileComments::empty(&comments_file)
    });
    let friends = Friends::load(&dirs.config);
    let identities = Identities::new(Identity::of(identities::load_or_create_key(&dirs.config)?));
    let credits = Credits::load(&dirs.config, credits::system_clock());
    let client_analyzer = ClientAnalyzer::load(&dirs.config, preferences.client_analyzer, unix_now());
    let wait_times = if preferences.save_upload_queue_wait_time {
        WaitTimes::load(&dirs.config, credits::system_clock())
    } else {
        WaitTimes::empty_at(&dirs.config, credits::system_clock())
    };
    let history = ClientHistory::load(&dirs.config, now_seconds());
    let totals = Totals::load(&dirs.config.join(totals::FILE_NAME));
    let our_ipv6 = if switches.ipv6 { public_ipv6::find(&shared.routes) } else { None };
    shared.set_our_ipv6(our_ipv6);
    // The guard's clock.
    let started = Instant::now();
    let guard_state = Arc::new(RwLock::new(GuardState { limits: guard_limits(&applied), ..GuardState::default() }));
    let seen_files = SeenFileIndex::load(&dirs.config.join(seen_file_index::FILE_NAME), unix_now());
    let fake_rules = FakeRules::load(&dirs.config.join(fake_file_detector::RULES_FILE_NAME));
    let mut network = Network {
        shared,
        servers,
        session: ServerSession::new(outcomes_in),
        pinger: ServerPinger::default(),
        pinging: None,
        saving: None,
        udp: None,
        guard: Arc::new(ConnectionGuard::new(
            {
                let filter = ip_filter.subscribe();
                move || filter.borrow().clone()
            },
            {
                let state = Arc::clone(&guard_state);
                move |ip| {
                    let guard = state.read().unwrap_or_else(PoisonError::into_inner);
                    guard.servers.contains(&ip) || guard.kad_awaited.contains(&ip)
                }
            },
            {
                let state = Arc::clone(&guard_state);
                move |address| {
                    let key = ipv6::network(address);
                    let guard = state.read().unwrap_or_else(PoisonError::into_inner);
                    guard.banned.get(&key).is_some_and(|until| Instant::now() < *until)
                }
            },
            {
                let state = Arc::clone(&guard_state);
                move || state.read().unwrap_or_else(PoisonError::into_inner).limits
            },
            move || started.elapsed(),
        )),
        guard_state,
        server_relay: None,
        datagrams: datagrams_in,
        accepting: None,
        following: Some(following),
        applied,
        scheduler,
        since_schedule_check: 0,
        ip_filter,
        ip_filter_check_at: started.checked_add(ip_filter_lists::FIRST_CHECK).unwrap_or(started),
        ip_filter_updating: false,
        ip_filter_tried: None,
        port_check: None,
        port_check_kad: None,
        binding,
        since_bind_check: 0,
        server_udp_keys,
        server_nat,
        introducers: Arc::default(),
        next_upkeep: Instant::now(),
        heartbeat: Heartbeat::default(),
        slots_recalled: false,
        next_slots_save: Instant::now(),
        ticks: ticks_in,
        random,
        callbacks: HashMap::new(),
        calling: HashSet::new(),
        our_ip: 0,
        categories,
        categories_live,
        totals,
        started,
        our_ipv6,
        addresses: AddressWatch::default(),
        reachability: ReachabilityWatch::new(preferences.reachability_watch),
        since_reachability_tick: 0,
        last_high_id_at: None,
        last_kad_firewalled: false,
        keep_awake: KeepAwake::for_this_system(),
        since_keep_awake: 0,
        searches: SearchManager::default().without_udp(),
        known_searches: HashSet::new(),
        spam,
        seen_files,
        fake_rules,
        sniff_cache: HashMap::new(),
        cancelled,
        comments: Arc::new(Mutex::new(comments)),
        friends,
        friend_slot: None,
        messaging: Messaging::default(),
        chats: HashMap::new(),
        shared_files,
        shares,
        publisher: FilePublisher::default(),
        downloads,
        finished,
        uploads: UploadManager::new(reads_in, credits, upload_settings(&preferences, None)),
        credits_saving: None,
        wait_times_saving: None,
        seen_saving: None,
        next_seen_save: instants::later(Instant::now(), SEEN_SAVE_INTERVAL),
        global: GlobalSources::default(),
        peers: HashMap::new(),
        probes: HashMap::new(),
        next_link: 1,
        identities,
        history,
        link_events: links_in,
        peer_events: peers_in,
        kad: KadSide::new(kad_in),
        ed3k: None,
        server_index_node: None,
        upnp: forwarding::Upnp::new(switches.upnp),
        gluetun: forwarding::Gluetun::default(),
        default_lists: switches.default_lists,
        automatic_connections: switches.automatic_connections,
        probe_ipv6: switches.ipv6,
    };
    network.shares.wire(&mut network.uploads);
    network.refresh_power_share();
    network.uploads.set_comments(network.comments_of());
    network.uploads.set_client_analyzer(client_analyzer);
    network.uploads.set_wait_times(wait_times);
    network.uploads.defer_credits_save();
    network.attach(listener, udp);
    // The network starts with the limits of the rule in force, which then acts once.
    network.refresh_schedule().await;
    let ours = network.shared.our_hello();
    network.downloads.set_download_limit(network.preferences().max_download_kibps, &ours);
    network.scan_shares();
    if network.automatic_connections {
        network.connect_at_start();
    }
    network.restart_gluetun();
    network.restart_forwarding();
    let queues = Queues { commands, outcomes, ticks, datagrams, links, peers, disk, reads, kad };
    Ok(tokio::spawn(async move {
        network.run(queues).await;
    }))
}

impl Network {
    async fn run(mut self, mut queues: Queues) {
        // Driven inside the loop with Skip so a slow turn never piles up backlogged ticks in an unbounded channel.
        let mut seconds = tokio::time::interval(SECOND);
        seconds.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut uploads = tokio::time::interval(upload_manager::TICK);
        uploads.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                command = queues.commands.recv() => match command {
                    Some(Command::Stop(done)) => {
                        self.stop().await;
                        self.unmap().await;
                        let _ = done.send(());
                        return;
                    }
                    Some(command) => self.command(command).await,
                    None => return,
                },
                Some(outcome) = queues.outcomes.recv() => self.outcome(outcome),
                Some(tick) = queues.ticks.recv() => self.tick(tick).await,
                _ = seconds.tick() => self.second_tick().await,
                _ = uploads.tick() => self.uploads_tick(),
                Some((from, packet)) = queues.datagrams.recv() => self.datagram(from, &packet),
                Some(event) = queues.links.recv() => self.link_event(event),
                Some(event) = queues.peers.recv() => self.peer_event(event),
                Some(done) = queues.disk.recv() => {
                    let ours = self.shared.our_hello();
                    self.downloads.disk_done(done, &ours);
                    self.after_downloads();
                }
                Some(incoming) = queues.kad.recv() => self.kad_incoming(incoming),
                Some(read) = queues.reads.recv() => {
                    let (files, downloads) = (&self.shared_files, &self.downloads);
                    self.uploads.block_read(read, &|hash: &[u8; 16]| uploadable(files, downloads, hash), Instant::now());
                }
            }
        }
    }

    async fn command(&mut self, command: Command) {
        // A command sent after a change of the preferences finds it applied.
        self.apply_preferences().await;
        match command {
            Command::Kad(answer) => {
                let _ = answer.send(self.kad_info());
            }
            Command::KadContacts(answer) => {
                let _ = answer.send(self.kad_contacts());
            }
            Command::KadSearches(answer) => {
                let _ = answer.send(self.kad_searches());
            }
            Command::KadNotes(file, answer) => {
                let _ = answer.send(self.kad_notes(&file));
            }
            Command::SearchKadNotes(file, answer) => {
                let _ = answer.send(self.search_kad_notes(file));
            }
            Command::ConnectKad(done) => {
                self.connect_kad();
                let _ = done.send(());
            }
            Command::DisconnectKad(done) => {
                self.disconnect_kad().await;
                let _ = done.send(());
            }
            Command::RecheckKad(answer) => {
                let _ = answer.send(self.recheck_kad());
            }
            Command::BootstrapKad(node, answer) => {
                let _ = answer.send(self.bootstrap_kad(node));
            }
            Command::AddKadContacts(contents, answer) => {
                let _ = answer.send(self.add_kad_contacts(&contents));
            }
            Command::AddKnownFiles(files, trees, answer) => {
                let _ = answer.send(self.add_known_files(&files, &trees));
            }
            Command::TempDir(answer) => {
                let _ = answer.send(self.downloads.temp_dir());
            }
            Command::AdoptDownload(met, data, category, answer) => {
                let ours = self.shared.our_hello();
                let adopted = self.downloads.adopt_download(&met, &data, category, &ours);
                if let Ok(info) = &adopted {
                    self.user_log(LogLevel::Info, format!("Downloading {}, taken from eMule", info.name));
                }
                self.after_downloads();
                let _ = answer.send(adopted);
            }
            Command::ImportServers(read, added) => {
                let count = self.servers.add_all(read);
                if count > 0 {
                    self.save_servers();
                }
                let _ = added.send(count);
            }
            Command::ConnectServer(address, done) => {
                let _ = done.send(self.connect(address));
            }
            Command::DisconnectServer(done) => {
                self.with_session(|session, ctx| session.disconnect(ctx));
                let _ = done.send(());
            }
            Command::Servers(answer) => {
                let infos = self.servers.all().iter().map(|server| self.info(server)).collect();
                let _ = answer.send(infos);
            }
            Command::AddServer(address, answer) => {
                let added = self.servers.add(self.by_hand(&address));
                if added {
                    self.save_servers();
                }
                let _ = answer.send(added);
            }
            Command::RemoveServer(address, answer) => {
                let statics = self.servers.is_static(&address);
                let removed = self.servers.remove(&address);
                if removed {
                    self.save_servers();
                }
                if statics {
                    self.save_statics();
                }
                let _ = answer.send(removed);
            }
            Command::SetServerPriority(address, priority, answer) => {
                let known = self.servers.set_priority(&address, priority);
                if known {
                    self.save_servers();
                    if self.servers.is_static(&address) {
                        self.save_statics();
                    }
                    if let Some(server) = self.servers.get(&address).cloned() {
                        self.publish(EngineEvent::ServerUpdated(self.info(&server)));
                    }
                }
                let _ = answer.send(known);
            }
            Command::SetStaticServer(address, wanted, done) => {
                let known = self.servers.get(&address).is_some();
                if known && self.servers.set_static(&address, wanted) {
                    self.save_statics();
                    if let Some(server) = self.servers.get(&address).cloned() {
                        self.publish(EngineEvent::ServerUpdated(self.info(&server)));
                    }
                }
                let _ = done.send(known);
            }
            Command::StartSearch(query, scope, answer) => {
                let Some(scope) = scope.or_else(|| self.automatic_scope()) else {
                    let _ = answer.send(self.start_search_on_ed3k(&query));
                    return;
                };
                let id = self.session.id();
                let session = &mut self.session;
                let mut effects = Vec::new();
                let mut kad = self.kad.searching();
                let kad = kad.as_mut().map(|searching| searching as &mut dyn KadSearches);
                let started = self.searches.start(&query, scope, id, kad, |packet| session.send(packet), &mut effects);
                if let Ok(search) = started {
                    self.known_searches.insert(search);
                    if let Ok(expression) = search_parser::parse(&query) {
                        self.search_on_ed3k(search, expression);
                    }
                }
                // The search is told first, so that its events find it.
                let _ = answer.send(started);
                self.search_effects(effects);
            }
            Command::MoreResults(search, answer) => {
                if !self.known_searches.contains(&search) {
                    let _ = answer.send(MoreAnswer::Unknown);
                    return;
                }
                let session = &mut self.session;
                let mut effects = Vec::new();
                let asked = self.searches.more(search, |packet| session.send(packet), &mut effects);
                let _ = answer.send(if asked { MoreAnswer::Asked } else { MoreAnswer::Refused });
                self.search_effects(effects);
            }
            Command::HasMoreResults(search, answer) => {
                let _ = answer.send(self.searches.has_more(search));
            }
            Command::StopSearch(search, answer) => {
                let mut effects = Vec::new();
                self.searches.stop(search, &mut effects);
                self.search_effects(effects);
                let _ = answer.send(());
            }
            Command::RateSpam(results, answer) => {
                let spam = Rater::of(&mut self.spam, &self.shared.preferences.borrow());
                let rated = results
                    .into_iter()
                    .map(|mut result| {
                        result.spam_rating = spam.rate(&result);
                        result
                    })
                    .collect();
                let _ = answer.send(rated);
            }
            Command::AssessSearchResults(results, since, answer) => {
                let assessed = results
                    .iter()
                    .map(|r| {
                        let seen_conflicting = self.seen_files.conflicting_names_count(&r.hash, &r.name);
                        let seen_before = self.seen_files.seen_before(&r.hash, since);
                        let input = AssessmentInput {
                            hash: r.hash,
                            name: &r.name,
                            size: r.size,
                            complete_sources: r.complete_sources,
                            has_aich: r.aich_hash.is_some(),
                            aich_variants: if r.aich_disputed { 2 } else { usize::from(r.aich_hash.is_some()) },
                            spam_rating: r.spam_rating,
                            media: &r.media,
                            alt_names: &r.names,
                            seen_conflicting_names: seen_conflicting,
                            container_verdict: ContainerVerdict::Unknown,
                            fake_ratings: self.fake_ratings(&r.hash),
                        };
                        (fake_file_detector::assess(&input, &self.fake_rules), seen_before)
                    })
                    .collect();
                let _ = answer.send(assessed);
            }
            Command::AssessDownloads(downloads, answer) => {
                let empty_media = crate::api::search_result::Media::default();
                let assessed = downloads
                    .iter()
                    .map(|d| {
                        let verdict = self.sniff_download_cached(d);
                        let told = self.downloads.told_by_sources(&d.hash);
                        let seen_conflicting = self.seen_files.conflicting_names_count(&d.hash, &d.name);
                        let input = AssessmentInput {
                            hash: d.hash,
                            name: &d.name,
                            size: d.size,
                            complete_sources: Some(told.complete_sources),
                            has_aich: told.has_aich,
                            aich_variants: told.aich_hashes,
                            // What a search tells of a result; the file itself tells its container.
                            spam_rating: 0,
                            media: &empty_media,
                            alt_names: &told.names,
                            seen_conflicting_names: seen_conflicting,
                            container_verdict: verdict,
                            fake_ratings: self.fake_ratings(&d.hash),
                        };
                        (fake_file_detector::assess(&input, &self.fake_rules), verdict)
                    })
                    .collect();
                let _ = answer.send(assessed);
            }
            Command::MarkSpam(results, is_spam, answer) => {
                for result in &results {
                    self.spam.mark(result, is_spam);
                }
                let spam_file = self.shared.dirs.config.join(spam_filter::FILE_NAME);
                if let Err(e) = self.spam.save(&spam_file) {
                    tracing::warn!("Cannot save {}: {e}", spam_file.display());
                }
                let _ = answer.send(self.spam.marks());
            }
            Command::SpamMarks(answer) => {
                let _ = answer.send(self.spam.marks());
            }
            Command::FileHistory(answer) => {
                let _ = answer
                    .send(FileHistory::with_cancelled(self.shared_files.known_hashes(), self.cancelled.snapshot()));
            }
            Command::SharedFiles(answer) => {
                let _ = answer.send(self.shared_file_infos());
            }
            Command::RenameSharedFile(hash, name, answer) => {
                let _ = answer.send(self.rename_shared_file(&hash, &name));
            }
            Command::SetUploadPriority(hash, priority, answer) => {
                let _ = answer.send(self.set_upload_priority(&hash, priority));
            }
            Command::SetPowerShare(hash, mode, answer) => {
                let _ = answer.send(self.set_power_share(&hash, mode));
            }
            Command::SharedDirectories(answer) => {
                let _ = answer.send(self.shared_directories());
            }
            Command::ShareDirectory(dir, subdirectories, answer) => {
                let _ = answer.send(self.share_directory(&dir, subdirectories));
            }
            Command::UnshareDirectory(dir, answer) => {
                let _ = answer.send(self.unshare_directory(&dir));
            }
            Command::SharedSingleFiles(answer) => {
                let _ = answer.send(self.shared_single_files());
            }
            Command::ShareFile(file, answer) => {
                let _ = answer.send(self.share_file(&file));
            }
            Command::UnshareFile(file, answer) => {
                let _ = answer.send(self.unshare_file(&file));
            }
            Command::ExcludeFile(file, answer) => {
                let _ = answer.send(self.exclude_file(&file));
            }
            Command::AddDownload(link, category, paused, answer) => {
                if let Some(shared) = self.shared_files.get(&link.hash) {
                    let name = shared.name.clone();
                    self.user_log(LogLevel::Warning, format!("Already shared: {name}"));
                    let _ = answer.send(Err(AddDownloadError::AlreadyShared(name)));
                } else {
                    let ours = self.shared.our_hello();
                    let fresh = self.downloads.download(&link.hash).is_none();
                    let added = self
                        .downloads
                        .add_in(&link, category, &self.settings(), &ours)
                        .map_err(|e| AddDownloadError::Failed(e.to_string()));
                    let paused = paused.unwrap_or_else(|| self.preferences().add_downloads_paused);
                    let added = match added {
                        Ok(info) if fresh && paused => {
                            self.downloads.pause(&info.hash, &ours);
                            Ok(self.downloads.download(&info.hash).unwrap_or(info))
                        }
                        other => other,
                    };
                    if let Ok(info) = &added {
                        self.user_log(LogLevel::Info, format!("Downloading {}", info.name));
                    }
                    self.after_downloads();
                    let _ = answer.send(added);
                }
            }
            Command::Ed3k(request) => self.ed3k_request(request),
            Command::Ed3kRuns(node) => self.ed3k_runs(node),
            Command::IpBlocks(answer) => {
                let _ = answer.send(self.ip_blocks_for_ed3k());
            }
            Command::Downloads(answer) => {
                let mut all = self.downloads.downloads();
                let active: HashSet<[u8; 16]> = all.iter().map(|d| d.hash).collect();
                let known_categories: HashSet<u32> = self.categories.iter().map(|c| c.id).collect();
                all.extend(self.finished.downloads().filter(|d| !active.contains(&d.hash)).cloned().map(|mut d| {
                    if d.category != category::NONE && !known_categories.contains(&d.category) {
                        d.category = category::NONE;
                    }
                    d
                }));
                let _ = answer.send(all);
            }
            Command::Sources(answer) => {
                let _ = answer.send(self.downloads.sources());
            }
            Command::Uploads(answer) => {
                let _ = answer.send(self.upload_infos());
            }
            Command::Bans(answer) => {
                let bans = self.uploads.bans(Instant::now());
                let _ = answer.send(
                    bans.into_iter()
                        .map(|ban| BanInfo { address: ban.address.to_string(), seconds_left: ban.left.as_secs() })
                        .collect(),
                );
            }
            Command::Unban(ip, answer) => {
                let lifted = self.uploads.unban(ip);
                if lifted {
                    self.user_log(LogLevel::Info, format!("Ban lifted on {ip}"));
                    self.sync_guard_bans();
                }
                let _ = answer.send(lifted);
            }
            Command::PauseDownload(hash, answer) => {
                let ours = self.shared.our_hello();
                let paused = self.downloads.pause(&hash, &ours);
                self.after_downloads();
                let _ = answer.send(self.downloads.download(&hash).filter(|_| paused));
            }
            Command::ResumeDownload(hash, answer) => {
                let ours = self.shared.our_hello();
                let resumed = self.downloads.resume(&hash, &ours);
                self.after_downloads();
                let _ = answer.send(self.downloads.download(&hash).filter(|_| resumed));
            }
            Command::CancelDownload(hash, answer) => {
                let ours = self.shared.our_hello();
                let before = self.downloads.download(&hash);
                let category = before.as_ref().map_or(category::NONE, |d| d.category);
                // Only a download that was running leaves a place for another.
                let running = before
                    .as_ref()
                    .is_some_and(|d| matches!(d.status, DownloadStatus::Downloading | DownloadStatus::NoSpace));
                let cancelled = self.downloads.cancel(&hash, &ours);
                if cancelled
                    && self.preferences().remember_cancelled_files
                    && let Err(e) = self.cancelled.add(&hash, &mut self.random)
                {
                    tracing::warn!("Cannot save {}: {e}", cancelled_files::FILE_NAME);
                }
                if cancelled && running {
                    self.start_next(category);
                }
                self.after_downloads();
                let _ = answer.send(cancelled);
            }
            Command::ClearCompleted(answer) => {
                let cleared = self.finished.clear();
                for hash in &cleared {
                    self.publish(EngineEvent::DownloadRemoved(*hash));
                }
                let _ = answer.send(cleared.len());
            }
            Command::ClearCompletedOne(hash, answer) => {
                let cleared = self.finished.remove(&hash);
                if cleared {
                    self.publish(EngineEvent::DownloadRemoved(hash));
                }
                let _ = answer.send(cleared);
            }
            Command::ChangeDownload(hash, change, answer) => {
                let changed = self.change_download(&hash, change);
                self.after_downloads();
                let _ = answer.send(changed);
            }
            Command::SwapSources(hash, here, answer) => {
                let ours = self.shared.our_hello();
                let moved = if here {
                    self.downloads.swap_sources_here(&hash, &ours)
                } else {
                    self.downloads.swap_sources_away(&hash, &ours)
                };
                self.after_downloads();
                let _ = answer.send(moved);
            }
            Command::DownloadData(hash, answer) => {
                let _ = answer.send(self.downloads.data_file(&hash));
            }
            Command::PreviewTarget(hash, shared, answer) => {
                let target = if shared {
                    self.shared_files.get(&hash).map(|file| PreviewTarget {
                        path: file.path.clone(),
                        name: file.name.clone(),
                        size: file.size,
                        complete: true,
                    })
                } else {
                    self.downloads.preview_target(&hash).or_else(|| {
                        self.shared_files.get(&hash).map(|file| PreviewTarget {
                            path: file.path.clone(),
                            name: file.name.clone(),
                            size: file.size,
                            complete: true,
                        })
                    })
                };
                let _ = answer.send(target);
            }
            Command::SeekDownload(hash, start, end, answer) => {
                let boost = self.preferences().download_seeking;
                let ready = self.downloads.request_seek(&hash, start, end, boost, Instant::now()).or_else(|| {
                    self.shared_files.get(&hash).map(|file| file.size.min(end.saturating_add(1)).saturating_sub(start))
                });
                let _ = answer.send(ready);
            }
            Command::ImportPartsTargets(answer) => {
                let _ = answer.send(self.downloads.import_parts_targets());
            }
            Command::SupplyHashSet(hash, hashes, answer) => {
                let _ = answer.send(self.downloads.supply_hash_set(&hash, hashes));
            }
            Command::ImportPart(hash, part, data, answer) => {
                let _ = answer.send(self.downloads.import_verified_part(&hash, part, &data));
            }
            Command::PeerComments(hash, answer) => {
                let _ = answer.send(self.downloads.comments(&hash));
            }
            Command::SavedSearches(answer) => {
                let file = self.shared.dirs.config.join(stored_searches::FILE_NAME);
                let _ = answer.send(stored_searches::load(&file).unwrap_or_else(|e| {
                    tracing::warn!("Cannot read the searches left open: {e}");
                    Vec::new()
                }));
            }
            Command::SaveSearches(searches, answer) => {
                let file = self.shared.dirs.config.join(stored_searches::FILE_NAME);
                let _ = answer.send(
                    stored_searches::save(&file, &searches).map_err(|e| format!("Cannot keep the searches: {e}")),
                );
            }
            Command::Categories(answer) => {
                let _ = answer.send(self.categories.clone());
            }
            Command::SetCategories(categories, answer) => {
                let _ = answer.send(self.set_categories(categories));
            }
            Command::Schedule(answer) => {
                let _ = answer.send(self.scheduler.schedule().clone());
            }
            Command::ActiveRule(answer) => {
                let _ = answer.send(self.scheduler.active().cloned());
            }
            Command::Effective(answer) => {
                let _ = answer.send(self.applied.clone());
            }
            Command::Friends(answer) => {
                let _ = answer.send(self.friends.all());
            }
            Command::AddFriend(friend, answer) => {
                let _ = answer.send(self.friends.add(&friend).map_err(|e| format!("Cannot save the friends: {e}")));
            }
            Command::RemoveFriend(user_hash, answer) => {
                if self.friend_slot == Some(user_hash) {
                    self.friend_slot = None;
                    let preferences = self.preferences();
                    self.uploads.set_settings(upload_settings(&preferences, self.friend_slot));
                }
                let removed = self.friends.remove(&user_hash);
                let _ = answer.send(removed.map_err(|e| format!("Cannot save the friends: {e}")));
            }
            Command::FriendSlot(answer) => {
                let _ = answer.send(self.friend_slot);
            }
            Command::SetFriendSlot(friend, answer) => {
                let given = friend.is_none_or(|friend| self.friends.contains(&friend));
                if given {
                    self.friend_slot = friend;
                    let preferences = self.preferences();
                    self.uploads.set_settings(upload_settings(&preferences, self.friend_slot));
                }
                let _ = answer.send(given);
            }
            Command::FileComment(file, answer) => {
                let _ = answer.send(self.comments_of()(&file));
            }
            Command::SetFileComment(file, comment, answer) => {
                let kept = self.comments.lock().unwrap_or_else(PoisonError::into_inner).set(&file, comment);
                let _ = answer.send(kept.map_err(|e| format!("Cannot save the comments: {e}")));
            }
            Command::SetSchedule(schedule, answer) => {
                let _ = answer.send(self.set_schedule(schedule).await);
            }
            Command::TestPorts(answer) => {
                let _ = answer.send(self.test_ports());
            }
            Command::PortTest(answer) => {
                let _ = answer.send(self.port_test());
            }
            Command::SetIpFilter(ranges, answer) => {
                let _ = answer.send(self.set_ip_filter(&ranges));
            }
            Command::Status(answer) => {
                let _ = answer.send(Box::new(self.status()));
            }
            Command::Describe(answer) => {
                let _ = answer.send(format!(
                    "downloads:\n{}uploads: {}",
                    self.downloads.describe(),
                    self.uploads.describe()
                ));
            }
            Command::SendMessage(to, text, answer) => {
                self.send_message(to, &text);
                let _ = answer.send(());
            }
            Command::Hello(address, answer) => {
                let events = self.peer_events.clone();
                let routes = self.shared.routes.clone();
                tokio::spawn(async move {
                    let mut random = StdRng::from_rng(&mut rand::rng());
                    let connection = tcp_connector::connect_to_client(
                        address,
                        None,
                        peer_greetings::HELLO_TIMEOUT,
                        &routes,
                        &mut random,
                    )
                    .await;
                    let _ = events.send(PeerEvent::Probed(Box::new(connection), answer));
                });
            }
            Command::KnownClients(answer) => {
                let _ = answer.send(self.known_clients());
            }
            Command::Stop(_) => {}
        }
    }

    fn known_clients(&mut self) -> Vec<KnownClient> {
        let now_unix = unix_now();
        let credits = self.uploads.credits();
        self.history
            .clients(now_seconds())
            .into_iter()
            .map(|entry| {
                let credit = credits.get(&entry.user_hash);
                let summary = self.uploads.behaviour(&entry.user_hash, now_unix);
                KnownClient {
                    user_hash: entry.user_hash,
                    nick: entry.nick,
                    software: entry.software,
                    first_seen: entry.first_seen,
                    last_seen: entry.last_seen,
                    country: entry.country,
                    uploaded: credit.map_or(0, |credit| credit.uploaded),
                    downloaded: credit.map_or(0, |credit| credit.downloaded),
                    analyzer_score_milli: summary.as_ref().map(|s| s.score_milli),
                    analyzer_reasons: summary
                        .map(|s| s.reasons.into_iter().map(|r| r.code().to_owned()).collect())
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    /// Connects to the server at `address` (added to the list if new), or to any.
    fn connect(&mut self, address: Option<Address>) -> Result<(), ConnectError> {
        let Some(address) = address else {
            if self.servers.connectable().is_empty() {
                return Err(ConnectError::NoServer);
            }
            self.with_session(|session, ctx| session.connect(None, ctx));
            return Ok(());
        };
        if address.ip != 0 && self.is_filtered_lan(address.ip) {
            return Err(ConnectError::Refused(format!("LAN addresses are filtered: {address}")));
        }
        if address.ip != 0 && self.blocks(address.ip) {
            return Err(ConnectError::Refused(format!("The IP filter blocks {address}")));
        }
        let server = self.servers.get(&address).cloned().unwrap_or_else(|| self.by_hand(&address));
        if self.servers.add(server.clone()) {
            self.save_servers();
        }
        self.with_session(|session, ctx| session.connect(Some(server), ctx));
        Ok(())
    }

    fn outcome(&mut self, outcome: Outcome) {
        self.with_session(|session, ctx| session.handle(outcome, ctx));
    }

    // Lends the session what it works with, then acts on what it tells.
    fn with_session(&mut self, work: impl FnOnce(&mut ServerSession, &mut Context<'_>)) {
        let preferences = self.preferences();
        let traversal_port = self.traversal_port();
        let mut notices = Vec::new();
        let mut ctx = Context {
            servers: &mut self.servers,
            preferences: &preferences,
            routes: &self.shared.routes,
            user_hash: self.shared.user_hash,
            listen_port: self.shared.listen_port(),
            traversal_port,
            keep_connected: self.automatic_connections && preferences.reconnect,
            notices: &mut notices,
        };
        work(&mut self.session, &mut ctx);
        for notice in notices {
            self.notice(notice, &preferences);
        }
    }

    fn notice(&mut self, notice: Notice, preferences: &Preferences) {
        match notice {
            Notice::Connecting(server) => {
                self.guard_state.write().unwrap_or_else(PoisonError::into_inner).servers.insert(server.ip);
                let info = self.info(&server);
                self.user_log(LogLevel::Info, format!("Connecting to {}", describe(&info)));
                self.publish(EngineEvent::ServerConnecting(info));
            }
            Notice::Connected { server, id, obfuscated } => {
                self.our_ip = id.reported_ip;
                self.set_context(ServerContext { client_id: id.client_id, ip: server.ip, port: server.port });
                self.introducer_changed();
                let info = self.info(&server);
                self.user_log(
                    LogLevel::Success,
                    format!(
                        "Connected to {} with {}{}",
                        describe(&info),
                        id_text(&id),
                        if obfuscated { ", obfuscated" } else { "" }
                    ),
                );
                self.publish(EngineEvent::ServerConnected {
                    server: info,
                    client_id: id.client_id,
                    low_id: id.is_low_id(),
                    obfuscated,
                });
                self.port_check_logged_in(!id.is_low_id());
                if !id.is_low_id() {
                    self.last_high_id_at = Some(Instant::now());
                }
                self.save_servers();
                self.start_pinging();
                self.publisher.connected(Instant::now());
                self.downloads.server_connected();
                self.global.start();
                self.remove_dead(self.servers.dead(preferences.dead_server_retries));
                if preferences.add_servers_from_server {
                    self.session.send(server_messages::get_server_list());
                }
            }
            Notice::IdChanged { server, id } => {
                self.set_context(ServerContext { client_id: id.client_id, ip: server.ip, port: server.port });
                self.introducer_changed();
                if !id.is_low_id() {
                    self.last_high_id_at = Some(Instant::now());
                }
                self.user_log(LogLevel::Info, format!("The server gave us a new id: {}", id_text(&id)));
            }
            Notice::LoggingInAgain(server) => {
                self.guard_state.write().unwrap_or_else(PoisonError::into_inner).servers.insert(server.ip);
                self.user_log(
                    LogLevel::Info,
                    format!("Logging in to {} again, to have our port tested", describe(&self.info(&server))),
                );
            }
            Notice::LoggedInAgain { server, id } => {
                self.our_ip = id.reported_ip;
                self.set_context(ServerContext { client_id: id.client_id, ip: server.ip, port: server.port });
                self.introducer_changed();
                self.port_check_logged_in(!id.is_low_id());
                if !id.is_low_id() {
                    self.last_high_id_at = Some(Instant::now());
                }
                self.user_log(LogLevel::Info, format!("The new login gave us {}", id_text(&id)));
                // The new session knows nothing of what we asked and offered in the one before.
                let mut effects = Vec::new();
                self.searches.server_lost(&mut effects);
                self.search_effects(effects);
                self.publisher.connected(Instant::now());
                self.downloads.server_connected();
            }
            Notice::NotLoggedInAgain { server, reason } => {
                let server = describe(&self.info(&server));
                self.user_log(
                    LogLevel::Info,
                    format!("{server} did not take the new login ({reason}): staying as we are"),
                );
            }
            Notice::Disconnected { server, reason } => {
                self.server_index_node = None;
                self.set_context(ServerContext::default());
                self.introducer_changed();
                self.stop_pinging();
                self.publisher.disconnected();
                self.global.stop(Instant::now());
                let mut effects = Vec::new();
                self.searches.server_lost(&mut effects);
                self.search_effects(effects);
                let info = server.as_ref().map(|server| self.info(server));
                let from = info
                    .as_ref()
                    .map_or_else(|| "Not connected".to_owned(), |i| format!("Disconnected from {}", describe(i)));
                self.user_log(LogLevel::Info, format!("{from}: {reason}"));
                self.publish(EngineEvent::ServerDisconnected { server: info, reason });
            }
            Notice::AttemptFailed { server, reason } => {
                let info = self.info(&server);
                self.user_log(LogLevel::Info, format!("Cannot connect to {}: {reason}", describe(&info)));
            }
            Notice::Retrying(wait) => {
                self.user_log(
                    LogLevel::Info,
                    format!("No server accepted the connection: trying again in {} s", wait.as_secs()),
                );
            }
            Notice::Message { server, line } => {
                let info = self.info(&server);
                // Warnings and errors go to the user's log too; the rest belongs to the server's information.
                if line.starts_with("ERROR") {
                    self.user_log(LogLevel::Error, line.clone());
                } else if line.starts_with("WARNING") {
                    self.user_log(LogLevel::Warning, line.clone());
                } else {
                    tracing::info!("{}: {line}", describe(&info));
                }
                self.publish(EngineEvent::ServerMessage { server: info, text: line });
            }
            Notice::Updated(server) => self.server_updated(&server),
            Notice::IndexNode(link) => self.server_index_node = link,
            Notice::CallbackRequested(request) => self.callback_requested(&request, preferences),
            Notice::ServerNatConfig(_)
            | Notice::LowIdHolePunchInfo(_)
            | Notice::LowIdHolePunchFail(_)
            | Notice::NatCallbackRequested(_)
            | Notice::NatWake(_) => self.server_introduces(&notice),
            Notice::ServerList { server, servers } => {
                if preferences.add_servers_from_server {
                    self.servers_learnt(&servers, &server_list::address_of(&server).to_string());
                }
            }
            // Searches and downloads come with their own ports.
            Notice::SearchResults { results, .. } => {
                let connected = self.session.server().map(server_list::address_of);
                let mut effects = Vec::new();
                let mut spam = Rater::of(&mut self.spam, &self.shared.preferences.borrow());
                let counted = self.searches.server_results(
                    &results.files,
                    results.more,
                    &self.servers,
                    connected,
                    &mut spam,
                    &mut effects,
                );
                if let Some(LookedUp { file, sources, complete }) = counted {
                    self.server_counted(file, complete, sources);
                }
                self.search_effects(effects);
            }
            Notice::FoundSources(found) => {
                let ours = self.shared.our_hello();
                let id = self.session.id().map_or(0, |id| id.client_id);
                self.downloads.found_sources(&found, &self.settings(), id, &ours);
                self.after_downloads();
            }
        }
    }

    fn uploads_tick(&mut self) {
        let preferences = self.preferences();
        let settings = upload_settings(&preferences, self.friend_slot);
        let (files, downloads) = (&self.shared_files, &self.downloads);
        self.uploads.tick(settings, &|hash: &[u8; 16]| uploadable(files, downloads, hash), Instant::now());
        self.count_ed3k();
        self.after_uploads();
        let ours = self.shared.our_hello();
        self.downloads.refill(preferences.max_download_kibps, &ours);
        self.after_downloads();
    }

    async fn second_tick(&mut self) {
        self.publish_files();
        self.server_nat_second();
        self.second();
        self.kad_second();
        self.upkeep();
        self.follow_upload_slots(Instant::now());
        match self.heartbeat.beat(Instant::now(), SystemTime::now()) {
            Beat::Steady => {}
            Beat::Stalled(gap) => tracing::warn!("The engine was held up for {} s", gap.as_secs()),
            Beat::Slept(gap) => {
                tracing::info!("The computer stood still for {} s", gap.as_secs());
                self.kad.network_changed();
            }
        }
        self.ed3k_second();
        self.since_bind_check = self.since_bind_check.saturating_add(1);
        if self.since_bind_check >= BIND_CHECK_SECONDS {
            self.since_bind_check = 0;
            self.check_binding().await;
        }
        self.since_keep_awake = self.since_keep_awake.saturating_add(1);
        if self.since_keep_awake >= KEEP_AWAKE_SECONDS {
            self.since_keep_awake = 0;
            self.keep_computer_awake();
        }
        self.since_schedule_check = self.since_schedule_check.saturating_add(1);
        if self.since_schedule_check >= scheduler::CHECK_SECONDS {
            self.since_schedule_check = 0;
            self.refresh_schedule().await;
        }
        self.tick_port_check();
        self.since_reachability_tick = self.since_reachability_tick.saturating_add(1);
        if self.since_reachability_tick >= reachability_watch::TICK_INTERVAL_SECONDS {
            self.since_reachability_tick = 0;
            self.tick_reachability();
        }
        self.check_ip_filter_lists();
        self.shares_second();
    }

    async fn tick(&mut self, tick: Tick) {
        match tick {
            Tick::Ping => {
                let retries = self.preferences().dead_server_retries;
                let effects = self.pinger.ping_next(&mut self.servers, retries, &mut self.random);
                self.effects(effects);
            }
            Tick::Save => {
                self.saving = None;
                self.save_servers();
            }
            Tick::ProbeOver(link) => self.settle_probe(link),
            Tick::PreferencesChanged => self.refresh_schedule().await,
            Tick::Forwarded(run, outcome, router, line) => self.forwarded(run, outcome, router, line),
            Tick::Gluetun(run, update) => self.gluetun_updated(run, update),
            Tick::KadUdpCheckEnded(ip, asked) => self.kad_udp_check_ended(ip, asked),
            Tick::KadStart => self.kad_start_again(),
            Tick::Ed3kPortChanged => self.restart_forwarding(),
            Tick::Ed3kLeftPort => self.ed3k_left_port(),
            Tick::ServerUdpMoved(udp) => {
                self.attach_udp(udp);
                if self.kad.wanted {
                    self.start_kad();
                }
            }
            Tick::IpFilterFetched(ranges) => self.ip_filter_fetched(ranges),
            Tick::Search(timer) => {
                let connected = self.session.server().map(server_list::address_of);
                let mut effects = Vec::new();
                self.searches.timer(timer, &self.servers, connected, &mut effects);
                self.search_effects(effects);
            }
            Tick::Hashing(found) => self.shares_hashing(found),
            Tick::Hashed(found, hashes, after) => self.shares_hashed(found, hashes, after),
            Tick::SharesSaved => self.finish_shares_save().await,
            Tick::CreditsSaved { failed } => {
                self.credits_saving = None;
                if failed {
                    self.uploads.restore_credits_dirty();
                }
            }
            Tick::WaitTimesSaved { failed } => {
                self.wait_times_saving = None;
                if failed {
                    self.uploads.restore_wait_times_dirty();
                }
            }
            Tick::SeenFilesNotSaved => self.seen_files.not_saved(),
            Tick::KadSaved => self.kad_saved(),
            Tick::ContentsRead(hash, contents) => self.contents_read(hash, contents),
            Tick::Listed(listing) => self.shares_listed(listing),
            Tick::SharesChanged => self.shares_watched(),
            Tick::Met(target, opened) => self.with_server_nat(|nat, _| nat.met(target, opened)),
            Tick::Greet(link) => self.greet_through_routers(link),
        }
    }

    fn datagram(&mut self, from: SocketAddr, packet: &Packet) {
        if packet.opcode() == server_udp::GLOBFOUNDSOURCES {
            let ours = self.shared.our_hello();
            let id = self.session.id().map_or(0, |id| id.client_id);
            for found in self.global.received(from, packet) {
                self.downloads.found_sources(&found, &self.settings(), id, &ours);
            }
            self.after_downloads();
            return;
        }
        if packet.opcode() == server_udp::GLOBSEARCHRES {
            let SocketAddr::V4(from) = from else {
                return;
            };
            match server_datagrams::decode_search_results(packet) {
                Ok(files) => {
                    let mut effects = Vec::new();
                    let mut spam = Rater::of(&mut self.spam, &self.shared.preferences.borrow());
                    self.searches.datagram_results(u32::from(*from.ip()), &files, &mut spam, &mut effects);
                    self.search_effects(effects);
                }
                Err(e) => tracing::debug!("Malformed search answer from {from}: {e}"),
            }
            return;
        }
        let effects = self.pinger.received(from, packet, &mut self.servers, self.our_ip, &mut self.random);
        self.effects(effects);
    }

    fn effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Send(target, packet) => self.send_datagram(target, &packet),
                Effect::Updated(server) => self.server_updated(&server),
                Effect::Dead(server) => self.remove_dead(vec![server_list::address_of(&server)]),
            }
        }
    }

    fn send_datagram(&self, target: SocketAddr, packet: &Packet) {
        let Some(udp) = &self.udp else {
            return;
        };
        if let Err(e) = udp.send(target, packet) {
            tracing::debug!("Cannot send a datagram to {target}: {e}");
        }
    }

    fn send_routed(&mut self, route: &ServerRoute, packet: &Packet) {
        let Some(udp) = &self.udp else {
            return;
        };
        if let Err(e) = udp.send_routed(route, packet, &mut self.random) {
            tracing::debug!("Cannot send a datagram to {}: {e}", route.target);
        }
    }

    // Puts the sockets opened for the binding to work: clients are accepted, and the server socket decodes the answers
    // of the servers asked obfuscated and goes on the route of the proxy before anything is sent through it.
    fn attach(&mut self, listener: Option<TcpListener>, udp: Option<UdpSocket>) {
        let port =
            listener.as_ref().and_then(|listener| listener.local_addr().ok()).map_or(0, |address| address.port());
        self.shared.listen_port.store(port, std::sync::atomic::Ordering::Relaxed);
        self.accepting = listener.map(|listener| {
            tokio::spawn(accept(
                listener,
                self.peer_events.clone(),
                Arc::clone(&self.shared),
                Arc::clone(&self.guard),
                Arc::clone(&self.guard_state),
            ))
        });
        self.attach_udp(udp);
    }

    fn attach_udp(&mut self, udp: Option<UdpSocket>) {
        if let Some(relay) = self.server_relay.take() {
            relay.close();
        }
        let udp = udp.map(|socket| ServerUdp::start(socket, self.datagrams.clone()));
        if let Some(udp) = &udp {
            let keys = Arc::clone(&self.server_udp_keys);
            udp.decode_with(move |from| key_of(&keys, from));
            let local = match self.binding {
                Binding::Bound(address) => Some(address),
                Binding::Any | Binding::Missing(_) => None,
            };
            self.server_relay =
                Some(RelayKeeper::start("Server UDP", udp.router(), self.shared.routes.proxy(), local, {
                    let shared = Arc::clone(&self.shared);
                    move |level, text| match level {
                        Level::Info => shared.user_log(LogLevel::Info, text.to_owned()),
                        Level::Warning => shared.user_log(LogLevel::Warning, text.to_owned()),
                    }
                }));
        }
        self.searches.set_udp(udp.is_some());
        self.udp = udp;
    }

    fn close_sockets(&mut self) -> (Option<JoinHandle<()>>, Option<ServerUdp>) {
        if let Some(relay) = self.server_relay.take() {
            relay.close();
        }
        self.searches.set_udp(false);
        self.shared.listen_port.store(0, std::sync::atomic::Ordering::Relaxed);
        let accepting = self.accepting.take();
        if let Some(accepting) = &accepting {
            accepting.abort();
        }
        (accepting, self.udp.take())
    }

    // The interface may go (a VPN that drops), come back, or come back with another address.
    // What follows a change of the preferences, once for each change.
    async fn apply_preferences(&mut self) {
        let now = self.scheduler.effective(&self.shared.preferences.borrow());
        if now == self.applied {
            return;
        }
        let was = std::mem::replace(&mut self.applied, now);
        // Bind interface change takes effect immediately.
        let mut rebound = false;
        if was.bind_interface != self.applied.bind_interface {
            let binding = self.shared.routes.binding();
            if binding != self.binding {
                self.rebind(binding).await;
                rebound = true;
            }
        }
        // TCP port change moves the listener, reconnects the server and refreshes UPnP.
        let tcp_changed = was.tcp_port != self.applied.tcp_port;
        if tcp_changed && !rebound && !matches!(self.binding, Binding::Missing(_)) {
            self.relisten().await;
        }
        // TCP reads the proxy at each connection; both UDP sockets keep an association with it.
        if was.proxy != self.applied.proxy {
            if let Some(relay) = &self.server_relay {
                relay.follow(self.applied.proxy.clone());
            }
            self.kad_follow_proxy(self.applied.proxy.clone());
            self.watch_address();
        }
        self.kad_preferences(was.kad_enabled, was.udp_port, was.tcp_port).await;
        self.ip_filter_preferences(&was);
        if was.gluetun_enabled != self.applied.gluetun_enabled
            || was.gluetun_url != self.applied.gluetun_url
            || was.gluetun_api_key != self.applied.gluetun_api_key
        {
            self.restart_gluetun();
        }
        if was.upnp != self.applied.upnp || tcp_changed || was.udp_port != self.applied.udp_port {
            self.restart_forwarding();
        }
        if was.max_download_kibps != self.applied.max_download_kibps {
            let ours = self.shared.our_hello();
            self.downloads.set_download_limit(self.applied.max_download_kibps, &ours);
            self.after_downloads();
        }
        self.uploads.set_settings(upload_settings(&self.applied, self.friend_slot));
        self.uploads.set_client_analyzer_enabled(self.applied.client_analyzer);
        self.after_uploads();
        if was.max_connections != self.applied.max_connections
            || was.new_connections_per_five_seconds != self.applied.new_connections_per_five_seconds
        {
            self.guard_state.write().unwrap_or_else(PoisonError::into_inner).limits = guard_limits(&self.applied);
        }
        if was.max_served_buddies != self.applied.max_served_buddies
            || was.upload_capacity_kibps != self.applied.upload_capacity_kibps
            || was.max_connections != self.applied.max_connections
        {
            self.sync_buddy_limit();
        }
        if was.ed2k_enabled && !self.applied.ed2k_enabled {
            self.with_session(|session, ctx| session.disconnect(ctx));
        }
        if was.remember_cancelled_files
            && !self.applied.remember_cancelled_files
            && let Err(e) = self.cancelled.clear()
        {
            tracing::warn!("Cannot clear {}: {e}", cancelled_files::FILE_NAME);
        }
        if was.prevent_sleep != self.applied.prevent_sleep {
            self.keep_computer_awake();
        }
        if was.share_exclude != self.applied.share_exclude {
            let patterns = self.applied.share_exclude.clone();
            self.share_exclude_changed(&patterns);
        }
        if was.hashing_disk_load != self.applied.hashing_disk_load {
            self.shares.set_hashing_disk_load(self.applied.hashing_disk_load);
        }
        if was.reachability_watch != self.applied.reachability_watch {
            self.reachability.set_enabled(self.applied.reachability_watch);
        }
        if was.power_share != self.applied.power_share
            || was.power_share_slot_percent != self.applied.power_share_slot_percent
            || was.power_share_stop_copies != self.applied.power_share_stop_copies
            || was.power_share_keywords != self.applied.power_share_keywords
        {
            self.refresh_power_share();
        }
    }

    // Moves the TCP listener to the new port, then reconnects the server so it sees the new port.
    async fn relisten(&mut self) {
        if let Some(accepting) = self.accepting.take() {
            accepting.abort();
            let _ = accepting.await;
        }
        self.shared.listen_port.store(0, std::sync::atomic::Ordering::Relaxed);
        let local = match self.binding {
            Binding::Bound(address) => Some(address),
            Binding::Any => None,
            Binding::Missing(_) => return,
        };
        let port = self.applied.tcp_port;
        match tcp_connector::listen(local, port).await {
            Ok(listener) => {
                let bound = listener.local_addr().ok().map_or(port, |address| address.port());
                self.shared.listen_port.store(bound, std::sync::atomic::Ordering::Relaxed);
                self.accepting = Some(tokio::spawn(accept(
                    listener,
                    self.peer_events.clone(),
                    Arc::clone(&self.shared),
                    Arc::clone(&self.guard),
                    Arc::clone(&self.guard_state),
                )));
                self.user_log(LogLevel::Info, format!("Listening on TCP port {bound}"));
            }
            Err(e) => {
                self.user_log(LogLevel::Warning, format!("Cannot listen on TCP port {port}: {e}"));
            }
        }
        if let Some(server) = self.session.server().cloned() {
            self.with_session(|session, ctx| session.connect(Some(server), ctx));
        }
    }

    fn keep_computer_awake(&mut self) {
        let transferring = self.downloads.rate() > 0 || self.uploads.rate(Instant::now()) > 0;
        self.keep_awake.update(self.applied.prevent_sleep, transferring, Instant::now());
    }

    // The "connect at start" preference: Kad and any known eD2K server, for the networks that are on.
    fn connect_at_start(&mut self) {
        let preferences = self.preferences();
        if !preferences.auto_connect {
            return;
        }
        if preferences.kad_enabled {
            self.kad.wanted = true;
            self.start_kad();
        }
        self.connect_server_at_start();
    }

    // Connects to any known server when eD2K and autoconnect are on and the interface is up.
    fn connect_server_at_start(&mut self) {
        let preferences = self.preferences();
        if !matches!(self.binding, Binding::Missing(_))
            && preferences.ed2k_enabled
            && preferences.auto_connect
            && !self.servers.connectable().is_empty()
        {
            self.with_session(|session, ctx| session.connect(None, ctx));
        }
    }

    // Puts the rule that holds now in force, and applies the preferences it gives.
    async fn refresh_schedule(&mut self) {
        let change = self.scheduler.refresh(scheduler::local_now());
        self.schedule_changed(change).await;
    }

    async fn set_schedule(&mut self, schedule: Schedule) -> Result<Schedule, String> {
        let rules = schedule.rules.into_iter().map(Rule::validated).collect::<Result<Vec<_>, _>>()?;
        let change = self
            .scheduler
            .update(Schedule { rules }, scheduler::local_now())
            .map_err(|e| format!("Cannot save the schedule: {e}"))?;
        self.schedule_changed(change).await;
        Ok(self.scheduler.schedule().clone())
    }

    // A rule acts when it begins.
    async fn schedule_changed(&mut self, change: Option<Change>) {
        match change {
            Some(Change::Began(rule)) => {
                self.schedule_categories(rule.stop_category, rule.resume_category);
                self.user_log(LogLevel::Info, format!("Scheduler: \"{}\" applies now", rule.name));
            }
            Some(Change::Ended) => self.user_log(LogLevel::Info, "Scheduler: the preferences apply again".to_owned()),
            None => {}
        }
        self.apply_preferences().await;
    }

    // Stops the downloads of one category, and resumes the paused or stopped ones of another.
    fn schedule_categories(&mut self, stop: Option<u32>, resume: Option<u32>) {
        let ours = self.shared.our_hello();
        for download in self.downloads.downloads() {
            if stop == Some(download.category) {
                self.downloads.stop_by_schedule(&download.hash, &ours);
            } else if resume == Some(download.category)
                && matches!(download.status, DownloadStatus::Paused | DownloadStatus::Stopped)
            {
                self.downloads.resume(&download.hash, &ours);
            }
        }
        self.after_downloads();
        if let Some(category) = stop {
            self.user_log(LogLevel::Info, format!("Scheduler: downloads of category {category} stopped"));
        }
        if let Some(category) = resume {
            self.user_log(LogLevel::Info, format!("Scheduler: downloads of category {category} resumed"));
        }
    }

    async fn check_binding(&mut self) {
        self.watch_address();
        let now = self.shared.routes.binding();
        if now != self.binding {
            self.rebind(now).await;
        }
    }

    // When we move, the server or Kad sees the new address first; the other one has to look again.
    fn watch_address(&mut self) {
        let ipv6 = if self.probe_ipv6 { public_ipv6::find(&self.shared.routes) } else { None };
        if ipv6 != self.our_ipv6 {
            let moved = self.our_ipv6.is_some() && ipv6.is_some();
            self.our_ipv6 = ipv6;
            self.shared.set_our_ipv6(ipv6);
            match ipv6 {
                Some(ip) => self.user_log(LogLevel::Info, format!("Clients may reach us at the IPv6 address {ip}")),
                None => self.user_log(LogLevel::Info, "No IPv6 address to be reached at any more".to_owned()),
            }
            if moved && let Some(ip) = ipv6 {
                self.tell_ipv6(&ip);
            }
        }
        let kad_ip = self.kad.public_ip();
        let server_ip = self.address_seen_by_server();
        let old = self.addresses.agreed();
        match self.addresses.seen(server_ip, kad_ip) {
            Reaction::RecheckKad => {
                self.user_log(
                    LogLevel::Info,
                    format!(
                        "Our public address changed from {} to {}: Kad checks its firewall again",
                        Ipv4Addr::from(old),
                        Ipv4Addr::from(server_ip)
                    ),
                );
                self.kad.network_changed();
                self.kad_recheck_firewall();
                self.reachability.reset();
            }
            Reaction::ReconnectServer => {
                self.user_log(
                    LogLevel::Info,
                    format!(
                        "Our public address changed from {} to {}: connecting to the server again",
                        Ipv4Addr::from(old),
                        Ipv4Addr::from(kad_ip)
                    ),
                );
                self.reachability.reset();
                if let Some(server) = self.session.server().cloned() {
                    self.with_session(|session, ctx| session.connect(Some(server), ctx));
                }
            }
            Reaction::None => {}
        }
    }

    // The clients connected now that reach others over IPv6 hear our new address, so that they keep reaching us.
    fn tell_ipv6(&self, ours: &Ipv6Addr) {
        let told = client_messages::ipv6_changed(ours);
        for peer in self.peers.values() {
            if peer.hello.as_ref().and_then(Hello::ipv6).is_some() {
                peer.handle.send(told.clone());
            }
        }
    }

    // Every socket bound for the old interface closes; the new one opens them again, or nothing does while it is gone.
    // Connections already made finish as they are: those through a dropped interface end with it.
    async fn rebind(&mut self, now: Binding) {
        self.binding = now.clone();
        self.reachability.reset();
        self.kad.network_changed();
        self.with_session(|session, ctx| session.disconnect(ctx));
        let (accepting, udp) = self.close_sockets();
        let kad_socket = self.take_kad_socket().await;
        let preferences = self.preferences();
        let local = match &now {
            Binding::Missing(choice) => {
                self.user_log(LogLevel::Warning, offline(choice));
                None
            }
            Binding::Bound(address) => {
                self.user_log(
                    LogLevel::Info,
                    format!("Connections go through {} ({address})", preferences.bind_interface),
                );
                Some(Some(*address))
            }
            Binding::Any => {
                self.user_log(LogLevel::Info, "Connections go through any network interface".to_owned());
                Some(None)
            }
        };
        // The old sockets leave their ports before the new ones take them.
        if let Some(accepting) = accepting {
            let _ = accepting.await;
        }
        if let Some(udp) = udp {
            udp.close().await;
        }
        if let Some(kad_socket) = kad_socket {
            kad_socket.close().await;
        }
        if let Some(local) = local {
            let listener = tcp_connector::listen(local, preferences.tcp_port)
                .await
                .inspect_err(|e| tracing::warn!("Cannot listen on TCP port {}: {e}", preferences.tcp_port))
                .ok();
            let udp = ServerUdp::bind_beside(preferences.udp_port, local)
                .await
                .inspect_err(|e| tracing::warn!("Cannot open the server UDP socket: {e}"))
                .ok();
            self.attach(listener, udp);
            self.kad_start_again();
            if self.automatic_connections {
                self.connect_server_at_start();
            }
        }
        self.restart_forwarding();
    }

    // Our address as the server we are on sees it, which server UDP keys are bound to; 0 while unknown.
    fn address_seen_by_server(&self) -> u32 {
        self.session.id().map_or(0, |id| id.public_ip())
    }

    fn reachability_state(&self, now: Instant) -> reachability_watch::State {
        let kad = self.kad_info();
        let kad_running = kad.is_some();
        let kad_tcp_firewalled = kad.as_ref().is_some_and(|info| info.firewalled);
        let kad_udp_open = kad.as_ref().is_some_and(|info| info.udp_verified && !info.udp_firewalled);
        let port_mapped = matches!(
            self.upnp.answer,
            crate::api::port_test::Forwarding::Forwarded | crate::api::port_test::Forwarding::Partly
        );
        let had_recent_high_id = self
            .last_high_id_at
            .is_some_and(|at| now.saturating_duration_since(at) < reachability_watch::RECENT_HIGH_ID_WINDOW);
        reachability_watch::State {
            ed2k_low_id: self.session.is_low_id(),
            kad_running,
            kad_tcp_firewalled,
            kad_udp_open,
            lan_mode: false,
            port_mapped,
            had_recent_high_id,
        }
    }

    fn tick_reachability(&mut self) {
        let now = Instant::now();
        let state = self.reachability_state(now);
        let kad_opened = self.last_kad_firewalled && state.kad_running && !state.kad_tcp_firewalled;
        self.last_kad_firewalled = state.kad_running && state.kad_tcp_firewalled;
        if kad_opened {
            let actions = self.reachability.on_reachable(&state, "Kad TCP open", now);
            self.apply_reachability_actions(actions);
        }
        let actions = self.reachability.tick(&state, now);
        self.apply_reachability_actions(actions);
    }

    pub(super) fn note_port_reachable(&mut self, reason: &'static str) {
        if !self.reachability.is_enabled() {
            return;
        }
        let now = Instant::now();
        let state = self.reachability_state(now);
        let actions = self.reachability.on_reachable(&state, reason, now);
        self.apply_reachability_actions(actions);
    }

    pub(super) fn apply_reachability_actions(&mut self, actions: reachability_watch::Actions) {
        if actions.is_empty() {
            return;
        }
        let mut server_asked = false;
        if let Some(trigger) = actions.request_high_id {
            self.with_session(|session, ctx| {
                server_asked = session.request_high_id_recheck(trigger.reason, trigger.port_changed, ctx);
            });
        }
        let kad_asked = actions.recheck_kad && self.recheck_kad();
        if server_asked || kad_asked {
            let target = match (server_asked, kad_asked) {
                (true, true) => "server HighID and Kad firewall",
                (true, false) => "server HighID",
                (false, true) => "Kad firewall",
                (false, false) => return,
            };
            let why = actions.request_high_id.map_or("scheduled check", |trigger| trigger.reason);
            self.user_log(LogLevel::Info, format!("Reachability watch ({why}): rechecking {target}"));
        }
    }

    fn search_effects(&mut self, effects: Vec<SearchEffect>) {
        for effect in effects {
            match effect {
                SearchEffect::Query(server, packet) => {
                    let our_ip = self.address_seen_by_server();
                    let mode = self.preferences().obfuscation;
                    if let Some(route) = route_to(&self.server_udp_keys, &server, our_ip, mode) {
                        self.send_routed(&route, &packet);
                    }
                }
                SearchEffect::Results { search, changed } => {
                    let now_unix = unix_now();
                    for result in &changed {
                        self.seen_files.record(result.hash, &result.name, result.size, now_unix);
                        if let Some(complete) = result.complete_sources {
                            self.server_counted(result.hash, complete, result.sources);
                        }
                    }
                    self.publish(EngineEvent::SearchResults { search, results: changed });
                }
                SearchEffect::Ended { search, results } => self.publish(EngineEvent::SearchEnded { search, results }),
                SearchEffect::After(delay, timer) => {
                    let ticks = self.ticks.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(delay).await;
                        let _ = ticks.send(Tick::Search(timer));
                    });
                }
                SearchEffect::StopKad(search) => self.stop_kad_search(search),
            }
        }
    }

    // Offers our files to the server when an offer is due: complete shared files, then downloads with checked parts.
    fn publish_files(&mut self) {
        let now = Instant::now();
        let id = self.session.id();
        if !self.publisher.is_due(now, id) {
            return;
        }
        let mut offers: Vec<Offer> = self
            .shared_files
            .files()
            .map(|file| Offer {
                hash: file.hash,
                name: file.name.clone(),
                size: file.size,
                complete: true,
                media: self.shared_files.contents(&file.hash).unwrap_or_default().media,
            })
            .collect();
        for download in self.downloads.downloads() {
            if self.downloads.find(&download.hash).is_some_and(|d| d.verified_parts().iter().any(|&v| v)) {
                offers.push(Offer {
                    hash: download.hash,
                    name: download.name,
                    size: download.size,
                    complete: false,
                    media: Media::default(),
                });
            }
        }
        let due = self.publisher.tick(now, id, self.session.server(), self.shared.listen_port(), &offers);
        if let Some((packet, hashes)) = due
            && self.session.send(packet)
        {
            self.publisher.sent(now, hashes);
        }
    }

    // What follows the state of the transfers, now and then.
    fn upkeep(&mut self) {
        let now = Instant::now();
        if now < self.next_upkeep {
            return;
        }
        self.next_upkeep = instants::later(now, UPKEEP_INTERVAL);
        let standings =
            if self.uploads.analyzer().is_enabled() { self.downloads.standings() } else { SourceStandings::new() };
        self.uploads.set_source_standings(standings);
        self.follow_availability();
        self.save_seen_files(now);
    }

    // Who had a slot when njMule stopped is called once a network is there and the shared files are known, as only those
    // that want one of them are, and only then may be overwritten.
    fn follow_upload_slots(&mut self, now: Instant) {
        if !self.preferences().save_upload_queue_wait_time {
            return;
        }
        if !self.slots_recalled {
            let connected = self.session.id().is_some() || self.kad.is_connected();
            if !connected || !self.shares_read_once() {
                return;
            }
            self.slots_recalled = true;
            self.next_slots_save = instants::later(now, SLOTS_SAVE_INTERVAL);
            let blocked = self.ip_blocks();
            let saved = queue_store::take(&self.shared.dirs.config, unix_now());
            let allowed = saved.into_iter().filter(|slot| match slot.address.ip() {
                IpAddr::V4(ip) => !blocked(u32::from(ip)),
                IpAddr::V6(_) => true,
            });
            let (files, downloads) = (&self.shared_files, &self.downloads);
            self.uploads.recall(allowed.collect(), &|hash| uploadable(files, downloads, hash), now);
            self.after_uploads();
        } else if now >= self.next_slots_save {
            self.next_slots_save = instants::later(now, SLOTS_SAVE_INTERVAL);
            self.save_upload_slots();
        }
    }

    fn save_upload_slots(&self) {
        let slots = if self.preferences().save_upload_queue_wait_time {
            if !self.slots_recalled {
                return;
            }
            self.uploads.saved_slots()
        } else {
            Vec::new()
        };
        if let Err(e) = queue_store::save(&self.shared.dirs.config, &slots, unix_now()) {
            tracing::warn!("Cannot save {}: {e}", queue_store::FILE_NAME);
        }
    }

    // Once a second: the downloads, the other servers asked for sources, the upload slots.
    fn second(&mut self) {
        let ours = self.shared.our_hello();
        let settings = self.settings();
        let context = self.shared.context.lock().map(|context| *context).unwrap_or_default();
        let obfuscation = self.preferences().obfuscation;
        let our_ip = self.our_public_ip();
        let blocked = self.ip_blocks();
        let through_routers = self.preferences().router_traversal() && context.client_id < LOW_ID_LIMIT;
        let servers = &self.servers;
        let seen_ip = self.session.id().map_or(0, |id| id.public_ip());
        let introduced = IntroducedNow {
            at: Instant::now(),
            udp_port: self.kad.udp_port(),
            crypt_options: kad::callback_options(obfuscation),
            sealed: &|server| server_nat::sealed_route(servers, server, seen_ip),
            takes_foreign: &|server| server_nat::takes_foreign(servers, server),
        };
        let mut server = SessionLink {
            session: &mut self.session,
            context,
            obfuscation,
            nat: &mut self.server_nat,
            now: &introduced,
        };
        let uploads = &self.uploads;
        let now = Instant::now();
        let banned = move |ip: u32| uploads.is_banned(IpAddr::V4(Ipv4Addr::from(ip)), now);
        let calling = kad::Calling {
            obfuscation,
            filter_lan: settings.filter_lan,
            tcp_port: self.shared.listen_port(),
            user_hash: self.shared.user_hash,
            banned: &banned,
            blocked: &blocked,
            high_id: context.client_id >= LOW_ID_LIMIT,
            through_routers,
            public_ip: our_ip,
        };
        let mut kad = self.kad.finding(our_ip, calling);
        let kad = kad.as_mut().map(|finding| finding as &mut dyn KadLink);
        self.downloads.tick(&mut server, kad, &settings, &ours);
        self.introduce();
        let connected = self.session.server().map(server_list::address_of);
        let wanting = self.downloads.wanting_sources(&settings);
        let our_ip = self.address_seen_by_server();
        let preferences = self.preferences();
        let keys = &self.server_udp_keys;
        let route = |server: &Server| route_to(keys, server, our_ip, preferences.obfuscation);
        let asking = Asking {
            connected: connected.as_ref(),
            dead_retries: preferences.dead_server_retries,
            allowed: preferences.obfuscation != ObfuscationMode::Required,
            route: &route,
        };
        if let Some((route, packet)) = self.global.tick(Instant::now(), &self.servers, &wanting, &asking) {
            self.send_routed(&route, &packet);
        }
        self.after_downloads();
    }

    // A greeted connection of a client listening at `address` that the downloads do not use yet.
    fn open_link_to(&self, address: SocketAddr) -> Option<(LinkHandle, Hello)> {
        self.peers.iter().find_map(|(id, peer)| {
            let hello = peer.hello.as_ref()?;
            let listens = SocketAddr::new(peer.handle.remote().ip(), hello.tcp_port);
            (listens == address && !self.downloads.has_link(*id) && (peer.incoming || self.has_buddy_link(*id)))
                .then(|| (peer.handle.clone(), hello.clone()))
        })
    }

    // Acts on what the downloads asked and tells what they did.
    fn change_download(&mut self, hash: &[u8; 16], change: DownloadChange) -> Result<bool, String> {
        let ours = self.shared.our_hello();
        Ok(match change {
            DownloadChange::Stop => self.downloads.stop(hash, &ours),
            DownloadChange::Restore => {
                let restored = self.downloads.restore(hash, &ours);
                if restored && let Err(e) = self.cancelled.remove(hash) {
                    tracing::warn!("Cannot save {}: {e}", cancelled_files::FILE_NAME);
                }
                restored
            }
            DownloadChange::PreviewFirst(value) => self.downloads.set_preview_first(hash, value),
            DownloadChange::AutoSwap(value) => self.downloads.set_auto_swap(hash, value),
            DownloadChange::Priority(priority) => self.downloads.set_priority(hash, priority),
            DownloadChange::Category(id) => self.downloads.set_category(hash, id),
            DownloadChange::Rename(name) => self.downloads.rename(hash, &name).map_err(str::to_owned)?,
            DownloadChange::AddSource(address) => {
                let settings = self.settings();
                self.downloads.add_source_by_hand(hash, address, &settings)
            }
            DownloadChange::SwapSource(address) => self.downloads.swap_source(hash, address, &ours),
        })
    }

    fn after_downloads(&mut self) {
        let now_unix = unix_now();
        for Credited { link, user_hash, transferred, complete, rare } in self.downloads.take_credited() {
            if self.trusted_peer(link) {
                self.uploads.credits_mut().downloaded(user_hash, transferred);
                let analyzer = self.uploads.analyzer_mut();
                analyzer.record_download_bytes(user_hash, true, transferred, complete, rare, now_unix);
            }
        }
        for (user_hash, behaviour) in self.downloads.take_behaviours() {
            self.source_behaved(user_hash, behaviour, now_unix);
        }
        for action in self.downloads.take_actions() {
            match action {
                // A client connected to download from us, or our buddy, is asked over the same connection.
                Action::Connect { address, .. } if let Some((link, hello)) = self.open_link_to(address) => {
                    self.downloads.connected_over(address, link, hello, &self.shared.our_hello());
                }
                Action::Connect { address, obfuscate_for } => {
                    let events = self.peer_events.clone();
                    let routes = self.shared.routes.clone();
                    tokio::spawn(async move {
                        let mut random = StdRng::from_rng(&mut rand::rng());
                        let result = tcp_connector::connect_to_client(
                            address,
                            obfuscate_for,
                            download_session::HANDSHAKE_TIMEOUT,
                            &routes,
                            &mut random,
                        )
                        .await;
                        let _ = events.send(PeerEvent::Connected(address, Box::new(result)));
                    });
                }
                Action::Resolve { file, hosts } => {
                    let events = self.peer_events.clone();
                    let routes = self.shared.routes.clone();
                    tokio::spawn(async move {
                        let mut found = Vec::new();
                        for host in hosts {
                            if let Ok(addresses) = doh_resolver::resolve_host(&host.host, host.port, &routes).await
                                && let Some(address) = addresses.into_iter().find(SocketAddr::is_ipv4)
                            {
                                found.push(address);
                            }
                        }
                        let _ = events.send(PeerEvent::Resolved(file, found));
                    });
                }
                Action::BuddyOffered { link, offer } => {
                    if let Some(peer) = self.peers.get(&link)
                        && let Some(hello) = &peer.hello
                    {
                        self.buddy_offered(&peer.handle, hello, offer);
                    }
                }
            }
        }
        for event in self.downloads.take_events() {
            match event {
                DownloadEvent::Added(info) => {
                    // A file downloaded again takes the place of its completed download.
                    self.finished.remove(&info.hash);
                    self.publish(EngineEvent::DownloadAdded(info));
                }
                DownloadEvent::Progress(info) => self.publish(EngineEvent::DownloadProgress(info)),
                DownloadEvent::Completed { info, path, file } => {
                    self.user_log(LogLevel::Success, format!("Finished downloading {}", info.name));
                    let changes = self.shared_files.finished(
                        &path,
                        Finished {
                            hash: file.hash(),
                            size: file.size(),
                            part_hashes: file.part_hashes().to_vec(),
                            aich_hash: file.aich_hash(),
                        },
                    );
                    self.shares_changed(changes);
                    self.publisher.changed(Some(file.hash()));
                    if !self.preferences().auto_clear_completed {
                        self.finished.add(&info);
                    }
                    let category = info.category;
                    self.publish(EngineEvent::DownloadCompleted { download: info, file: path });
                    self.start_next(category);
                }
                DownloadEvent::Failed { info, reason } => {
                    self.user_log(LogLevel::Error, format!("Download {} stopped: {reason}", info.name));
                    self.publish(EngineEvent::DownloadFailed { download: info, reason });
                }
                DownloadEvent::Removed(hash) => self.publish(EngineEvent::DownloadRemoved(hash)),
                DownloadEvent::DiskSpace(enough) => {
                    if enough {
                        self.user_log(
                            LogLevel::Info,
                            "There is free space on the temp disk again: downloads go on".to_owned(),
                        );
                    } else {
                        self.user_log(
                            LogLevel::Warning,
                            "Not enough free space on the temp disk: downloads wait until there is room".to_owned(),
                        );
                    }
                    self.publish(EngineEvent::DiskSpace { directory: self.downloads.temp_dir(), enough });
                }
                DownloadEvent::VerifiedPart { hash, part } => {
                    self.tell_ed3k(News::PartChecked { file: hash, part, passed: true });
                }
                DownloadEvent::CorruptPart { info, part } => {
                    self.tell_ed3k(News::PartChecked { file: info.hash, part, passed: false });
                    self.user_log(
                        LogLevel::Warning,
                        format!("Part {part} of {} is corrupt: downloading it again", info.name),
                    );
                }
                DownloadEvent::CorruptSender { ip, user_hashes } => {
                    // Remembered only when nobody else can be meant.
                    for user_hash in user_hashes {
                        if self.trust_in(&user_hash) == Some(Trust::Identified) {
                            self.uploads.analyzer_mut().record_corrupt_sender(user_hash, now_unix);
                        }
                    }
                    self.uploads.ban(ip, Instant::now(), "it sent corrupt data");
                    self.sync_guard_bans();
                    self.user_log(LogLevel::Warning, format!("Banned {ip} for two hours: it sent corrupt data"));
                }
            }
        }
    }

    fn peer_event(&mut self, event: PeerEvent) {
        let ours = self.shared.our_hello();
        match event {
            PeerEvent::Accepted(connection, permit) => {
                let remote_ip = connection.remote.ip();
                self.new_link(*connection, Some(permit));
                if remote_ip.is_ipv4() && web_lists::is_public(remote_ip) {
                    self.note_port_reachable("inbound IPv4 peer");
                }
            }
            PeerEvent::Routed(connection, hello_first) => self.through_routers(*connection, hello_first),
            PeerEvent::Connected(address, result) => match *result {
                Ok(connection) => {
                    let handle = self.new_link(connection, None);
                    self.downloads.connected(address, Ok(handle), &ours);
                }
                Err(e) => self.downloads.connected(address, Err(e.to_string()), &ours),
            },
            PeerEvent::Resolved(file, addresses) => self.downloads.resolved(&file, &addresses, &self.settings()),
            PeerEvent::UploadCall(user_hash, result) => match *result {
                Ok(connection) => {
                    let handle = self.new_link(connection, None);
                    handle.set_timeout(peer_greetings::HELLO_TIMEOUT);
                    if let Some(peer) = self.peers.get_mut(&handle.id()) {
                        peer.upload_for = Some(user_hash);
                    }
                    match self.shared.our_hello().to_peer_at(&handle.remote().ip()).encode(false) {
                        Ok(hello) => {
                            handle.send(hello);
                        }
                        Err(e) => {
                            tracing::warn!("Cannot greet {}: {e}", handle.remote());
                            handle.close();
                        }
                    }
                }
                Err(e) => self.uploads.call_failed(user_hash, &e.to_string()),
            },
            PeerEvent::CalledBack(address, result) => match *result {
                Ok(connection) => self.call_back(address, connection),
                Err(e) => {
                    tracing::debug!("Callback to {address} failed: {e}");
                    self.calling.remove(&address);
                }
            },
            PeerEvent::Probed(connection, answer) => match *connection {
                Ok(connection) => self.probe(connection, answer),
                Err(e) => {
                    let _ = answer.send(Err(e));
                }
            },
            PeerEvent::BuddyDialed(attempt, result) => self.buddy_dialed(attempt, *result),
            PeerEvent::ChatConnected(to, result) => self.chat_connected(to, *result),
        }
        self.after_downloads();
    }

    // We say hello first; once the hellos are over, the client asks for what it wants over the link, which our upload
    // side answers.
    fn call_back(&mut self, address: SocketAddr, connection: tcp_connector::Connection) {
        let handle = self.new_link(connection, None);
        handle.set_timeout(peer_greetings::HELLO_TIMEOUT);
        if let Some(peer) = self.peers.get_mut(&handle.id()) {
            peer.called_back = Some(address);
        }
        match self.shared.our_hello().to_peer_at(&handle.remote().ip()).encode(false) {
            Ok(hello) => {
                handle.send(hello);
            }
            Err(e) => {
                tracing::warn!("Cannot greet {address}: {e}");
                handle.close();
            }
        }
    }

    // Our hello goes first; the outcome is told at the latest once the client had the time to answer and identify.
    fn probe(&mut self, connection: tcp_connector::Connection, answer: oneshot::Sender<io::Result<PeerInfo>>) {
        let id = self.next_link;
        self.next_link = self.next_link.saturating_add(1);
        let connection = connection.into_tcp_connection(frame_limits::client_handshake);
        let handle = peer_link::start(id, connection, self.link_events.clone());
        handle.set_timeout(peer_greetings::HELLO_TIMEOUT);
        match self.shared.our_hello().to_peer_at(&handle.remote().ip()).encode(false) {
            Ok(hello) => {
                handle.send(hello);
            }
            Err(e) => {
                let _ = answer.send(Err(io::Error::other(e)));
                handle.close();
                return;
            }
        }
        self.probes.insert(id, Probe { handle, hello: None, identity: None, answer: Some(answer) });
        let ticks = self.ticks.clone();
        tokio::spawn(async move {
            tokio::time::sleep(peer_greetings::HELLO_TIMEOUT.saturating_add(peer_greetings::IDENTIFY_WAIT)).await;
            let _ = ticks.send(Tick::ProbeOver(id));
        });
    }

    fn probe_event(&mut self, event: LinkEvent) {
        match event {
            LinkEvent::Packet(link, packet) => self.probe_packet(link, &packet),
            LinkEvent::Closed(link, reason) => {
                let Some(mut probe) = self.probes.remove(&link) else {
                    return;
                };
                if probe.hello.is_some() {
                    settle(&mut probe);
                } else if let Some(answer) = probe.answer.take() {
                    let reason = reason.unwrap_or_else(|| "closed before the hello".to_owned());
                    let _ = answer.send(Err(io::Error::new(io::ErrorKind::UnexpectedEof, reason)));
                }
            }
        }
    }

    fn probe_packet(&mut self, link: LinkId, packet: &Packet) {
        let our_public_address = self.our_public_address();
        let Some(probe) = self.probes.get_mut(&link) else {
            return;
        };
        let handle = probe.handle.clone();
        match (&probe.hello, probe.identity.as_mut()) {
            (None, _) => {
                if packet.protocol() != protocol::EDONKEY || packet.opcode() != client::HELLOANSWER {
                    return;
                }
                let Ok(hello) = Hello::decode(packet) else {
                    handle.close();
                    return;
                };
                let pinned = pinned_key(self.uploads.credits(), &hello);
                let (session, send) = self.identities.start(
                    &hello,
                    handle.remote().ip(),
                    handle.local(),
                    pinned,
                    our_public_address,
                    &mut self.random,
                );
                send_all(&handle, send);
                probe.hello = Some(hello);
                probe.identity = Some(session);
                handle.set_timeout(peer_greetings::IDLE_TIMEOUT);
            }
            (Some(_), Some(session)) => {
                if !identification(session, self.uploads.credits_mut(), &handle, packet)
                    && packet.protocol() == protocol::EDONKEY
                    && packet.opcode() == client::HELLO
                {
                    match self.shared.our_hello().to_peer_at(&handle.remote().ip()).encode(true) {
                        Ok(answer) => {
                            handle.send(answer);
                        }
                        Err(e) => tracing::warn!("Cannot answer {}: {e}", handle.remote()),
                    }
                }
            }
            (Some(_), None) => {}
        }
        if probe.identity.as_ref().is_some_and(Session::is_settled) {
            settle(probe);
        }
    }

    fn settle_probe(&mut self, link: LinkId) {
        if let Some(probe) = self.probes.get_mut(&link) {
            settle(probe);
        }
    }

    // Our public address, which signatures of the secure identification are bound to: a HighID, else the address the
    // server reports with a LowID, else the one Kad nodes see.
    fn our_public_address(&self) -> Option<Ipv4Addr> {
        public_address(self.session.id().as_ref(), self.kad.public_ip())
    }

    fn new_link(&mut self, connection: tcp_connector::Connection, permit: Option<Permit>) -> LinkHandle {
        let incoming = permit.is_some();
        let permit = permit.unwrap_or_else(|| self.guard.outgoing());
        self.link_over(connection.into_tcp_connection(frame_limits::client_handshake), Some(permit), incoming, false)
    }

    // A connection through the routers: one a client opened counts as coming in, one we asked for as ours. Either way
    // the client is greeted as one that connected to us, the side that took the connection speaking first.
    fn through_routers(&mut self, connection: RoutedConnection, hello_first: bool) {
        if !self.preferences().router_traversal() {
            return;
        }
        let remote = connection.remote_address();
        let permit = if hello_first {
            match self.guard.admit(remote.ip()) {
                Admission::Admitted(permit) => permit,
                Admission::Refused(reason) => {
                    tracing::debug!("Refused {remote} through the routers: {reason:?}");
                    return;
                }
            }
        } else {
            self.guard.outgoing()
        };
        let (input, output) = tokio::io::split(connection);
        let connection = TcpConnection::over(input, output, remote, None, frame_limits::client_handshake);
        let handle = self.link_over(connection, Some(permit), true, true);
        handle.set_timeout(peer_greetings::HELLO_TIMEOUT);
        if hello_first {
            self.say_hello(&handle);
            return;
        }
        // Some clients greet first on a connection they took, others wait for who opened it.
        let (ticks, link) = (self.ticks.clone(), handle.id());
        tokio::spawn(async move {
            tokio::time::sleep(GREETING_AWAITED).await;
            let _ = ticks.send(Tick::Greet(link));
        });
    }

    fn greet_through_routers(&mut self, link: LinkId) {
        let Some(handle) = self.peers.get(&link).filter(|peer| peer.hello.is_none()).map(|peer| peer.handle.clone())
        else {
            return;
        };
        self.say_hello(&handle);
    }

    fn say_hello(&self, handle: &LinkHandle) {
        let remote = handle.remote();
        match self.shared.our_hello().to_peer_at(&remote.ip()).encode(false) {
            Ok(hello) => {
                handle.send(hello);
            }
            Err(e) => {
                tracing::warn!("Cannot greet {remote}: {e}");
                handle.close();
            }
        }
    }

    fn link_over(
        &mut self,
        connection: TcpConnection,
        permit: Option<Permit>,
        incoming: bool,
        routed: bool,
    ) -> LinkHandle {
        let id = self.next_link;
        self.next_link = self.next_link.saturating_add(1);
        let handle = peer_link::start(id, connection, self.link_events.clone());
        self.peers.insert(
            id,
            Peer {
                handle: handle.clone(),
                hello: None,
                identity: None,
                incoming,
                routed,
                called_back: None,
                upload_for: None,
                _permit: permit,
                held: Vec::new(),
            },
        );
        handle
    }

    fn link_event(&mut self, event: LinkEvent) {
        let ours = self.shared.our_hello();
        match event {
            LinkEvent::Packet(link, _) | LinkEvent::Closed(link, _) if self.probes.contains_key(&link) => {
                self.probe_event(event);
            }
            LinkEvent::Packet(link, _) | LinkEvent::Closed(link, _) if self.is_chat_link(link) => {
                self.chat_event(event);
            }
            LinkEvent::Packet(link, packet) => self.peer_packet(link, &packet, &ours),
            LinkEvent::Closed(link, reason) => {
                let peer = self.peers.remove(&link);
                if let Some(user_hash) = peer.as_ref().and_then(|peer| peer.upload_for) {
                    self.uploads.call_failed(user_hash, reason.as_deref().unwrap_or("closed before the hello"));
                }
                if let Some(address) = peer.and_then(|peer| peer.called_back) {
                    tracing::debug!(
                        "Callback to {address} failed: {}",
                        reason.as_deref().unwrap_or("closed before the hello")
                    );
                    self.calling.remove(&address);
                }
                self.downloads.closed(link, reason.as_deref(), &ours);
                self.uploads.closed(link);
                self.buddy_closed(link, reason.as_deref());
                self.chat_link_closed(link);
            }
        }
        self.after_downloads();
    }

    // A client greets first: the hello on its connection, the hello answer on ours; then each packet goes to the side
    // it is for.
    fn peer_packet(&mut self, link: LinkId, packet: &Packet, ours: &Hello) {
        let Some(peer) = self.peers.get_mut(&link) else {
            return;
        };
        let handle = peer.handle.clone();
        let Some(hello) = peer.hello.clone() else {
            let expected = if peer.incoming { client::HELLO } else { client::HELLOANSWER };
            let greets = packet.opcode() == expected || (peer.routed && packet.opcode() == client::HELLOANSWER);
            if packet.protocol() != protocol::EDONKEY || !greets {
                if peer.incoming {
                    handle.close();
                }
                return;
            }
            let Ok(hello) = Hello::decode(packet) else {
                handle.close();
                return;
            };
            peer.hello = Some(hello.clone());
            if !peer.incoming {
                let upload_for = peer.upload_for.take();
                if let Some(address) = peer.called_back.take() {
                    tracing::debug!("Called {address} back");
                    handle.set_timeout(peer_greetings::IDLE_TIMEOUT);
                    self.calling.remove(&address);
                }
                self.met(&hello, handle.remote().ip());
                self.identify(link);
                if let Some(user_hash) = upload_for {
                    let trusted = self.trusted(link);
                    self.uploads.called(user_hash, &handle, &hello, trusted, Instant::now());
                    self.after_uploads();
                }
                self.buddy_greeted(link, &hello);
                self.downloads.greeted(link, hello, ours);
                return;
            }
            if packet.opcode() == client::HELLO {
                match ours.to_peer_at(&handle.remote().ip()).encode(true) {
                    Ok(answer) => {
                        handle.send(answer);
                    }
                    Err(e) => tracing::warn!("Cannot answer {}: {e}", handle.remote()),
                }
            }
            // Ourselves, or someone posing as us: it hears who we are, which ends a connection to ourselves.
            if hello.user_hash == ours.user_hash {
                handle.close();
                return;
            }
            self.met(&hello, handle.remote().ip());
            self.identify(link);
            let server_ip = self.shared.context.lock().map(|context| context.ip).unwrap_or(0);
            self.downloads.adopt(&handle, &hello, server_ip, &self.settings(), ours);
            // The firewalled node we agreed to serve keeps its link as a buddy link too.
            self.buddy_adopt(&handle, &hello);
            return;
        };
        if let Some(session) = self.peers.get_mut(&link).and_then(|peer| peer.identity.as_mut()) {
            let settled = session.is_settled();
            if identification(session, self.uploads.credits_mut(), &handle, packet) {
                if !settled
                    && self.peers.get(&link).and_then(|peer| peer.identity.as_ref()).is_some_and(Session::is_settled)
                {
                    self.identity_settled(link, ours);
                }
                return;
            }
        }
        if self.waits_for_proof(link, &hello, packet) {
            if let Some(peer) = self.peers.get_mut(&link)
                && peer.held.len() < MAX_HELD
            {
                peer.held.push(packet.clone());
            }
            return;
        }
        if messaging::is_chat(packet) && self.chat_incoming(link, handle.remote(), &hello, packet) {
            return;
        }
        match peer_link::side_of(packet) {
            Side::Download if self.downloads.has_link(link) || self.slot_from_buddy(&handle, &hello, packet, ours) => {
                self.downloads.received(link, packet, ours);
            }
            Side::Upload => {
                let trusted = self
                    .peers
                    .get(&link)
                    .and_then(|peer| peer.identity.as_ref())
                    .is_none_or(|session| session.trust().credits());
                let files = &self.shared_files;
                // A friend counts with its identity proven, as anyone can send a user hash.
                let may_look = match self.preferences().shared_files_visibility {
                    SharedFilesVisibility::Everybody => true,
                    SharedFilesVisibility::Friends => trusted && self.friends.contains(&hello.user_hash),
                    SharedFilesVisibility::Nobody => false,
                };
                let visible = may_look.then_some(files);
                let downloads = &self.downloads;
                let find = |hash: &[u8; 16]| uploadable(files, downloads, hash);
                let sources = |hash: &[u8; 16]| {
                    downloads.find(hash).map(|d| if d.is_active() { downloads.exchangeable(hash) } else { Vec::new() })
                };
                self.uploads.received(
                    &handle,
                    &hello,
                    trusted,
                    packet,
                    ours,
                    &find,
                    &visible,
                    &sources,
                    Instant::now(),
                );
                self.after_uploads();
            }
            Side::Buddy if packet.opcode() == extended::BUDDYCLAIM => self.buddy_claim(&handle, &hello, packet),
            Side::Buddy if self.has_buddy_link(link) => self.buddy_packet(link, packet),
            Side::Download | Side::Buddy => {
                tracing::debug!("Nothing on {} takes opcode {:#04x}", handle.remote(), packet.opcode());
            }
        }
    }

    // The link with our buddy outlives the session that asked it for a file: a slot it gives later comes there.
    fn slot_from_buddy(&mut self, link: &LinkHandle, hello: &Hello, packet: &Packet, ours: &Hello) -> bool {
        if packet.opcode() != client::ACCEPTUPLOADREQ || !self.has_buddy_link(link.id()) {
            return false;
        }
        let server_ip = self.shared.context.lock().map(|context| context.ip).unwrap_or(0);
        self.downloads.adopt(link, hello, server_ip, &self.settings(), ours)
    }

    // Who a greeted client said it is goes into the history, with the country of its address, never the address.
    fn met(&mut self, hello: &Hello, address: IpAddr) {
        if self.preferences().add_servers_from_clients && hello.server_ip != 0 && hello.server_port != 0 {
            self.servers_learnt(&[Endpoint { ip: hello.server_ip, port: hello.server_port }], "a client");
        }
        self.kad_met(hello, address);
        let nick = hello.nick().unwrap_or_default();
        let country = match address {
            IpAddr::V4(v4) => self.shared.countries.borrow().country(u32::from(v4)),
            IpAddr::V6(_) => None,
        };
        let software = peer_software::describe(hello);
        self.history.seen(hello.user_hash, nick, &software, country.as_deref(), now_seconds());
    }

    // Whether credits apply to the client of a link: its identity proven, or it does not take part.
    // What a friend may do that others may not waits until its key is proven: browsing our files, and chatting.
    fn waits_for_proof(&self, link: LinkId, hello: &Hello, packet: &Packet) -> bool {
        let for_friends = match packet.protocol() {
            protocol::EDONKEY => matches!(
                packet.opcode(),
                client::ASKSHAREDFILES | client::ASKSHAREDDIRS | client::ASKSHAREDFILESDIR | client::MESSAGE
            ),
            protocol::EMULE => matches!(packet.opcode(), extended::CHATCAPTCHAREQ | extended::CHATCAPTCHARES),
            _ => false,
        };
        for_friends
            && self
                .peers
                .get(&link)
                .and_then(|peer| peer.identity.as_ref())
                .is_some_and(|session| session.trust() == Trust::Needed)
            && self.friends.contains(&hello.user_hash)
    }

    // The identity of a client is proven or failed: what it was held back from goes on.
    fn identity_settled(&mut self, link: LinkId, ours: &Hello) {
        if self
            .peers
            .get(&link)
            .and_then(|peer| peer.identity.as_ref())
            .is_some_and(|session| session.trust() == Trust::Identified)
        {
            self.uploads.identified(link);
            if let Some(hello) = self.peers.get(&link).and_then(|peer| peer.hello.as_ref()) {
                self.uploads.analyzer_mut().merge_verified(hello.user_hash, unix_now());
            }
        }
        let held = self.peers.get_mut(&link).map(|peer| std::mem::take(&mut peer.held)).unwrap_or_default();
        for packet in held {
            self.peer_packet(link, &packet, ours);
        }
    }

    // How far the identity of a connected client is proven; none for one without a connection.
    fn trust_in(&self, user_hash: &[u8; 16]) -> Option<Trust> {
        let peers = self.peers.values().filter(|peer| peer.hello.as_ref().is_some_and(|h| h.user_hash == *user_hash));
        peers
            .map(|peer| peer.identity.as_ref().map_or(Trust::Unsecured, Session::trust))
            .find(|trust| trust.credits())
    }

    // Counts how a client we download from behaved, for its place in our queue.
    fn source_behaved(&mut self, user_hash: [u8; 16], behaviour: Behaviour, now_unix: u64) {
        let trusted = self.trust_in(&user_hash).is_some();
        if let Behaviour::LostFile(file) = behaviour {
            // It wants from us the file it says it does not have.
            if let Some(waits_trusted) = self.uploads.requester_trusted(&user_hash, &file) {
                let trusted = trusted || waits_trusted;
                self.uploads.analyzer_mut().record_udp_fnf_faker(user_hash, trusted, now_unix);
            }
            return;
        }
        let analyzer = self.uploads.analyzer_mut();
        match behaviour {
            Behaviour::SourcesAsked => analyzer.record_xs_request_sent(user_hash, trusted, now_unix),
            Behaviour::SourcesTold => analyzer.record_xs_answer_received(user_hash, trusted, now_unix),
            Behaviour::FailedDownload => analyzer.record_failed_download(user_hash, trusted, now_unix),
            Behaviour::LostFile(_) => {}
        }
    }

    fn trusted(&self, link: LinkId) -> bool {
        self.peers
            .get(&link)
            .and_then(|peer| peer.identity.as_ref())
            .is_none_or(|session| session.trust().credits())
    }

    // Whether an active peer link may be credited with bytes downloaded from it.
    fn trusted_peer(&self, link: LinkId) -> bool {
        self.peers
            .get(&link)
            .is_some_and(|peer| peer.identity.as_ref().is_none_or(|session| session.trust().credits()))
    }

    // A download left: a paused one may take its place, as the preferences say.
    fn start_next(&mut self, category: u32) {
        let ours = self.shared.our_hello();
        if let Some(next) = self.downloads.resume_next(category, self.preferences().next_download, &ours) {
            self.user_log(LogLevel::Info, format!("Resuming {}", next.name));
        }
    }

    fn sync_guard_bans(&self) {
        let now = Instant::now();
        let banned: HashMap<IpAddr, Instant> = self
            .uploads
            .bans(now)
            .into_iter()
            .filter_map(|ban| now.checked_add(ban.left).map(|until| (ipv6::network(ban.address), until)))
            .collect();
        self.guard_state.write().unwrap_or_else(PoisonError::into_inner).banned = banned;
    }

    pub(super) fn sync_guard_kad(&self) {
        let awaited: HashSet<u32> = self.kad.awaited_connections().into_iter().collect();
        self.guard_state.write().unwrap_or_else(PoisonError::into_inner).kad_awaited = awaited;
    }

    // The clients whose turn came while they were not connected are called.
    // Our comment of a file, as the uploads and Kad read it.
    fn comments_of(&self) -> impl Fn(&[u8; 16]) -> Option<FileComment> + Send + Sync + 'static {
        let comments = Arc::clone(&self.comments);
        move |file| comments.lock().unwrap_or_else(PoisonError::into_inner).get(file)
    }

    fn after_uploads(&mut self) {
        self.sync_guard_bans();
        if self.credits_saving.is_none()
            && let Some(snapshot) = self.uploads.take_credits_save()
        {
            let ticks = self.ticks.clone();
            self.credits_saving = Some(tokio::task::spawn_blocking(move || {
                let file = snapshot.file().to_path_buf();
                let failed = match snapshot.write() {
                    Ok(()) => false,
                    Err(e) => {
                        tracing::warn!("Cannot save {}: {e}", file.display());
                        true
                    }
                };
                let _ = ticks.send(Tick::CreditsSaved { failed });
            }));
        }
        if self.wait_times_saving.is_none()
            && let Some(snapshot) = self.uploads.take_wait_times_save()
        {
            let ticks = self.ticks.clone();
            self.wait_times_saving = Some(tokio::task::spawn_blocking(move || {
                let file = snapshot.file().to_path_buf();
                let failed = match snapshot.write() {
                    Ok(()) => false,
                    Err(e) => {
                        tracing::warn!("Cannot save {}: {e}", file.display());
                        true
                    }
                };
                let _ = ticks.send(Tick::WaitTimesSaved { failed });
            }));
        }
        let requests = self.uploads.take_kad_requests();
        self.kad_requests(requests);
        for (link, asked) in self.uploads.take_recoveries() {
            let data = self.shared_files.aich_recovery(&asked.file, u32::from(asked.part), &asked.master);
            link.send(upload_session::recovery_answer(&asked, data.as_deref()));
        }
        for call in self.uploads.take_calls() {
            let events = self.peer_events.clone();
            let routes = self.shared.routes.clone();
            tokio::spawn(async move {
                let mut random = StdRng::from_rng(&mut rand::rng());
                let connection = tcp_connector::connect_to_client(
                    call.address,
                    call.obfuscate_for,
                    UPLOAD_CALL_TIMEOUT,
                    &routes,
                    &mut random,
                )
                .await;
                let _ = events.send(PeerEvent::UploadCall(call.user_hash, Box::new(connection)));
            });
        }
    }

    // The hellos are over: the client is asked to prove its user hash, against the key it proved to own before if any.
    fn identify(&mut self, link: LinkId) {
        let our_public_address = self.our_public_address();
        let Some(peer) = self.peers.get_mut(&link) else {
            return;
        };
        let Some(hello) = &peer.hello else {
            return;
        };
        let (remote, local) = (peer.handle.remote().ip(), peer.handle.local());
        let pinned = pinned_key(self.uploads.credits(), hello);
        let (session, send) = self.identities.start(hello, remote, local, pinned, our_public_address, &mut self.random);
        send_all(&peer.handle, send);
        peer.identity = Some(session);
    }

    fn settings(&self) -> download_manager::Settings {
        let preferences = self.preferences();
        download_manager::Settings {
            obfuscation: preferences.obfuscation,
            max_sources_per_file: usize::try_from(preferences.max_sources_per_file).unwrap_or(usize::MAX),
            listen_port: self.shared.listen_port(),
            filter_lan: preferences.filter_lan_addresses,
            clean_up_new_names: preferences.clean_up_new_names,
            name_cleanups: preferences.name_cleanups.clone(),
            auto_delete_days: preferences.auto_delete_days,
            comment_filter: preferences.comment_filter.clone(),
            max_download_kibps: preferences.max_download_kibps,
            preview_first: preferences.preview_first,
        }
    }

    fn server_updated(&mut self, server: &Server) {
        self.publish(EngineEvent::ServerUpdated(self.info(server)));
        self.save_servers_soon();
    }

    // A server that failed as many times in a row as the preferences allow leaves the list; static servers and the
    // one we are on stay.
    fn remove_dead(&mut self, dead: Vec<Address>) {
        let current = self.session.server().map(server_list::address_of);
        let mut removed = 0usize;
        let mut statics = false;
        for address in dead.iter().filter(|address| current.as_ref() != Some(*address)) {
            statics |= self.servers.is_static(address);
            if self.servers.remove(address) {
                removed = removed.saturating_add(1);
            }
        }
        if removed == 0 {
            return;
        }
        self.save_servers();
        if statics {
            self.save_statics();
        }
        let text =
            if removed == 1 { "1 dead server removed".to_owned() } else { format!("{removed} dead servers removed") };
        self.user_log(LogLevel::Info, text);
        self.publish(EngineEvent::ServersChanged { count: self.servers.len() });
    }

    // Servers learnt from the server we are on, at low priority, named by their address.
    fn servers_learnt(&mut self, learnt: &[Endpoint], from: &str) {
        let mut added = 0usize;
        for endpoint in learnt {
            let name = Address::new(endpoint.ip, endpoint.port).to_string();
            let server = Server {
                ip: endpoint.ip,
                port: endpoint.port,
                tags: vec![
                    server_list::string(server_tag::SERVERNAME, &name),
                    server_list::int(server_tag::PREFERENCE, server_list::PRIORITY_LOW),
                ],
            };
            if self.servers.add(server) {
                added = added.saturating_add(1);
            }
        }
        if added > 0 {
            self.save_servers_soon();
            let text = if added == 1 { "1 new server".to_owned() } else { format!("{added} new servers") };
            self.user_log(LogLevel::Info, format!("{text} from {from}"));
            self.publish(EngineEvent::ServersChanged { count: self.servers.len() });
        }
    }

    // A server asks us to call a firewalled client: it connects to us no other way.
    fn callback_requested(&mut self, request: &CallbackRequested, preferences: &Preferences) {
        let address = SocketAddrV4::new(Ipv4Addr::from(request.endpoint.ip), request.endpoint.port);
        // The client may require obfuscation, which needs its user hash.
        let obfuscate = request.user_hash.filter(|_| {
            request.crypt_options & CRYPT_REQUESTED_OR_REQUIRED != 0
                && preferences.obfuscation != ObfuscationMode::Disabled
        });
        self.call_client_back(address, obfuscate, "for a server");
    }

    // Connects to a firewalled client that asked for it, then says hello: it connects to us no other way.
    fn call_client_back(&mut self, to: SocketAddrV4, obfuscate: Option<[u8; 16]>, why: &str) {
        // Nobody must have us probe our LAN, call a client we banned, nor call the same client again and again.
        let (ip, address) = (u32::from(*to.ip()), SocketAddr::V4(to));
        if !server_list::is_usable(ip)
            || to.port() == 0
            || self.is_filtered_lan(ip)
            || self.uploads.is_banned(address.ip(), Instant::now())
        {
            tracing::debug!("Ignoring a callback request to {address} ({why})");
            return;
        }
        self.callbacks.retain(|_, at| at.elapsed() < CALLBACK_REPEAT);
        if self.calling.len() >= MAX_CALLBACKS_OPEN || self.callbacks.contains_key(&address) {
            tracing::debug!("Not calling {address} back now");
            return;
        }
        self.callbacks.insert(address, Instant::now());
        self.calling.insert(address);
        let events = self.peer_events.clone();
        let routes = self.shared.routes.clone();
        tokio::spawn(async move {
            let mut random = StdRng::from_rng(&mut rand::rng());
            let connection = tcp_connector::connect_to_client(
                address,
                obfuscate,
                peer_greetings::HELLO_TIMEOUT,
                &routes,
                &mut random,
            )
            .await;
            let _ = events.send(PeerEvent::CalledBack(address, Box::new(connection)));
        });
    }

    fn start_pinging(&mut self) {
        if self.pinging.is_some() {
            return;
        }
        let ticks = self.ticks.clone();
        let interval = server_pinger::INTERVAL;
        self.pinging = Some(tokio::spawn(async move {
            let mut every = tokio::time::interval(interval);
            // The first tick is at once: the first ping waits one interval.
            every.tick().await;
            loop {
                every.tick().await;
                if ticks.send(Tick::Ping).is_err() {
                    break;
                }
            }
        }));
    }

    fn stop_pinging(&mut self) {
        if let Some(pinging) = self.pinging.take() {
            pinging.abort();
        }
        self.pinger.stop();
    }

    fn save_servers_soon(&mut self) {
        if self.saving.is_none() {
            let ticks = self.ticks.clone();
            self.saving = Some(tokio::spawn(async move {
                tokio::time::sleep(SAVE_DELAY).await;
                let _ = ticks.send(Tick::Save);
            }));
        }
    }

    fn save_servers(&self) {
        let file = self.shared.dirs.config.join(server_list::FILE_NAME);
        if let Err(e) = self.servers.save(&file) {
            tracing::warn!("Cannot save {}: {e}", file.display());
        }
    }

    fn save_statics(&self) {
        let file = self.shared.dirs.config.join(server_list::STATIC_FILE_NAME);
        if let Err(e) = self.servers.save_statics(&file) {
            tracing::warn!("Cannot save {}: {e}", file.display());
        }
    }

    async fn stop(&mut self) {
        self.keep_awake.close();
        self.save_upload_slots();
        self.stop_port_check();
        self.totals.save(self.downloads.downloaded(), self.uploads.uploaded(), self.session_seconds());
        let ours = self.shared.our_hello();
        self.downloads.close(&ours);
        for peer in self.peers.values() {
            peer.handle.close();
        }
        for probe in self.probes.values() {
            probe.handle.close();
        }
        self.close_chats();
        self.with_session(|session, ctx| session.disconnect(ctx));
        self.stop_pinging();
        if let Some(saving) = self.saving.take() {
            saving.abort();
        }
        self.save_servers();
        if let Some(saving) = self.credits_saving.take() {
            let _ = saving.await;
        }
        if let Some(saving) = self.wait_times_saving.take() {
            let _ = saving.await;
        }
        self.uploads.close();
        self.history.save();
        self.wait_shares_save().await;
        if let Err(e) = self.shared_files.close() {
            tracing::warn!("Cannot save the known files: {e}");
        }
        self.stop_gluetun().await;
        self.close_sockets();
        self.stop_kad().await;
        // The servers' spam shares change with every UDP answer.
        let spam_file = self.shared.dirs.config.join(spam_filter::FILE_NAME);
        if let Err(e) = self.spam.save(&spam_file) {
            tracing::warn!("Cannot save {}: {e}", spam_file.display());
        }
        if let Some(saving) = self.seen_saving.take() {
            let _ = saving.await;
        }
        let seen_file = self.shared.dirs.config.join(seen_file_index::FILE_NAME);
        if let Err(e) = self.seen_files.save(&seen_file) {
            tracing::warn!("Cannot save {}: {e}", seen_file.display());
        }
    }

    // How many clients and Kad notes say that the file is a fake.
    fn fake_ratings(&self, hash: &[u8; 16]) -> u32 {
        let of_sources = self.downloads.comments(hash).into_iter().map(|comment| comment.comment);
        let of_kad = self.kad_notes(hash).into_iter().map(|note| note.comment);
        u32::try_from(of_sources.chain(of_kad).filter(|comment| comment.rating() == 1).count()).unwrap_or(u32::MAX)
    }

    // Written off the engine's task now and then, so that a crash loses little.
    fn save_seen_files(&mut self, now: Instant) {
        if now < self.next_seen_save || self.seen_saving.as_ref().is_some_and(|saving| !saving.is_finished()) {
            return;
        }
        self.next_seen_save = instants::later(now, SEEN_SAVE_INTERVAL);
        let Some(bytes) = self.seen_files.take_unsaved() else {
            return;
        };
        let file = self.shared.dirs.config.join(seen_file_index::FILE_NAME);
        let ticks = self.ticks.clone();
        self.seen_saving = Some(tokio::task::spawn_blocking(move || {
            if let Err(e) = atomic_files::write(&file, &bytes) {
                tracing::warn!("Cannot save {}: {e}", file.display());
                let _ = ticks.send(Tick::SeenFilesNotSaved);
            }
        }));
    }

    fn sniff_download_cached(&mut self, info: &DownloadInfo) -> ContainerVerdict {
        if let Some(&verdict) = self.sniff_cache.get(&info.hash) {
            return verdict;
        }
        let min_bytes = u64::try_from(container_sniffer::MIN_SNIFF_BYTES).unwrap_or(12);
        if info.completed < min_bytes || info.parts.missing.iter().any(|&(start, _)| start < min_bytes) {
            return ContainerVerdict::Unknown;
        }
        let path = self
            .downloads
            .preview_target(&info.hash)
            .map(|target| target.path)
            .or_else(|| self.shared_files.get(&info.hash).map(|file| file.path.clone()));
        let Some(path) = path else {
            return ContainerVerdict::Unknown;
        };
        let verdict = container_sniffer::sniff_file_as(&info.name, &path)
            .map(|res| res.verdict)
            .unwrap_or(ContainerVerdict::Unknown);
        if verdict != ContainerVerdict::Unknown {
            self.sniff_cache.insert(info.hash, verdict);
        }
        verdict
    }

    // As the desktop app picks it: the network connected, Kad with both unless the server is a static or a big one.
    fn automatic_scope(&self) -> Option<Scope> {
        let server = self.session.id().and(self.session.server()).map(|server| self.info(server));
        let kad_connected = self.kad_info().is_some_and(|kad| kad.connected);
        search_request::automatic(server.is_some(), kad_connected, server.as_ref(), self.servers.all().len())
    }

    fn status(&mut self) -> EngineStatus {
        let id = self.session.id();
        let downloaded = self.downloads.downloaded();
        let uploaded = self.uploads.uploaded();
        let session_seconds = self.session_seconds();
        EngineStatus {
            server: id.and(self.session.server()).map(|server| self.info(server)),
            client_id: id.map_or(0, |id| id.client_id),
            low_id: id.is_some_and(|id| id.is_low_id()),
            obfuscated: self.session.is_obfuscated(),
            kad: self.kad_info(),
            download_bytes_per_second: self.downloads.rate(),
            upload_bytes_per_second: self.uploads.rate(Instant::now()),
            downloaded,
            uploaded,
            downloads: self.downloads.downloads().len(),
            uploads: self.uploads.slot_count(),
            queued: self.uploads.waiting_count(),
            shared_files: self.shared_files.files().count(),
            total_downloaded: totals::add(self.totals.downloaded(), downloaded),
            total_uploaded: totals::add(self.totals.uploaded(), uploaded),
            sessions: totals::add(self.totals.sessions(), 1),
            session_seconds,
            total_seconds: totals::add(self.totals.seconds(), session_seconds),
            public_ip: id
                .map(|id| id.public_ip())
                .filter(|ip| *ip != 0)
                .map(|ip| Ipv4Addr::from(ip).to_string())
                .unwrap_or_default(),
            tcp_port: match self.shared.listen_port() {
                0 => self.preferences().tcp_port,
                port => port,
            },
            related_search: id.is_some_and(|id| id.has(server_messages::TCP_RELATED_SEARCH)),
            missing_interface: match &self.binding {
                Binding::Missing(choice) => Some(choice.clone()),
                Binding::Any | Binding::Bound(_) => None,
            },
            public_ipv6: self.our_ipv6.map(|ip| ip.to_string()),
            overhead_uploaded: traffic::overhead_sent(),
            // What came besides the files: the packets of file data count by their payload only.
            overhead_downloaded: traffic::received_bytes().saturating_sub(downloaded),
            forwarding: self.upnp.answer.name().to_owned(),
            router: self.upnp.router.clone(),
            kad_port_taken: Some(self.kad.port_taken).filter(|port| *port != 0),
            ed3k: self.ed3k.is_some(),
            hashing: self.shares_hashing_status(),
            gluetun: self.gluetun.status.clone(),
        }
    }

    fn set_categories(&mut self, categories: Vec<Category>) -> Result<(), String> {
        let mut ids = HashSet::new();
        let mut valid = Vec::with_capacity(categories.len());
        for category in categories {
            let category = category.validated()?;
            if !ids.insert(category.id) {
                return Err(format!("two categories with the id {}", category.id));
            }
            valid.push(category);
        }
        valid.sort_by_key(|category| category.id);
        categories_codec::save(&self.shared.dirs.config.join(categories_codec::FILE_NAME), &valid)
            .map_err(|e| format!("Cannot save the categories: {e}"))?;
        let deleted = self.categories.iter().map(|category| category.id).filter(|id| !ids.contains(id)).collect();
        self.categories = valid.clone();
        *self.categories_live.lock().unwrap_or_else(PoisonError::into_inner) = valid.clone();
        self.downloads.set_categories(valid);
        self.after_downloads();
        self.scheduler.forget_categories(&deleted).map_err(|e| format!("Cannot save the schedule: {e}"))
    }

    fn session_seconds(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    fn info(&self, server: &Server) -> ServerInfo {
        ServerInfo::of(server, self.servers.is_static(&server_list::address_of(server)))
    }

    fn is_filtered_lan(&self, ip: u32) -> bool {
        self.preferences().filter_lan_addresses && server_list::is_lan(ip)
    }

    fn preferences(&self) -> Preferences {
        self.applied.clone()
    }

    fn upload_infos(&mut self) -> Vec<UploadInfo> {
        let now_unix = unix_now();
        let uploads = self.uploads.uploads(Instant::now());
        uploads
            .into_iter()
            .map(|upload| {
                let summary = self.uploads.behaviour(&upload.user_hash, now_unix);
                UploadInfo {
                    address: upload.address.to_string(),
                    user_hash: upload.user_hash,
                    nick: upload.nick,
                    software: upload.software,
                    file: self.file_name(&upload.file),
                    state: if upload.sent.is_some() { UploadState::Uploading } else { UploadState::Queued },
                    transferred: upload.sent.unwrap_or(0),
                    bytes_per_second: upload.rate,
                    waiting_seconds: upload.waited.as_secs(),
                    country: None,
                    analyzer_score_milli: summary.as_ref().map(|s| s.score_milli),
                    analyzer_reasons: summary
                        .map(|s| s.reasons.into_iter().map(|r| r.code().to_owned()).collect())
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    // The name of a file we share or download; its hash when it is neither any more.
    fn file_name(&self, hash: &[u8; 16]) -> String {
        self.shared_files
            .get(hash)
            .map(|file| file.name.clone())
            .or_else(|| self.downloads.download(hash).map(|download| download.name))
            .unwrap_or_else(|| data_encoding::HEXUPPER.encode(hash))
    }

    // A server the user gave: high priority when the preferences ask for it.
    fn by_hand(&self, address: &Address) -> Server {
        let tags = if self.applied.manual_servers_high_priority {
            vec![server_list::int(server_tag::PREFERENCE, server_list::PRIORITY_HIGH)]
        } else {
            Vec::new()
        };
        Server { ip: address.ip, port: address.port, tags }
    }

    fn publish(&self, event: EngineEvent) {
        self.shared.publish(event);
    }

    fn user_log(&self, level: LogLevel, message: String) {
        self.shared.user_log(level, message);
    }

    fn set_context(&self, context: ServerContext) {
        if let Ok(mut current) = self.shared.context.lock() {
            *current = context;
        }
        self.guard_state.write().unwrap_or_else(PoisonError::into_inner).servers =
            Some(context.ip).filter(|ip| *ip != 0).into_iter().collect();
    }
}

// The server session as the downloads use it.
struct SessionLink<'a> {
    session: &'a mut ServerSession,
    context: ServerContext,
    obfuscation: ObfuscationMode,
    nat: &'a mut ServerNat,
    now: &'a IntroducedNow<'a>,
}

impl ServerLink for SessionLink<'_> {
    fn client_id(&self) -> u32 {
        self.context.client_id
    }

    fn server_ip(&self) -> u32 {
        self.context.ip
    }

    fn ask_sources(&mut self, file: &[u8; 16], size: u64) -> bool {
        let Some(id) = self.session.id().filter(|_| self.session.is_connected()) else {
            return false;
        };
        if size > 0xFFFF_FFFF && id.server_flags & server_messages::TCP_LARGEFILES == 0 {
            return false;
        }
        let obfuscated =
            id.server_flags & server_messages::TCP_OBFUSCATION != 0 && self.obfuscation != ObfuscationMode::Disabled;
        self.session.send(server_messages::get_sources(file, size, obfuscated))
    }

    fn request_callback(&mut self, low_id: u32) -> bool {
        self.session.send(server_messages::callback_request(low_id))
    }

    fn meets_low_ids(&self) -> bool {
        self.nat.is_introduced()
    }

    fn meet(&mut self, source: &LowIdSource) -> bool {
        let ours = SocketAddrV4::new(Ipv4Addr::from(self.context.ip), self.context.port);
        let target = Target { server: source.server.unwrap_or(ours), low_id: source.low_id };
        self.nat.ask(target, source.user_hash, self.now)
    }
}

// What uploaders send to downloaders; anything else is for the upload side.
// Takes the connections other clients open; an obfuscated one is not taken yet.
// Clients come plain, or obfuscated with keys from our user hash; plain ones are refused while obfuscation is required.
// The guard admits each first, as for any incoming connection.
async fn accept(
    listener: TcpListener,
    events: mpsc::UnboundedSender<PeerEvent>,
    shared: Arc<Shared>,
    guard: Arc<ConnectionGuard>,
    guard_state: Arc<RwLock<GuardState>>,
) {
    loop {
        let (stream, remote) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(e) => {
                tracing::warn!("Cannot accept a connection: {e}");
                continue;
            }
        };
        let remote = tcp_connector::normalize_addr(remote);
        let permit = match guard.admit(remote.ip()) {
            Admission::Admitted(permit) => permit,
            Admission::Refused(reason) => {
                tracing::debug!("Refused {remote}: {reason:?}");
                continue;
            }
        };
        // A server that gets more padding than it takes, as it tests our port, refuses our login.
        let from_server = matches!(remote.ip(), IpAddr::V4(ip)
            if guard_state.read().unwrap_or_else(PoisonError::into_inner).servers.contains(&u32::from(ip)));
        let max_padding = if from_server { MAX_SERVER_PADDING } else { tcp_connector::MAX_CLIENT_PADDING };
        let events = events.clone();
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let allow_plain = shared.preferences.borrow().obfuscation != ObfuscationMode::Required;
            let mut random = StdRng::from_rng(&mut rand::rng());
            let accepted = tcp_connector::accept(
                stream,
                shared.user_hash,
                allow_plain,
                peer_greetings::HELLO_TIMEOUT,
                &mut random,
                max_padding,
            )
            .await;
            match accepted {
                Ok(connection) => {
                    let _ = events.send(PeerEvent::Accepted(Box::new(connection), permit));
                }
                Err(e) => tracing::debug!("Closing a connection from {remote}: {e}"),
            }
        });
    }
}

// How a server is asked over UDP; the key of an obfuscated route is kept for its answers.
fn route_to(
    keys: &Mutex<HashMap<(u32, u16), u32>>,
    server: &Server,
    our_ip: u32,
    mode: ObfuscationMode,
) -> Option<ServerRoute> {
    let route = ServerRoute::of(server, our_ip, mode)?;
    if let (true, SocketAddr::V4(target)) = (route.is_obfuscated(), route.target) {
        keys.lock().unwrap_or_else(PoisonError::into_inner).insert(slot(target), route.key);
    }
    Some(route)
}

// The UDP key of the server that sent from `from`, 0 for none; servers on one address are told apart by their port.
fn key_of(keys: &Mutex<HashMap<(u32, u16), u32>>, from: SocketAddr) -> u32 {
    let SocketAddr::V4(from) = from else {
        return 0;
    };
    keys.lock().unwrap_or_else(PoisonError::into_inner).get(&slot(from)).copied().unwrap_or(0)
}

fn slot(address: SocketAddrV4) -> (u32, u16) {
    (u32::from(*address.ip()), address.port())
}

// The spam filter as the searches rate with it: off in the preferences, nothing is spam, though the servers' UDP answers
// are still counted.
struct Rater<'a> {
    filter: &'a mut SpamFilter,
    on: bool,
}

impl<'a> Rater<'a> {
    fn of(filter: &'a mut SpamFilter, preferences: &Preferences) -> Self {
        Self { filter, on: preferences.search_spam_filter }
    }
}

impl SpamRater for Rater<'_> {
    fn rate(&self, result: &SearchResult) -> u32 {
        if self.on { self.filter.rate(result) } else { 0 }
    }

    fn answered(&mut self, server_ip: u32, results: u32, spam: u32) {
        self.filter.answered(server_ip, results, spam);
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        for task in [self.accepting.take(), self.following.take()].into_iter().flatten() {
            task.abort();
        }
    }
}

// The key the client's user hash proved to own before, if any.
fn pinned_key<'a>(credits: &'a Credits, hello: &Hello) -> Option<&'a [u8]> {
    credits.get(&hello.user_hash).map(|credit| credit.public_key.as_slice()).filter(|key| !key.is_empty())
}

fn send_all(handle: &LinkHandle, packets: Vec<Packet>) {
    for packet in packets {
        handle.send(packet);
    }
}

// A packet of the secure identification: answered, and a key proven pinned with the credits. False for another packet.
fn identification(session: &mut Session, credits: &mut Credits, handle: &LinkHandle, packet: &Packet) -> bool {
    let handled = match session.received(packet) {
        Ok(Some(handled)) => handled,
        Ok(None) => return false,
        Err(e) => {
            tracing::debug!("Bad identification packet from {}: {e}", handle.remote());
            handle.close();
            return true;
        }
    };
    send_all(handle, handled.send);
    match handled.outcome {
        Some(Identification::Identified { user_hash, public_key }) => {
            tracing::debug!("{} proved it owns the key of its user hash", handle.remote());
            credits.identified(user_hash, &public_key);
        }
        Some(Identification::Failed { .. }) => {
            tracing::debug!("{} failed to prove it owns the key of its user hash", handle.remote());
        }
        None => {}
    }
    true
}

// Tells what the client of a hello of ours said, with how far its identification went; once.
fn settle(probe: &mut Probe) {
    let (Some(hello), Some(answer)) = (&probe.hello, probe.answer.take()) else {
        return;
    };
    let mut info = peer_greetings::info(probe.handle.remote(), hello, probe.handle.is_obfuscated());
    info.identification = match &probe.identity {
        Some(session) if session.is_supported() => match session.trust() {
            Trust::Identified => PeerIdentification::Verified,
            Trust::Failed => PeerIdentification::Failed,
            Trust::Unsecured | Trust::Needed => PeerIdentification::Pending,
        },
        _ => PeerIdentification::NotSupported,
    };
    let _ = answer.send(Ok(info));
}

// The time in seconds since 1970, as the client history dates what it sees.
fn now_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

fn upload_settings(preferences: &Preferences, friend_slot: Option<[u8; 16]>) -> upload_manager::Settings {
    upload_manager::Settings {
        max_upload_kibps: preferences.max_upload_kibps,
        upload_capacity_kibps: preferences.upload_capacity_kibps,
        max_slots: usize::try_from(preferences.max_upload_slots).unwrap_or(usize::MAX),
        slot_speed_kibps: preferences.upload_slot_speed_kibps,
        queue_size: usize::try_from(preferences.upload_queue_size).unwrap_or(usize::MAX),
        save_wait_time: preferences.save_upload_queue_wait_time,
        obfuscation: preferences.obfuscation != ObfuscationMode::Disabled,
        friend_slot,
    }
}

// The link of a download deleted for receiving nothing, kept at the end of `file`; false when it cannot be kept.
fn keep_link(file: &Path, link: &FileLink) -> bool {
    let kept = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut out| std::io::Write::write_all(&mut out, format!("{}\n", link.to_uri()).as_bytes()));
    if let Err(e) = &kept {
        tracing::warn!("Cannot keep the link of {} in {}, so it is not deleted: {e}", link.name, file.display());
    }
    kept.is_ok()
}

// Our file of a hash to upload: a shared one, else a download with its checked parts.
fn uploadable(files: &SharedFiles, downloads: &DownloadManager, hash: &[u8; 16]) -> Option<Uploadable> {
    if let Some(file) = files.get(hash) {
        return Some(Uploadable::of(file));
    }
    let download = downloads.find(hash)?;
    let file = &download.file;
    Some(Uploadable::partial(
        *hash,
        file.name(),
        file.size(),
        file.part_hashes(),
        download.verified_parts(),
        file.data_file(),
        file.aich_hash(),
    ))
}

// A server as the user's log names it: its name, with its address when they differ.
fn describe(info: &ServerInfo) -> String {
    if info.name == info.address { info.address.clone() } else { format!("{} ({})", info.name, info.address) }
}

fn id_text(id: &server_messages::IdChange) -> String {
    format!("{} {}", if id.is_low_id() { "LowID" } else { "HighID" }, id.client_id)
}

/// Loads a Kad node's saved contacts, and when `default_lists` is on gives it the shipped bootstrap-only contacts too.
pub fn load_kad_contacts(node: &mut KadNode, default_lists: bool) {
    node.load_nodes();
    if default_lists {
        node.bootstrap_from(Box::new(default_lists::nodes));
    }
}

/// Our public IPv4 address for secure identification: a HighID, else the address the server reports with a LowID, else
/// the one Kad nodes see.
pub fn public_address(id: Option<&IdChange>, kad_ip: u32) -> Option<Ipv4Addr> {
    let ip = id.map(IdChange::public_ip).filter(|ip| *ip != 0).unwrap_or(kad_ip);
    (ip != 0).then(|| Ipv4Addr::from(ip))
}

fn guard_limits(preferences: &Preferences) -> Limits {
    Limits::new(
        preferences.max_connections,
        Limits::DEFAULT.max_per_address(),
        preferences.new_connections_per_five_seconds,
        Limits::DEFAULT.rate_window(),
    )
    .unwrap_or(Limits::DEFAULT)
}

/// What the user's log tells while the network interface the preferences bind to is gone.
pub(crate) fn offline(choice: &str) -> String {
    format!("The network interface {choice} is not available: njMule stays offline until it is back")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
