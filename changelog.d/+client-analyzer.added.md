Opt-in behavioural `ClientAnalyzer` (`upload.clientAnalyzer` under **Options → Connection →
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
