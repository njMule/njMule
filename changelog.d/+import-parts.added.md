**Import Parts** and size-first **`LocalCopyScan`** (`download/import_parts.rs`,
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
