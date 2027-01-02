<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). The changes not released yet are in
[`changelog.d/`](https://github.com/njMule/njMule/tree/main/changelog.d).

<!-- towncrier release notes start -->

## [0.12.0] - 2027-01-02

### Added

- **Mass rename…** edits all the names together in one line: what you type or delete there happens at the
  same place in every name, and a column pasted from the clipboard goes one line to each. It can also
  take characters out, and tells a name that another file of the folder already has.
- An `.emulecollection` file opens by dropping it onto the window or by giving it to `njmule-gui`;
  `njmule` downloads all the files of one given on its command line.
- Experimental support for the **ed3k network** (wire version 1, off by default), in pure Rust:
  - A node of its own on one UDP port: obfuscated QUIC connections over IPv4 and IPv6, with both sides
    proving their Ed25519 key, connection budgets and bans.
  - Its Kad network as a leaf: bootstrap from saved nodes, signed node lists and eD2K sources that speak
    ed3k, lookups with IP diversity limits, reachability tests, and publishing of the shared files by
    source, keyword and eD2K hash.
  - Running eD2K downloads are also fetched from ed3k nodes, in 256 KiB blocks checked with BLAKE3;
    which BLAKE3 hash belongs to an eD2K file is only believed once the same bytes passed under both.
  - Shared files are uploaded to ed3k nodes from a queue of their own, within the same bandwidth limits;
    clients of both networks are not served twice.
  - Searches also go to ed3k, or there alone without a server and Kad, and `ed3k:file` links can be added
    as downloads.
  - Options under **Connection**, a card on the **Network** screen, UPnP forwarding of the port, and
    `GET /api/v1/ed3k`, `POST /api/v1/ed3k/nodes` and `POST /api/v1/ed3k/migrate-hash`.
  - With a SOCKS 5 proxy, its datagrams go through the UDP relay of the proxy, as those of eD2K and Kad do.
- More tools for AI assistants over MCP: the state of Kad, the log, the categories and the speed
  limits, which they can also change. A button in Extended copies the configuration of the assistant.
- On ed3k, nodes behind a router are reached: they hold places at two relays, which tell them who wants to
  connect, and both sides open their routers at once. A node others reach is a relay for those that are not.
- Shared files whose content does not fit their extension, such as a program named as a film, show a
  warning sign.
- The **Archive** tab of a download tells when the list of its files is not downloaded yet, has it
  downloaded first while download seeking is on, and tells an archive that encrypts the names too.
- The **Search** screen suggests searches for the episodes and films your Sonarr and Radarr miss, once their
  addresses and API keys are set; `GET /api/v1/arr/wanted` gives the same list.
- The details of a download and the bar of a chosen search result list your downloads and shared files
  with similar names.
- The length, bitrate and codec of the audio and video files you share are told to the eD2K server and,
  with artist, album and title, to Kad, so that searches for them find your files. Each file is read
  once, 2 MiB of it at most, and what it holds is kept in `known.met`.
- Two firewalled clients now meet with the help of their eD2K servers; 0.11.0 only had the messages for
  it and never sent them:
  - by LowID hole punching, the `PR_NAT` registry or NAT callbacks, whichever the server offers, also
    for a source on another server of the list that takes such requests;
  - firewalled sources are exchanged with other clients along with the ways to them (server, address
    and UDP ports, Kad buddy), and asked over the simplest one;
  - an open client offers a firewalled one to be its Kad buddy, taken over the connection they have;
  - what the login tells the server of all this is now true: it is announced only while Kad's UDP port
    is there to use and neither a proxy nor required obfuscation rules it out.
- With **Save upload queue waiting times** on, the clients that were downloading from you when njMule
  stopped are called for a slot as soon as it is connected again, if that is within 29 minutes.
- ed3k index nodes: files are also published and searched at one of the nodes listed in **Connection**, or, if
  wanted, at the one the eD2K server runs.
- ed3k uses the UDP port of eD2K and Kad together with them when that has the number of the TCP port, where
  clients of both networks look for it: a single port to forward, as with a VPN that gives one.

### Changed

- The MCP server offers assistants read-only access by default (`mcp.readOnly`): they see what njMule
  does and can change nothing until you turn it off. Where MCP was already on, nothing changes.
- The progress on the taskbar turns yellow once all downloads are paused and red while one is in error.
- Trying for a HighID again no longer drops the server: njMule logs in a second time in the background
  and moves to the new session once it is there, or stays as it is if the server refuses. A mapping
  the router makes later starts the checks of the ports anew.

### Fixed

- Files that share a keyword are easier to find on Kad. Fifty of them went out in one packet too large for
  a single datagram, and were all lost where the network drops split ones: packets now hold as many files
  as fit, and the others follow at the next turns. A keyword with more than fifty files is also published
  to as many nodes as the others, instead of half of them or fewer. (#521)
- Uploads and downloads use the whole limit also while njMule is busy, as with a large library: the
  bandwidth of the moments it was held up was lost. The list of uploads tells what really left for each
  client, and no longer shows a slow one at 0. (#522)
- **Hide seen** in Search no longer hides the results of the search itself after a minute: only files that
  an earlier search found count as seen. The files seen are also saved every few minutes, not only on
  exit.
- **Score clients by their behaviour** now counts everything it says it does. So far it knew only of
  early re-asks, source requests and failed uploads; now also of:
  - false claims: asking for a file the client has whole, or losing over UDP a file it had;
  - corrupt data, slots that send nothing, chat spam and sources never told in return;
  - what a client sent you, while it still has parts you need, with more weight for whole and rare files.
- A client that asks for the same part a third time within 12 hours loses its slot and waits for its
  turn again. Its address is no longer banned, which also shut out the others behind the same router.
- After a session that ended firewalled, the Kad buddies njMule remembers are asked as soon as Kad
  connects, as intended, instead of after the minutes the test of the UDP port takes. They are also
  kept when Kad starts again on other ports, and re-asks through the buddies of other clients stay
  within what those relay.
- After the computer slept, or its network changed, Kad no longer counts the silence of that time
  against the nodes it knows. The log tells when the engine was held up for more than 8 seconds.
- Automatic **PowerShare** works by itself: it looks up how many clients have a file somebody waits for,
  on the eD2K server, on Kad and as the waiting clients tell, and decides every few seconds. So far it
  only knew the files that came up in your own searches, and decided when the list of shared files was
  shown.
- DNS over HTTPS works with resolvers that take HTTP/2 alone, such as Quad9, and through SOCKS 4a
  proxies, which web lists and notifications can use too. The names of the clients and Kad nodes you
  type are looked up that way as well, and the settings offer the best known resolvers.
- Importing the parts of a download from a local file, or from local copies, no longer stops at a part
  that the download got meanwhile: it goes on with the others. A scan can take several folders at once.
- Importing the parts of a local file into a download whose part hashes were not known yet no longer
  hangs, now and then, when the progress was asked for at the same moment.
- Proxies that speak SOCKS 4 alone and hang up on a SOCKS 5 request are used in version 4, instead of failing
  with "early eof".
- Sharing a large library is much faster: 40,000 small files take seconds instead of many minutes, during
  which uploads slowed down too. With the window open, its list of shared files no longer holds up the
  transfers.
- The **Archive** tab lists the files of every 7z archive, with their sizes: the list of most of them is
  packed, and was not read. It marks the files of RAR 5 archives that need a password.
  **Recover copy** also works for ZIP archives written to a stream and for `.tar.gz`, gives each file
  of a TAR its own long name, and saves in the incoming folder you chose, as new collections do.
- The HTTP preview of an unfinished download plays in VLC, mpv and browsers: they ask for everything up
  to the end of the file, which was refused until the whole file was there. Now they get what has
  arrived, and the rest as it comes.
- The buttons of the dialogs for mass rename, collections, media details and importing parts are no
  longer cut off at the bottom.
- The confidence of results and downloads weighs signals it used to miss: different AICH hashes for one
  file, the names that the sources of a download give it, and the **Fake** ratings among Kad notes.
- The option to add the files of a collection paused shows its text in every language.
- The title, artist and album of Matroska and WebM files are read from their tags, before or after the
  media, for the details of a file and the searches of others.
- Uploads to clients that njMule calls are no longer held back by a fixed send buffer of 64 KiB, which
  kept a connection with 50 ms of delay below 3 MB/s. The system sizes the buffer again; where it does
  not, njMule grows it step by step, up to 8 MiB, while it slows a fast upload down.
- When Gluetun gave another port while a rule of the schedule was in force, the limits of that rule
  were saved as your own. A Gluetun that does not answer is also asked less and less often.
- With the port open, many servers, eMule Sunrise among them, refused most logins with "closed by the
  server": njMule's answer to their test of the port had more random padding than they take.
- `njmule --exit`, or a link opened, right after njMule started is no longer told that no njMule runs.

### Security

- A guest of the web interface can no longer find the names of shared files through the search for
  similar names.

## [0.11.0] - 2027-01-01

### Added

- **Import Parts** and size-first **`LocalCopyScan`** (`download/import_parts.rs`,
  `download/local_copy_scan.rs`) to recover verified parts from existing local files without
  re-downloading them:
  - Reads files asynchronously off the engine loop, verifies each missing 9.28 MiB part with MD4,
    writes matching parts through `PartFileStorage` and supports real-time cancellation.
  - `LocalCopyScan` walks chosen folders with `walkdir`, indexes incomplete downloads strictly by
    file size first, hashes only same-size candidates with MD4, and recovers missing part hash sets
    when an exact root match is found.
  - New REST endpoints `POST /api/v1/downloads/{hash}/import-parts`,
    `POST /api/v1/downloads/scan-local`, `GET /api/v1/downloads/import-status`, and
    `POST /api/v1/downloads/import-cancel`, plus **Import parts from file…** and **Scan local
    copies…** under **Transfers → More** with live progress and cancel support.
- Environment-variable configuration for headless and Docker deployments (`NJMULE_CONFIG_DIR`,
  `NJMULE_WEBUI_PASSWORD_FILE`, `NJMULE_WEBUI_PASSWORD`, `NJMULE_WEBUI_GUEST_PASSWORD_FILE`,
  `NJMULE_WEBUI_GUEST_PASSWORD`, `NJMULE_WEBUI_NO_GUEST`, `NJMULE_WEBUI_PORT`, `NJMULE_WEBUI_LAN`,
  `NJMULE_WEBUI_API`, `NJMULE_WEBUI_HOST`, `NJMULE_WEBUI_PROXY`, `NJMULE_WEBUI_API_TOKEN_FILE`,
  `NJMULE_WEBUI_API_TOKEN` and `NJMULE_LOG_LEVEL`):
  - Applies `NJMULE_WEBUI_*` only when running the engine (never interfering with `docker exec`
    subcommands such as `--remote`, `--exit`, `--api-token` or one-shot network commands), with CLI
    flags taking precedence over environment variables and saved settings.
  - Supports pre-configured server API tokens (`32`–`128` URL-safe ASCII characters) via
    `NJMULE_WEBUI_API_TOKEN_FILE`, `NJMULE_WEBUI_API_TOKEN` or `/run/secrets/njmule_api_token` in
    Docker.
  - Replaces the fixed `CMD` in the Docker image with `ENV NJMULE_CONFIG_DIR=/njmule` and
    `ENV NJMULE_WEBUI_LAN=true`, with automatic fallback to `/run/secrets/njmule_webui_password`,
    `/run/secrets/njmule_webui_guest_password` and `/run/secrets/njmule_api_token`, so containers
    can configure web interface options in `environment:` without overriding `command:` and run
    `docker exec njmule njmule --remote ...` without repeating `--config-dir`.
- Gap-aware archive listing and non-destructive recovery for partial (`.part`) and complete
  downloads (pure-Rust, no C `libarchive` dependency):
  - Inspects ZIP (Central Directory with gap-aware Local File Header fallback), TAR / `.tar.gz`,
    RAR v4/v5, 7z and ISO 9660 files via `GET /api/v1/downloads/{hash}/archive`.
  - Recovers intact entries from ZIP, TAR, RAR and ISO downloads into a freshly reserved
    `<name>-rec.<ext>` copy in the incoming folder via `POST /api/v1/downloads/{hash}/archive/recover`,
    leaving the source `.part` file untouched.
  - Adds an **Archive** tab in the Transfers details pane with entry listing, **Encrypted** and
    **Partial** badges, on-demand refresh and **Recover copy** action.
- Opt-in `ed3k` wire version 1 foundation (`njmule-engine/src/ed3k/`, pure-Rust, disabled by
  default):
  - Ed25519 node identity (`node.key` with owner-only permissions), 128-bit `NodeId`, IP-bound
    CRC32C `RoutingId`, strict §10.7 signature verification, and §14.2 derived eD2K user-hash
    generation/hint detection (`ed3k::identity`).
  - BLAKE3 256 KiB block Merkle tree (`blake3::hazmat`), per-block verification, and §12.4
    `HashAnswer` range proof generation/verification (`ed3k::merkle`).
  - `quic-obfs` salted BLAKE3 XOF datagram masking, 2–4 piece handshake fragmentation with bounded
    reassembly, §4.5 UDP demultiplexing, and §14.1 eD2K shared-socket coexistence (`ed3k::obfs`,
    `ed3k::transport`).
  - Normative `ed3k.v1` Protobuf wire messages, varint framing (1 MiB cap), bounded pure-Rust
    zstd compression/decompression, §4.6 connection budgets, and `ed3k:file` / `ed3k:nodes` URI
    codecs (`ed3k::wire`, `ed3k::transport`).
- Opt-in behavioural `ClientAnalyzer` (`upload.clientAnalyzer` under **Options → Connection →
  Limits**, off by default, persisted atomically in `clientanalyzer.met` with 150-day record
  retention, neutral pruning and 60-day proven corrupt-sender memory):
  - Applies a `[0.01, 10.0]` behavioural multiplier alongside credits in `UploadManager` (scoring
    fast re-asks, source-exchange spam/exploitation, file/UDP FNF faking, consecutive failed
    sessions, chat spam, and weighted transfer balance with net deficit cap), and restricts peers
    with more than 3 consecutive empty upload sessions to connected-only slots.
  - Updates permanent records only for SecureIdent-verified peers (merging per-session temporary
    records upon verification and discarding them on unverified disconnect).
  - Exposes optional `analyzerScore` and `analyzerReasons` on `Upload` and `KnownClient` in the
    REST API/OpenAPI and adds a **Score** column with icon, factor and explanatory tooltip in
    Transfers (Uploads, On Queue and Known Clients).
- Pure-Rust **MediaInfo** extractor (`files/media_info.rs`, gated by `ContainerSniffer` with a
  strict 2 MiB I/O budget and in-memory cache keyed by `(path, len, mtime)`):
  - Extracts container, duration, bitrate, video/audio codecs, resolution, sample rate, channels
    and basic tags (title, artist, album) from MP4/MOV/M4A, Matroska/WebM, AVI, FLAC, WAV, MP3 and
    Ogg (Vorbis/Opus).
  - Exposes `GET /api/v1/downloads/{hash}/media` (read-only; allowed for guests) and
    `GET /api/v1/shared/{hash}/media` with OpenAPI schema `MediaInfo`.
  - Shows extracted media details in the Transfers **Details** tab and adds **Media info…** to the
    **Shared Files** context menu.
- Server-assisted NAT traversal and extended source exchange (`ExtSX`):
  - Wire codecs for same-server LowID hole punching (`0x60`/`0x61`/`0x62` + `0x9F` plain, token
    and HMAC-SHA256 proof keepalives), Lugdunum and foreign-server NAT callbacks
    (`0xA6`/`0xA7`/`0x37`), `PR_NAT` (`0xF1`) IPv4/IPv6 UDP rendezvous (`OP_NAT_WAKE` `0x46`),
    protocol `0xB2` failure (`0x04`) and handoff (`0x11`) frames, split-NAT address echo (`0xAB`),
    and buddy rendezvous IPv6 TLV extensions.
  - `ServerNatCoordinator` implementing ordered path selection (`Ed2kServer` → `PrNat` →
    `Lugdunum` → `ForeignCallback` → `KadBuddy` → `DirectUdp`), 45 s/25 s timeouts, concurrency
    and rate limits, failure cooldowns and per-peer split TCP/UDP key-IP tracking.
  - `ExtSX` LowID route tags (`EMULE_ADDRESS`, `EMULE_UDPPORTS`, `EMULE_BUDDYIP`,
    `EMULE_SERVINGBUDDYIPV6`, `EMULE_BUDDYUDP`, relay-safe `EMULE_SERVINGBUDDYID`), trailing
    `MOD_BUDDY_OFFER` records, `MOD_MISC_EXTXS_SKIPTAGS` advertisement in `Hello`, and over-TCP
    Kad buddy claiming (`OP_BUDDYCLAIM` `0xBD`).
- UX & runtime tuning improvements:
  - **Mass rename** dialog (`MassRenameDialog.vue`, `mass-rename.ts`) for batch-renaming shared
    files and unfinished downloads with prefix/suffix, plain/regex find-and-replace, separator
    cleanup, case transforms, sequential numbering, live preview and collision checks.
  - **Similar file name lookup** (`files/similar_names.rs`, trigram Dice + containment) exposed at
    `GET /api/v1/files/similar`.
  - **Desktop taskbar / Dock progress bar** wired through Tauri's native window progress API while
    downloads are active (Windows `ITaskbarList3`, macOS Dock, Linux D-Bus launcher).
  - **Dynamic TCP send-buffer sizer** (`net/send_buffer_sizer.rs`, `SO_SNDBUF` up to 8 MiB via
    `socket2::SockRef`) and lightweight **`HeartbeatWatchdog`** stall detector.
- `.emulecollection` support (text and binary v1/v2 with 64-bit file sizes, optional 1024-bit RSA
  author signing via `collectioncryptkey.dat` and SHA-1/SHA-256 signature verification):
  - New REST endpoints `POST /api/v1/collections/inspect` and `POST /api/v1/collections/create`
    (with OpenAPI schemas `Collection`, `CollectionFile`, `CollectionSignature` and
    `CreatedCollection`).
  - **Open collection** and **Create collection** dialogs wired into **Transfers** and **Shared
    Files**, showing author signature badges (valid/invalid/unsigned with key fingerprint), file
    selection with already-known indicators, and optional category creation named after the
    collection.

### Changed

- The part map in the details of a download uses stronger, clearly distinct colours: black (white in
  the dark themes) for what is downloaded, yellow for what is being requested, blue for what sources
  have and red, at half height, for what none has. Its segments have sharp edges, the bar and its
  legend an outline, and the legend keeps its colours under Windows high contrast. (#501)

### Fixed

- IP filter lists of up to 100 MiB are taken, also once unpacked, instead of 50 MiB, which the list of
  `upd.emule-security.org` has outgrown; a list is now read line by line, so that one made of line
  breaks no longer takes many times its size in memory. (#500)
- In Spanish, the totals downloaded and uploaded no longer say "de ti" and "hacia ti" in Statistics
  and Known Clients, and five more texts of the two views are corrected; the session's counters in
  Statistics are also corrected in French and European Portuguese. (#502)
- The newer texts of the interface, left in English in every language but Italian, are translated in
  all 36 languages.

## [0.10.0] - 2026-12-30

### Added

- Individual file sharing and per-file exclusions (`sharedfiles.dat`):
  - Share individual files outside shared folders (stored in `sharedfiles.dat` with `-` entries for
    per-file exclusions, compatible with eMule profiles) via **Shared Files → Share files** (native
    multi-file picker on desktop; remote file picker backed by
    `GET /api/v1/folders/browse?include=files` in the web interface and remote desktop windows).
  - Unshare individual files or exclude individual files inside non-incoming shared folders from the
    **Shared Files** table context menu and toolbar **More** menu; individual files appear under a
    dedicated **Individual files** node in the sidebar tree, survive renames on disk, and override
    folder-wide `share.exclude` patterns when selected explicitly.
  - New REST endpoints `GET/POST/DELETE /api/v1/shared/files`, `individual` and `unshareable` flags
    on `SharedFile`, and full import of individual and excluded entries from `sharedfiles.dat` in
    the eMule profile importer.
- Manual and automatic **PowerShare** for shared files (`upload.powerShare`,
  `upload.powerShareSlotPercent`, `upload.powerShareStopCopies`, `upload.powerShareKeywords` under
  **Options → Bandwidth → PowerShare**, off by default, with per-file overrides persisted in
  `powershare.properties` and editable via `PUT /api/v1/shared/{hash}/powershare` and the Shared
  Files context menu):
  - Enforces `FriendSlot → PowerShare → Normal` upload queue lanes while capping PowerShare slots
    by percentage (default 75%) and always reserving at least one normal-queue slot when normal
    peers wait.
  - Estimates complete network sources (`SourceAvailability`, combining local, server and
    partial-adjusted Kad readings with 12 h freshness / 36 h expiry) and applies automatic
    activation/deactivation thresholds (`≤ 2` / `≥ 5` complete sources) with 30-minute hysteresis,
    uploaded-copy stop limits and optional keyword filtering.
- Warning-only container magic-byte sniffer (`ContainerSniffer`), fake-file confidence detector
  (`FakeFileDetector` with optional `FakeFileFilter.dat` rules), and pure-Rust bounded
  `SeenFileIndex` (`seen_files.dat`, 200k entries, 180-day TTL, 512 KiB in-memory Bloom filter):
  - Inspects up to 512 leading bytes of active downloads and completed files to detect common
    media, archive, PDF, HTML, PE/ELF/Mach-O headers and distinguish matching, mislabelled and
    masquerading/fake containers.
  - Exposes optional `confidence`, `confidenceReasons`, `containerVerdict` on downloads and
    `confidence`, `confidenceReasons`, `seenBefore` on search results in the REST API and OpenAPI
    specification.
  - Adds accessible warning-only **Confidence** badges (icon + label + explanatory tooltip, never
    colour alone) to Search and Transfers, warning banners in Download Details, and **Hide seen** /
    **Flagged** quick filter chips in Search.
- Opt-in Model Context Protocol (MCP) server over Streamable HTTP (`POST /mcp`, preference
  `mcp.enabled` under **Options → Extended → Model Context Protocol (MCP)**, off by default) and
  stdio bridge (`njmule --mcp-bridge`): authenticates with the API token (`Authorization: Bearer`
  or `X-API-Key`), enforces `Origin` matching to prevent cross-site DNS rebinding, exposes
  paginated inspection/search/transfer tools, and requires explicit `confirm: true` on destructive
  operations (`cancel_download`, `clear_completed_downloads`).
- HTTP byte-range media preview streaming with optional download seeking:
  - New authenticated endpoints `GET /api/v1/downloads/{hash}/preview-link` and
    `GET /api/v1/shared/{hash}/preview-link` mint scoped, rotating 6-hour stream tokens (max 16 per
    scope, verified in constant time, revoked on logout) for external players such as VLC or mpv.
  - `GET /api/v1/downloads/{hash}/preview` and `GET /api/v1/shared/{hash}/preview` serve full or
    partial (`200`/`206`/`416`) byte ranges with `Accept-Ranges: bytes`, `Content-Range`, and
    container-sniffed MIME types.
  - Opt-in **Prioritize missing bytes when seeking HTTP preview** (`download.seeking`, off by
    default under **Options → Files → Preview**) temporarily elevates block priority in `PartFile`
    for sought byte ranges and waits up to 60 seconds before returning `503 Service Unavailable`.
  - Transfers and Shared Files context menus expose **Copy stream link** (disabled for non-media
    files or guests).
- Gluetun VPN sidecar port forwarding sync (**Options → Connection → Gluetun VPN port sync**, keys
  `gluetun.enabled`, `gluetun.url`, `gluetun.apiKey` — stored and handled as a secret — plus Docker
  environment/secret overrides `NJMULE_GLUETUN_URL`, `NJMULE_GLUETUN_API_KEY`,
  `NJMULE_GLUETUN_API_KEY_FILE` and `/run/secrets/njmule_gluetun_api_key`): polls `/v1/portforward`
  (falling back to legacy `/v1/openvpn/portforwarded` on 404) every 60 seconds along with VPN status
  and public IP, automatically updating TCP and UDP listening ports, triggering `ReachabilityWatch`,
  and reporting status in the Network view and API (`status.gluetun`).
- Opt-in Sonarr/Radarr eD2K bridge (**Options -> Extended -> Sonarr / Radarr bridge**, keys
  `arr.enabled` off by default and `arr.searchWaitSeconds` 3-60 s, default 15 s): exposes a
  qBittorrent Web API v2 subset (`/api/v2/*`) backed by the eD2K download queue (with 40-hex
  zero-padded MD4 info hashes and synthetic magnet URIs) and a Torznab indexer (`/torznab/api`)
  backed by live eD2K/Kad searches, authenticated in constant time against the REST API token.
- Synology DSM 7 package for 64-bit ARM (`armv8` / `aarch64`) NAS models
  (`njmule-<version>-synology-aarch64.spk`), built around the static musl arm64 executable.
- Multi-buddy Kad serving, parallel buddy dialling, and persistent buddy offers (`kadbuddies.dat`):
  - Open Kad nodes can serve multiple firewalled peers simultaneously (configurable via
    `kad.maxServedBuddies` under **Options → Connection → Limits**, `0` = automatic 4–128 slots by
    upload capacity, capped at one tenth of `net.maxConnections`, at most 1 buddy per IP), with a
    64 KiB/min relay byte budget per buddy, per-sender callback throttling, 30-minute cool-off for
    silent links, and scaled `CALLBACK_REQ` flood limits.
  - Firewalled Kad nodes now retry buddy searches every 10 minutes with up to 20 requests, use
    fresh random targets after the initial `~KadID` lookup, dial all offers in parallel (skipping
    failed candidates for 1 hour), remember recent offers and firewall verdicts in `kadbuddies.dat`
    (contacting up to 5 immediately on connect when the previous session ended firewalled), and
    mirror relay rate limits on the requester side (`BuddyRelayBudget`).
  - `KadInfo` API and Kad view report `buddiesServed` and `buddiesLimit`.
- Automatic LowID-to-HighID reachability watch (**Options → Connection → Network → Recheck
  reachability automatically while firewalled**, key `net.reachabilityWatch`, off by default):
  while LowID or Kad firewalled, schedules progressive rechecks (2, 10, 30, 60 min) and acts on
  live reachability evidence (Kad opening, public inbound IPv4 peers, open port test), promoting
  eD2K sessions via `RECHECKFIREWALL` (`0x27`) when the server supports it or via rate-limited
  reconnect with exponential backoff.
- DNS over HTTPS (RFC 8484) behind a proxy (**Options → Proxy → Resolve host names via DNS over
  HTTPS**, keys `proxy.dohEnabled` and `proxy.dohUrl`, defaulting to `https://1.1.1.1/dns-query`):
  routes auxiliary host lookups (dynamic eD2K servers, ed2k link source hosts and web list host
  checks) over the configured proxy without leaking to the system resolver, while leaving local
  and LAN names unaffected.
- Hashing disk load limiter (`files.hashingDiskLoad`, 10–100%, default 100%) under
  **Options → Directories → Shared Files**: measures blocking read time per storage volume and
  inserts proportional pauses (accumulating at least 20 ms, capped at 2 s and interrupted
  immediately on shutdown) so hashing large libraries on HDDs or NAS volumes does not saturate the
  disk.
- Behavioral transfer guards: per-user-hash `FruitlessSessionLedger` pauses (3 min) and then
  quarantines (4 h) peers whose download slots end with less than a block delivered without
  affecting other peers behind the same NAT, and `RepeatChunkGuard` tracks full part deliveries
  per `(user_hash, file_hash)` pair (bounded LRU, 12 h window) to block peers re-requesting a part
  already delivered twice in full.
- Endgame source trimming (`endgame_trim`): once a download enters its final stretch (at most
  3 blocks left, 99.9% complete, or under 30 s remaining), incomplete sources, sources at least
  5x slower than the fastest complete source (after a 10 s settling grace period), and excess
  sources beyond the remaining blocks are released cleanly so the fastest complete sources finish
  without tail stalls.
- Kad lookup action packets (`PUBLISH_*_REQ`, `SEARCH_*_REQ`, `FINDBUDDY_REQ`) now echo the UDP
  verify key carried by `KADEMLIA2_RES` on lookup-owned contacts without mutating routing-table
  entries, and inbound `FIREWALLED2_REQ` requests without a valid receiver key are rejected
  (unkeyed outbound `FIREWALLED2_REQ` probes are skipped too).
- Kad outbound per-IP flood guard (`OutboundGuard`): mirrors remote Kad rate limits so heavy
  publishing and routing maintenance do not trigger 2-hour bans, while reserving lookup capacity
  for user searches and downloads.
- Kad local outage detection (`NetworkWatch`): distinguishes a local uplink drop or system sleep
  from contacts disappearing, keeping routing-table contacts alive and undoing unanswered checks
  started during the silence until network traffic returns.

### Changed

- **Search**: moved the **Stop** and **More results** buttons from the tab strip into the results
  bar beside the result count, styling **Stop** with the theme's danger tint while a search runs.
- Notification web hooks (`notify.webhookUrl`) now allow `http://` for loopback destinations
  (`localhost`, `*.localhost`, `127.0.0.0/8`, `[::1]`) while keeping `https://` mandatory for all
  other hosts; loopback web hooks connect directly so they keep working when a proxy or network
  interface binding is configured (#472).
- Shared folders in the **Shared Files** tree now start collapsed, compute per-folder file counts
  in a single pass, and virtualize the folder list so large libraries (tens of thousands of files)
  open and collapse without freezing the interface (#451).

### Fixed

- Automatic upload slot control with no explicit upload limit (`limits.uploadKiBps = 0`) now sizes
  slots from the configured upload line capacity and live upload rate (up to 100 slots) instead of
  capping at 10 slots, and upload slots now pipeline pending block reads immediately instead of
  stalling for a 100 ms tick between blocks (#471).
- MiniMule now counts the completed downloads currently in the transfers list (resetting to 0 when
  completed downloads are cleared, and falling back to the session count only when **Auto clear
  completed downloads** is enabled) (#473).
- Excessive memory usage and unresponsiveness with large shared file libraries (30,000+ files):
  `known2_64.met` AICH block hashes are now indexed by file offset on disk, appended incrementally,
  and loaded on demand instead of being kept wholly in RAM; `SharedFiles` avoids duplicating part
  hashes per path, streams `known.met` on save, and eliminates an O(N²) scan when redating known
  records; Kad keyword-cache invalidation is coalesced during hashing batches, and `GET /shared`
  serializes directly without building an intermediate JSON value tree (#450).
- **About njMule** now shows the engine version (and copies clean version details in minimal
  containers without `/etc/os-release`): the API root now accepts `/api/v1/` in addition to
  `/api/v1` (#451).
- Adding a download for a file already shared locally is now rejected by the engine instead of
  starting a duplicate download: batch `POST /api/v1/downloads` calls (including pasting link lists)
  skip already-shared files while adding new ones, `POST /api/v1/searches/{id}/download` returns
  `409 Conflict`, and the UI prevents re-downloading shared files from **Add downloads** and
  **Search** (#451).

## [0.9.0] - 2026-12-13

### Added

- Save Upload Queue Waiting Time (`upload.saveWaitTime`, enabled by default under Options ->
  Connection -> Limits): preserves queued peers' accumulated waiting times across restarts and
  brief disconnections (12-hour TTL, 24-hour cap, no offline accumulation) in a dedicated
  `upload_wait_times.dat` file so `clients.met` stays standard-compatible; SecureIdent-verified
  peers keep their wait across IP changes while unsecured peers are bound to their IP (#381).
- Option **Auto clear completed downloads** (`download.autoClearCompleted`, imported from eMule's
  `AutoClearCompleted`) under **Options → Directories → Downloads** to remove downloads from the
  list automatically once they finish while keeping the files in the incoming folder (#384).
- Static headless Linux archive for arm64 (`njmule-<version>-linux-arm64-static.tar.xz`), linked
  with musl so it needs no system C library.
- Shared-file exclusion filter (**Options → Directories → Shared Files → Exclude from sharing**,
  key `share.exclude`): one file name or glob pattern per line (`*`, `?`, `.ext` shorthand, `#`
  comments, case-insensitive) applied across all shared folders including Incoming, skipping
  matching files before hashing and rescanning immediately on change (#388).

### Changed

- The `linux/arm64` Docker image now runs the static musl executable on `scratch` (matching
  `linux/amd64`), removing the Debian distroless base layer.

### Fixed

- Kad no longer connects automatically at startup when **Autoconnect on startup** (`net.autoConnect`)
  is disabled.
- The engine no longer freezes or stalls downloads and the web/desktop UI while hashing large
  libraries or after hours of operation: `known.met`, `known2_64.met` (now streamed without a large
  buffer), `clients.met`, and Kad periodic saves run off the network task with debouncing during
  hashing, malformed peer packets no longer trigger synchronous disk flushes, shared-list browsing
  and server/Kad file publishing avoid repeated full-library clones, and UI polling no longer queues
  overlapping requests or reloads `/shared` on every hashed file.
- Linux `.deb`, `.rpm` and `.tar.xz` packages (x64 and arm64) are now built on Debian 12
  (Bookworm, glibc 2.36) instead of Ubuntu 24.04 (glibc 2.39), fixing startup on Debian 12 and
  Raspberry Pi OS Bookworm systems (#383).
- Recovered or salvaged `known.met` files are now marked dirty so they are rewritten promptly,
  files whose size changes without an mtime change during hashing are rescanned instead of recorded
  inconsistently, and `DEBUG` logs now report why shared files are queued for hashing.

## [0.8.0] - 2026-12-10

### Added

- Linux system tray icon (notification area) via the freedesktop/KDE StatusNotifierItem and
  dbusmenu D-Bus protocols (no `libayatana-appindicator` library needed, works natively and inside
  Flatpak) with live rates tooltip, localised menu (Show njMule, MiniMule, Full speed, Slow down,
  Connect/Disconnect, Options, Quit), click-to-toggle, and automatic fallback when the desktop has
  no tray host.

## [0.7.0] - 2026-12-10

### Added

- Self-hosted Linux Flatpak bundles (`njmule-<version>-linux-x64.flatpak` and
  `njmule-<version>-linux-arm64.flatpak`) built offline against the GNOME 51 Flatpak runtime, with
  `flatpak` update-check awareness (`flatpak install --user`) and `FLATPAK_ID` window matching.

## [0.6.0] - 2026-12-09

### Added

- Category selector above the search results (when categories are defined) so downloads started from
  a search — by double-click, Enter, the Download button or the context menu — join the chosen
  category directly, and an optional `category` field on `POST /api/v1/searches/{id}/download`.

### Fixed

- Search result column visibility is now shared across all search tabs and kept across new searches
  and restarts once customised, instead of being reset by automatic media columns or overwritten by
  other open tabs.
- The table column chooser menu now stays open while toggling multiple columns and prevents hiding
  the last visible column.
- `POST /api/v1/downloads` now honours the `category` field instead of ignoring it when adding eD2K
  links.

## [0.5.4] - 2026-12-08

### Added

- User log entries for shared folder scans and hashing progress (known files found, current file and
  count while hashing, completion summary, and scan or hashing errors) plus a live hashing indicator
  on the **Shared Files** screen and in `GET /api/v1/status`.
- Server-side folder browser (`GET /api/v1/folders/browse`) so **Browse…** and **Share a folder**
  work in the web interface (Docker, NAS, headless) and in remote desktop connections.

## [0.5.3] - 2026-12-08

### Added

- Configurable upload slot controls under **Options → Bandwidth**: a maximum number of simultaneous
  upload slots (`upload.maxSlots`) and a per-slot upload speed (`upload.slotSpeedKiBps`), while
  always respecting the overall upload limit.

### Fixed

- Upload rates now update packet by packet instead of jumping between `0 KB/s` and `36 KB/s` as
  each 180 KB block completes.
- The upload speed limit now carries packet overshoot across ticks instead of exceeding the
  configured limit, and upload slots advance strictly in round-robin order.
- Upload slots now return to the queue after sending about one part while other clients wait, even
  when the downloading client keeps block requests pipelined.

## [0.5.2] - 2026-12-07

### Added

- On Windows and Linux, Ctrl+Q quits the desktop app, asking first as closing the window does; the
  keyboard shortcuts (F1) list it.

### Fixed

- On Linux, the window now goes by its desktop entry (`org.njmule.njMule`), so docks, task bars and
  window switchers show its name and icon.

## [0.5.1] - 2026-11-29

### Fixed

- On Windows, updating the installed njMule from 0.4.0 to 0.5.0 removed `njmule.exe`, so njMule
  could not start afterwards. The program now carries its version again, and the next update
  installs it. Copies already updated to 0.5.0 cannot update themselves: install the new version
  by hand.
- On Windows, njMule no longer needs the Visual C++ Redistributable: without it, the engine did not
  start.

## [0.5.0] - 2026-11-26

### Changed

- njMule's engine is now written in Rust instead of Java: smaller packages, faster startup, and
  lower memory use, with the same profile format, desktop app, web interface, and eD2K/Kad network
  behaviour.
- On Windows, network interfaces in **Options → Connection** now show the names Windows gives them
  (for example *Wi-Fi* or *Ethernet*) rather than generated names such as `wlan1` or `eth3`. A
  profile bound to a generated name stays offline until the interface is picked again.

## [0.4.0] - 2026-11-20

### Changed

- njMule now keeps itself up to date by default: it downloads each new version in the background,
  checks its signature and installs it when you close njMule, where it can replace its own files.
  **Options → General → Updates** turns it off (*At each start and every day* only tells of a new
  version). A configuration still on the former default, which only told, moves to it once.

### Fixed

- On a Synology NAS njMule no longer downloads a new version by itself: the Package Center installs
  it from your computer, so it only tells of it.
- A connection through routers over uTP no longer stalls for minutes, or breaks, after losing many
  packets in a row: what the other side did not acknowledge is sent again at once, as fast as the
  connection allows.

### Security

- The web interface no longer remembers every missing file a browser asks for: anyone who could
  reach its port, even before logging in, could fill njMule's memory with made-up names.

## [0.3.3] - 2026-11-08

### Fixed

- The window no longer stays empty while njMule starts: it says *Starting njMule…* until the
  interface shows, and why when njMule or its interface cannot start.

## [0.3.2] - 2026-11-07

### Changed

- njMule now stands for New Jack Mule (a jack is the male donkey, a mule's sire) instead of Next
  generation Java Mule: in the About window, the packages' descriptions, the README and the user
  guide.
- The log tells which ports njMule removed from the router when it stops, and which the router
  kept.

### Fixed

- A router that misses njMule's UPnP search no longer leaves you on a LowID for the whole session:
  the search is sent three times, and while no router answers njMule looks again after 1, 2, 4…
  minutes (at most every 30), then logs in to the server again once the ports are forwarded.
- The remote-control API's document lets the schedule's active rule be null, as the API answers
  when no rule applies; clients generated from the document no longer reject that answer.
- An eD2K link naming a source by an IPv6 address with a zone id (`[fe80::1%eth0]:4662`) keeps its
  other sources and is no longer refused on machines without that interface: the source is dropped.
- The banner for others not reaching you (LowID) no longer asks to turn on UPnP when it is already
  on: it points to the router's UPnP when the router did not open the port, and to the firewall or
  a second router when the router forwards it.

## [0.3.1] - 2026-11-03

### Fixed

- Uninstalling closes njMule if it still runs, once it has saved its state, rather than leaving it
  running: the Windows installer, the macOS disk image's Uninstall njMule (which asked to quit it
  first) and the removal of the deb and rpm packages.

## [0.3.0] - 2026-11-01

### Added

- Delete takes the search highlighted out of the list of the searches typed before.

### Fixed

- The web interface frees its port as soon as it stops: changing its settings no longer fails, now
  and then, to start it again on the same port.
- Kad whose UDP port another program holds at start tries the port again every 10 seconds and
  starts once it is free, with a banner saying so, rather than staying off until started by hand.
- The browser's own suggestions, or the desktop window's, no longer cover the searches typed before,
  the command palette's list or the boxes of the messages.
- The Type column of the search results and of a client's shared files names the type in the
  interface's language, such as Archive or Program, rather than the network's code (`Pro`).
- The Stop icon is a filled square, as on a player: the empty one looked like a check box.
- More results, as the search's More button is now called in every language, is enabled only while
  the server holds more results, rather than doing nothing when pressed; a search that waits for
  them no longer shows as running.

## [0.2.0] - 2026-11-01

### Added

- One interface for the desktop app and the web interface (`njmule-ui`, Vue 3 and TypeScript), which
  reaches njMule only through its remote-control API, and a desktop window for it built with Tauri 2
  (`njmule-desktop`) that starts the native engine.
- In that interface: the program's own icon beside every file name in the desktop window, Ctrl+V to
  add the eD2K links on the clipboard in Transfers, Enter to download the search results chosen, the
  downloads reordered by dragging them, Browse for the preview player and the event programs, and the
  flag and code of each source's country under an opened download.
- The remote-control API answers what the interface needs: the folders and network interfaces of
  njMule's computer, the check of a folder and of a search, the defaults of the preferences and
  whether each password is set, the first start's questions, the web interface's settings and API
  token for the desktop window, the data of a download for a player, server.met and nodes.dat files
  sent from a browser, the country of servers and Kad contacts, the searches and server list
  addresses typed in the eMule imported, and, for the desktop window, the ed2k links and the start
  at login of njMule's computer.
- `--webui-guest-password-file` and `--webui-no-guest` set or remove the web interface's guest on a
  headless njMule, and the Synology wizard and the Docker Compose file offer a guest password.

### Changed

- The desktop packages carry the new desktop window in place of the JavaFX app, beside the headless
  engine, which is also the command line: the MSI, the deb, rpm and tar archives and the macOS app.
  The window shows the interface in the system's web view: WebView2 on Windows, WebKit on macOS,
  and WebKitGTK 4.1, which the deb and rpm packages depend on, on Linux.
- The web interface is the desktop app's interface in the browser: the same screens, menus, dialogs
  and colours, with the browser's ways for what needs njMule's computer, such as folders typed.
- The country of other clients, servers and Kad contacts is shown by default (`geo.countries`); its
  database is fetched as soon as the option is on.
- Changed from the desktop window, the web interface follows its settings at once, without a
  restart.
- The browser only shows the web interface's own settings: its host names and the guest password
  are set, like the rest, in the desktop app on njMule's computer.

### Removed

- The JavaFX desktop app and the former browser app of the web interface, which the one interface
  replaces, with their native build and their dependencies (OpenJFX, AtlantaFX, RichTextFX).

## [0.1.3] - 2026-10-31

### Fixed

- The desktop app's Updates window shows the note on what the check sends above its buttons, as a
  readable paragraph, and is as wide as the buttons need, in every language.
- Firewalled on Kad with a LowID, njMule keeps the firewalled Kad sources that have a buddy and take
  uTP, and meets them through the routers, instead of leaving them out before the rendezvous.

## [0.1.2] - 2026-10-27

0.1.1 was tagged but its packages were never released, only its Docker image: the Windows service
did not stop cleanly when uninstalled (see Fixed). This version carries the changes of 0.1.1 too.

### Added

- The notes of each release link VirusTotal's report of every package.

### Fixed

- `njmule --service=uninstall` stops the Windows service before it takes its account's rights away,
  so that njMule saves and stops, instead of being ended a minute later without saving.

## [0.1.1] - 2026-10-27

### Added

- A documentation website (`website/`, Docusaurus) for GitHub Pages: a user guide for the desktop
  app, the web interface and servers, a developer guide and the remote-control API's reference, in
  the brand's colours, with screenshots taken by the build; its text is under CC BY-SA 4.0.

### Fixed

- With `--webui-password-file` at each start, as in the Docker image, only the password is set
  again: LAN access, host names, trusted proxies and the API keep their saved values, such as the
  host names added in the browser, unless the command line gives them.
- `njmule --service=install` takes `--webui-lan` and the other web interface options without a
  password option, keeping the service's password, and restarts a service that runs so that it
  takes them; the MSI's `NJMULE_WEBUI_LAN=1` opens the service's web interface to the network.
- The update panel of the web interface offers *Download and install* where njMule installs itself,
  tells how to install the new version for each kind of installation (the package manager's
  command, the Docker image to pull, the Synology Package Center) and no longer offers a download
  that cannot work.
- Kad tells that clients reach us through the routers (uTP, QUIC) only where we take such
  connections, no longer with obfuscation required, and follows a change of obfuscation or proxy
  without a restart.
- A Kad search no longer drops every result when the complete sources filter is set: Kad counts
  none, so the filter is left out there; the filters' note says so instead of claiming that Kad
  ignores size and type.
- A download waiting for disk space offers to pause instead of a resume that did nothing, and its
  note says that it goes on by itself once there is room.
- A part found corrupt is told in the app's log too, not only in the log file.
- The dialog that adds links finds them inside other text too, as it says, and its paused box wins
  over the option that adds downloads paused; the remote-control API takes `paused` when it adds
  downloads.
- A desktop window on a remote njMule marks spam through it, tells that a preview and the folders
  of the other njMule are on its own computer instead of opening this computer's, and turns *Open
  Folder* and *Open Incoming Folder* off.
- A desktop app started while a headless njMule runs on the same profile says that the links went
  to it, instead of closing without a word.
- `njmule --restore-links`, which the Windows uninstaller runs and now the macOS one too, also
  turns the start at login off; `njmule --remove-profile` does both before it deletes the profile,
  which keeps the program the ed2k links go back to. A Linux start at login whose program was
  removed is skipped.
- The import no longer copies eMule files njMule does not read (`statistics.ini`,
  `AC_BootstrapIPs.dat`, `AC_IPFilterUpdateURLs.dat`), and the first start no longer says that it
  takes eMule's statistics over.
- On Windows the completed downloads go to the Downloads folder where the user moved it.
- The *Ports* card tells what the router answered through UPnP instead of whether UPnP is on, and
  the UDP port while Kad runs, which listens on it; the port test is *Test Ports* everywhere.
- In the options of the desktop app a long name wraps instead of running under its control, and each
  row of the *Proxy* and *Notifications* pages is marked and reset by what it shows, no longer by the
  whole page.
- The options of the web interface name the proxy's port, user and password and the mail password
  as such, without a placeholder in the text; its sign-in page names the password field in sight.
- On a phone the details of a download in the web interface show only once one is chosen, after the
  list instead of over it.
- The smileys `:-p`, `:-O`, `:-o`, `:-|` and `:-*` show as emoji too.
- The macOS app carries the license and the notices, as the other packages do.

### Removed

- The *Use secure identification* and *Use the credit system* switches: njMule always uses both and
  never read them. Their keys stay in `njmule.properties`.

### Security

- The profile of the Windows service, `%ProgramData%\njMule`, is closed to the other users of the
  computer before its web interface password is written; a service installed before gets it at its
  next `njmule --service=install`.
- `njmule.properties`, which holds the proxy and mail passwords, and its backup are readable by
  their owner only on Linux and macOS.
- Our public IPv6 address is no longer told to other clients and to Kad while a proxy carries the
  connections.
- E-mail and web hook notifications go through the proxy of the preferences and from the network
  interface chosen, and are not sent while that interface is gone.

## [0.1.0] - 2026-10-26

The first release of njMule, a new client for the eD2K and Kad networks written in Java 25, which
works with eMule and the other clients of the network.

### Added

#### eD2K

- Servers kept in `server.met`, starting from the list shipped with njMule and updated from
  `server.met` addresses: static servers, priorities, ping times, file limits and versions, names
  asked for over UDP, dead servers dropped after failed attempts. Login with a HighID or a LowID,
  plain or obfuscated, two servers tried at once, a lost connection replaced at once, and connection
  at start.
- Searches on the connected server, on every known server over UDP (encrypted where the server
  takes it) and on Kad, or picked automatically, with eMule's parameters (type, size, availability,
  complete sources, extension). Results are merged by hash with every name their sources give, their
  media details and the AICH root Kad tells, show what we did with them (downloading, shared,
  downloaded, cancelled) and lead to related files where the server supports it.
- A spam filter for search results that learns from the files marked as spam (their names, similar
  names, size and the servers that gave them), kept in eMule's `SearchSpam.met`; the search tabs
  left open come back at the next start (`StoredSearches.met`) and the words searched are offered
  again.
- Clients: a hello naming njMule and its version, secure identification (RSA-384) and credits in
  `clients.met`, source exchange (versions 1 to 4), re-asks over UDP, A4AF sources moved between
  downloads by themselves or by hand, the shared files of a client browsed (ours shown to everybody,
  friends or nobody), file comments and ratings, and chat with CAPTCHA, a friends list, the friend
  slot and spam filters.

#### Kad 2

- A Kad 2 node: routing table, iterative lookups, keyword, source and note searches and publishes,
  and an index of what others publish to us, kept across restarts; publishing spares loaded nodes
  and takes turns between keywords.
- TCP and UDP firewall checks. Firewalled, njMule takes a buddy and is called back through it, or
  directly over UDP; open, it serves a firewalled node as its buddy.
- Joining from the contacts shipped with njMule, a `nodes.dat` from an address or a file, a known
  node or the Kad clients met over eD2K; the status bar estimates the users and files of the
  network.
- Lookups trust no single node: a node must prove its id at its address, and a contact only one node
  tells of is asked last.

#### Downloads

- Part files in eMule's `.part.met` format: the rarest parts first, parts already begun preferred,
  every part checked against its hash, bad blocks repaired from AICH recovery data or as soon as the
  bad block comes again, sources that send corrupt data banned, and an endgame that asks the last
  blocks of more than one source.
- Sources from links, from the connected server and the others over UDP, from Kad, source exchange
  and by hand, at IPv4 or IPv6 addresses; the best ones are remembered across restarts, and each
  shows what it does as a coloured dot.
- Priorities (Low, Normal, High, Auto), categories with an incoming folder, a tint and name patterns
  of their own, pause, stop and resume, a paused download started when another ends, new downloads
  paused if asked, downloads that wait while the temp disk is short of space, preview with the first
  and last parts first, and file names taken from the sources, tidied or typed.
- Cancelling asks first and can be undone; completed downloads stay listed until cleared; downloads
  that receive nothing for a number of days can be deleted by themselves (off by default).
- ed2k links pasted, dropped on the window, given on the command line, opened in a browser or
  copied in another program (off by default) become downloads, shown first when several come at
  once or one is known already.

#### Uploads and sharing

- Shared folders, with their subfolders if asked, watched for new and changed files and hashed once
  into `known.met` and `known2_64.met`. Personal and system folders and the files other programs
  keep beside their work are never shared, and sharing a drive or a personal folder asks first.
- An upload queue scored by waiting time, credits and file priority (Very low to Release, or Auto),
  slots by the upload limit, compression only where it helps, bans for clients that ask too often
  or abuse their slots, and statistics for each shared file.

#### Connections

- IPv6 alongside IPv4: our IPv6 address in the hello, the Kad publishes and source exchange,
  sources reached directly over IPv6, and the router's IPv6 firewall opened to our ports.
- Firewalled clients connect to each other through their routers, over QUIC (TLS 1.3) or uTP.
- Port forwarding with UPnP, NAT-PMP or PCP, and a port test through the server and Kad nodes; new
  ports apply without a restart.
- SOCKS 4/5 and HTTP CONNECT proxies, with UDP through a SOCKS 5 relay, and binding to one network
  interface, such as a VPN, which keeps njMule offline while it is gone.
- An IP filter from `ipfilter.dat`, PeerGuardian or P2B files, with levels, a whitelist and up to 16
  lists updated from the web; LAN addresses are left out unless allowed.
- A weekly scheduler for the speed limits, the connections and the categories.

#### Coming from eMule

- Import of an eMule profile, which is only read: preferences, servers, Kad contacts, known files,
  shared folders, categories, the IP filter, friends, comments, spam marks and open searches, each
  file checked first and a manifest kept of what became of it; on request the identity (user hash,
  credits, Kad id) and copies of the unfinished downloads. Offered at the first start when an eMule
  is found, and from the desktop and web apps and `njmule --import-emule` (with `--dry-run`).
- eMule's files read and written as eMule does: `server.met`, `known.met`, `.part.met`,
  `clients.met`, `emfriends.met`, `nodes.dat`, `StoredSearches.met`, `SearchSpam.met` and the
  others.

#### Desktop app

- A JavaFX app with AtlantaFX themes (Nord light or dark by default, following the system), the
  system's colours under Windows high contrast, text and marks held to WCAG AA contrast in every
  theme, and its controls named for screen readers; its own line icons and Manrope titles.
- 36 languages with eMule's translations, mirrored for Arabic, Persian and Hebrew, with the sizes,
  rates and durations in each language's units.
- A sidebar of places and a top bar with the rates, the state of eD2K and Kad and a command
  palette (Ctrl+K) that also searches the network or takes eD2K links: transfers with chips,
  sources under each download and a details pane; searches in tabs with filters; shared files by
  folder; conversations and friends; the network with its servers, Kad, log and our info;
  statistics; options on thirteen pages with a search.
- A first-start wizard, an icon in the Windows notification area with a small status window and
  speed sliders, the ed2k link handler on Windows, Linux and macOS, start at login and keeping the
  computer awake while files are transferred (both off by default), and a window onto another
  njMule, on a NAS or a server, through its API.

#### Web interface

- The desktop app in the browser (Vue 3, Element Plus), in its 36 languages and with a layout for
  phones: transfers, searches, shared files, messages, network, statistics, settings and the import.
- Behind a password (PBKDF2) with session cookies, form tokens, origin and host checks, a login
  lockout and a strict Content-Security-Policy; on this computer only unless asked, answering to the
  host names listed and through reverse proxies, also under a path, and to a guest with a password
  of its own who can only look.

#### Remote control and command line

- A JSON API under `/api/v1` with the engine's events as server-sent events, behind a token,
  described by an OpenAPI 3.2 document that also routes and checks every request.
- `njmule` runs the engine headless or does one task (search, download, share, hash, import, exit
  the running njMule, look for updates), and `njmule --remote` drives a running njMule, here or on
  another computer.

#### Statistics and notifications

- Rates over the last ten minutes, hour or day, session and all-time totals with the protocol's
  overhead, a tree of every figure, the history of the clients met (90 days) and, optionally, the
  country and flag of each client (IP Geolocation by DB-IP).
- A completed or failed download, a chat message or a temp disk short of space, told by e-mail
  (always encrypted), a web hook (ntfy, Gotify), a program of the user's or a sound (off by
  default).

#### Packages and updates

- Native executables that need no Java: for Windows an MSI, per user or for every user with the
  Windows service, and a zip (arm64 through emulation); for Linux x64 and arm64 deb and rpm packages
  with a systemd user unit and archives, and a static headless executable for any x64 Linux; for
  macOS a disk image for Apple silicon; a Docker image for amd64 and arm64; a Synology DSM 7
  package. A `portable.flag` file keeps the data beside the programs.
- Uninstalling can delete the profile too; the completed downloads always stay.
- njMule tells when a new version is out, and downloads and installs it where it may replace
  itself, trusting only update information signed with a key built into it; each release carries a
  signed `SHA256SUMS`, build attestations and a CycloneDX bill of materials.
- The configuration is backed up as a dated zip at each exit and once a day.

#### Security and robustness

- Size-limited parsers for everything read from the network and from disk, bounded send queues, and
  crash-safe saves that never leave a file missing or half written.
- Abuse held back: limits on the connections of an address and on new connections, bans for
  clients that ask too often, hold idle slots, send corrupt data or claim another client's identity,
  and credits, slots and the friend slot bound to the proven identity.
- Names from the network lose their control characters and direction overrides, file names are made
  safe for every file system, and the files holding keys and settings are readable by their owner
  only (Linux and macOS).

#### For contributors

- A Gradle build with locked and verified dependencies, Spotless, Checkstyle, Error Prone, SpotBugs
  and JaCoCo; golden vectors from an independent implementation, property-based tests, a test kit of
  fake servers and peers, JMH benchmarks, and REUSE-compliant licensing.
