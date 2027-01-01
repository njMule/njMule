UX & runtime tuning improvements:
- **Mass rename** dialog (`MassRenameDialog.vue`, `mass-rename.ts`) for batch-renaming shared
  files and unfinished downloads with prefix/suffix, plain/regex find-and-replace, separator
  cleanup, case transforms, sequential numbering, live preview and collision checks.
- **Similar file name lookup** (`files/similar_names.rs`, trigram Dice + containment) exposed at
  `GET /api/v1/files/similar`.
- **Desktop taskbar / Dock progress bar** wired through Tauri's native window progress API while
  downloads are active (Windows `ITaskbarList3`, macOS Dock, Linux D-Bus launcher).
- **Dynamic TCP send-buffer sizer** (`net/send_buffer_sizer.rs`, `SO_SNDBUF` up to 8 MiB via
  `socket2::SockRef`) and lightweight **`HeartbeatWatchdog`** stall detector.
