Pure-Rust **MediaInfo** extractor (`files/media_info.rs`, gated by `ContainerSniffer` with a
strict 2 MiB I/O budget and in-memory cache keyed by `(path, len, mtime)`):
- Extracts container, duration, bitrate, video/audio codecs, resolution, sample rate, channels
  and basic tags (title, artist, album) from MP4/MOV/M4A, Matroska/WebM, AVI, FLAC, WAV, MP3 and
  Ogg (Vorbis/Opus).
- Exposes `GET /api/v1/downloads/{hash}/media` (read-only; allowed for guests) and
  `GET /api/v1/shared/{hash}/media` with OpenAPI schema `MediaInfo`.
- Shows extracted media details in the Transfers **Details** tab and adds **Media info…** to the
  **Shared Files** context menu.
