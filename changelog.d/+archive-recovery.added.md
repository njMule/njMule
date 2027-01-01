Gap-aware archive listing and non-destructive recovery for partial (`.part`) and complete
downloads (pure-Rust, no C `libarchive` dependency):
- Inspects ZIP (Central Directory with gap-aware Local File Header fallback), TAR / `.tar.gz`,
  RAR v4/v5, 7z and ISO 9660 files via `GET /api/v1/downloads/{hash}/archive`.
- Recovers intact entries from ZIP, TAR, RAR and ISO downloads into a freshly reserved
  `<name>-rec.<ext>` copy in the incoming folder via `POST /api/v1/downloads/{hash}/archive/recover`,
  leaving the source `.part` file untouched.
- Adds an **Archive** tab in the Transfers details pane with entry listing, **Encrypted** and
  **Partial** badges, on-demand refresh and **Recover copy** action.
