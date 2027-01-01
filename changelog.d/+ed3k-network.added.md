Experimental support for the **ed3k network** (wire version 1, off by default), in pure Rust:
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
