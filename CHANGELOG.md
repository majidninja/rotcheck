# Changelog

All notable changes to rotcheck. Versions follow
[Semantic Versioning](https://semver.org/): from 1.0.0 on, anything listed
under "Stable interface" below only changes in a new major version.

## Unreleased

### Added

- README section "When a file is corrupted" and a man page example: how to
  check a backup copy, restore from it, and why to run `update` afterwards.
- `verify` adds a note when files have a new timestamp but the same content
  (restored from a backup, or copied without timestamps). Until `update`
  records the new timestamps, corruption in those files would be reported as
  `MODIFIED`. The exit code doesn't change; `--quiet` leaves the note out, and
  `--fast` can't tell such files from edited ones.
- README section "Common questions": moving the folder, renamed files,
  hidden files, checking several folders, and why rotcheck can't repair.

### Fixed

- `init` on a folder with one file now says "recorded 1 file", not
  "recorded 1 files".
- The same for the other count messages: "1 of the missing files matches
  .rotcheckignore" (`verify`), "1 of the removed is now ignored" (`update`)
  and the "checked 1 file" progress line.
- Suggested commands such as "run `rotcheck update DIR`" now quote the folder
  (and the `--only` path) when it has spaces, quotes or other characters a
  shell would trip over, so they can be pasted as printed. Plain paths are
  shown as before.
- The README's "When a file is corrupted" steps now look up the recorded
  checksum with a `grep` that matches only that file, not also e.g.
  `scan.png.bak`.

## 1.4.0 - 2026-11-27

### Added

- `-q` as a short form of `--quiet` for `verify` and `update`.

### Fixed

- A manifest or `.rotcheckignore` saved by an editor that adds a UTF-8 byte
  order mark (Notepad on older Windows, for one) now reads normally. Before,
  the manifest was refused with "line 1: expected '<sha256>  <path>'", and
  the first ignore pattern silently matched nothing.

### Changed

- The help text and man page now list the short forms `-h` and `-V`, which
  already worked but were only documented in part.
- `list`, `init`, `verify` and `update` now say plainly when DIR is a file
  ("photo.jpg is a file, not a folder") or doesn't exist ("no such folder"),
  and exit with 2. Before, `verify photo.jpg` complained about a missing
  manifest at `photo.jpg/.rotcheck.sha256`, and `init` on a missing folder
  exited with 1.

## 1.3.0 - 2026-11-11

### Added

- `verify --only PATH`: check just one file or subfolder (relative to the
  checked folder) and skip the rest. Exits with 2 if nothing in the
  manifest or on disk is under `PATH`, so a typo doesn't pass as a clean
  run. `PATH` may also be absolute if it lies inside the checked folder
  (`--only "$PWD/2019"`). An empty `PATH`, one containing `..`, or an
  absolute one outside the folder is a usage error (exit 2) with a message
  saying why, for all commands that take `--only`.
- `update --only PATH`: re-record just one file or subfolder; everything
  else in the manifest is kept exactly as it was. Same typo check as
  `verify --only`.
- `list --only PATH`: list just one file or subfolder. Exits with 2 if
  there's nothing to list under `PATH`.
- `hash -` reads standard input, like `sha256sum -`.
- `list` now rejects unknown options (exit 2) instead of treating them as
  the folder name.
- `hash` rejects unknown options too (exit 2), instead of reporting "no
  such file". `--` ends options, so `hash -- -odd-name` still works.
- `init`, `verify`, `update` and `list` accept `--` to end options too
  (`verify -- -odd-folder`), and reject unknown options starting with a
  single dash, like `-x`, instead of taking them as the folder name.
  `init --bogus` is now a usage error instead of looking for a folder
  called `--bogus`.
- `COMMAND --help` (or `-h`), like `rotcheck verify --help`, prints the
  usage summary instead of failing with "unknown option". A mistyped
  command (`rotcheck verfy --help`) is still reported as unknown (exit 2).

### Fixed

- Building from source works again with Rust 1.85, the minimum version
  stated in `Cargo.toml`. The built-in SHA-256 code had started using a
  standard-library function that only exists from Rust 1.88.
- Piping output into a command that stops reading early, like
  `rotcheck list | head`, no longer crashes with a "Broken pipe" panic
  (exit 101). rotcheck now stops quietly, like `ls` or `sha256sum` do.

### Stable interface

- `--only PATH` for `verify`, `update` and `list` joins the stable flags:
  which paths it accepts, and that it exits with 2 when nothing is under
  `PATH`, stay the same within 1.x.
- `hash -` (read standard input) is stable too.

## 1.2.0 - 2026-10-28

### Packages

- First published release. Each release now comes with static Linux
  binaries, `.deb` and `.rpm` packages for x86_64 and aarch64, and a
  `SHA256SUMS` file.
- A man page, `rotcheck(1)`, installed by the packages.

### Added

- `verify --fast`: compares only each file's size and mtime with the
  manifest, without reading contents. Much quicker, but it can't detect
  corruption; changed files are reported as `MODIFIED` and the summary says
  that contents weren't checked. Entries without size/mtime (plain
  `sha256sum` lists) are still hashed.

### Stable interface

- `verify --fast` joins the stable flags. What it compares (size and
  mtime), and that differences are reported as `MODIFIED` and never as
  `CORRUPTED`, stays the same within 1.x. Its exit codes match `verify`.

## 1.1.0 - 2026-10-26

### Added

- `.rotcheckignore`: a file at the top of the checked folder listing files
  and folders to leave out, one pattern per line (`*` within a name, a
  trailing `/` for folders only). Used by `init`, `update`, `verify` and
  `list`.
- `verify` and `update` say in their summary how many missing files are
  only missing because `.rotcheckignore` now covers them. Report lines are
  unchanged: those files still show as `MISSING`.

### Stable interface

- The `.rotcheckignore` pattern syntax is now part of the stable interface:
  `#` comments, `*` within a name, a pattern without `/` matches a name at
  any depth, one with a `/` inside is anchored to the top folder, a
  trailing `/` means folders only. Later 1.x releases may add syntax, but a
  file that works today keeps meaning the same thing.

## 1.0.0 - 2026-10-23

First stable release. Nothing changed in behaviour since the last 0.1.0
build; this release is the promise that it stays that way.

### Stable interface

- The manifest format, `.rotcheck.sha256` version 1, as written down in
  [FORMAT.md](FORMAT.md). Manifests written by any 1.x rotcheck can be read
  by every later 1.x, and they stay readable by `sha256sum -c`.
- The commands and flags: `hash`, `list`, `init`, `verify` (`--strict`,
  `--quiet`), `update` (`--accept-corrupted`, `--quiet`), `help`,
  `--version`. New commands and flags may be added in 1.x.
- Exit codes: `0` all good, `1` something is corrupted, modified, missing or
  unreadable (or new, with `--strict`), `2` the check couldn't run.
- The report lines of `verify` and `update`: status word, spaces up to
  column 13, then the escaped path. The status words are `CORRUPTED`,
  `MODIFIED`, `MISSING`, `NEW` and `UNREADABLE`. A 1.x release may add new
  status words, so scripts should match the ones they care about rather
  than assume this list is complete.

Not covered: the wording of the summary line, error messages and the
progress counter on stderr.

### What's in it

- `rotcheck hash`: SHA-256 checksums in `sha256sum` format, with a built-in
  SHA-256 (no dependencies at all).
- `rotcheck list`: show which files a manifest would cover.
- `rotcheck init`: record checksums plus size and modification time for a
  folder in `.rotcheck.sha256`.
- `rotcheck verify`: tell corrupted files (content changed, timestamp and
  size didn't) apart from ordinary edits, missing and new files. Also reads
  plain `sha256sum` lists. `--strict` fails on new files, `--quiet` prints
  only what makes it fail.
- `rotcheck update`: accept edits, additions and removals into the manifest,
  but keep corrupted files flagged unless `--accept-corrupted` is given.
  `--quiet` stays silent on success.
- `sha256sum`-style escaping for file names with backslashes, newlines or
  carriage returns, in manifests and in all output.
- Manifest paths that are absolute or contain `..` are refused.
- Manifests with an unknown format version are refused instead of misread.
- A `[n/total]` progress counter on stderr, only when it's a terminal.
- Small release binary (LTO, stripped).
