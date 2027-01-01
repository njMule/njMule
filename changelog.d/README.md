<!--
SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
# Changes not released yet

Each change that users will notice adds one file here, in its own pull request, instead of a line in
`CHANGELOG.md`: two pull requests then never touch the same lines. A release gathers the files in
`CHANGELOG.md` and deletes them, with [towncrier](https://towncrier.readthedocs.io/).

## Name

| Name | For |
|---|---|
| `<issue>.<type>.md` | a change that closes an issue, as `501.changed.md`; the entry gets its number, `(#501)` |
| `+<short-name>.<type>.md` | a change without an issue, as `+media-info.added.md` |

`<type>` is `added`, `changed`, `deprecated`, `removed`, `fixed` or `security`. A `security` entry
makes the release a critical update, which njMule's users cannot skip.

A second entry of the same type for an issue is `501.changed.1.md`.

## Text

Only the text of the entry, in Markdown wrapped at about 100 columns: no heading, no leading `-` and
no issue number. Details go in a list below it:

```markdown
Mass rename of shared files and unfinished downloads:
- prefix, suffix and find-and-replace, with a live preview;
- collision checks before anything is renamed.
```

To see the section the files make, without writing anything (on Windows, set `PYTHONUTF8=1` first):

```bash
uvx towncrier==26.9.0 build --draft --version next
```
