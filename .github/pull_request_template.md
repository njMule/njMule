<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later

The PR title must be a Conventional Commits header, e.g. "feat(kad): add routing zone splitting".
-->
## Summary

<!-- What changes and why. Link issues with "Closes #N". -->

## Checklist

- [ ] `cargo test --manifest-path njmule-engine/Cargo.toml --locked` and `cargo xtask ui` pass locally
- [ ] Tests added or updated
- [ ] Commits follow Conventional Commits and are signed off (`git commit -s`)
- [ ] New files carry the SPDX header (or are listed in `REUSE.toml`)
- [ ] Changelog entry added in `changelog.d/`, as its `README.md` says (user-visible changes)
- [ ] No personal data (eMule profiles, user hashes, IPs, captures)

## Security

<!-- Does this touch untrusted input (packets, files, links, web UI)? Which limits/validations? -->

## Interoperability

<!-- For protocol changes: which interop checks against eMule were run? -->
