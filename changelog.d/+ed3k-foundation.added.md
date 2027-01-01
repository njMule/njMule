Opt-in `ed3k` wire version 1 foundation (`njmule-engine/src/ed3k/`, pure-Rust, disabled by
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
