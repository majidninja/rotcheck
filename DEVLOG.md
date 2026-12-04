# rotcheck dev log

## Idea

rotcheck is an offline CLI that records SHA-256 checksums for a directory tree
and later reports which files are missing, new, modified (mtime changed) or
corrupted (content changed but mtime and size didn't, which points to bit rot).

Design rules:
- Zero crate dependencies (std only). SHA-256 is implemented in-tree.
- Manifest stays readable by `sha256sum -c`: lines like `<hex>  <relative path>`.
  Extra metadata (size, mtime) goes in `#` comment lines or a sidecar, so the
  file still works with standard tools.
- Exit codes are script-friendly: 0 = all good, 1 = problems found, 2 = usage error.

## Roadmap

1. [x] SHA-256 + `rotcheck hash <files>` (sha256sum-compatible output)
2. [x] Recursive directory walk (sorted, skip the manifest itself, don't follow symlinks)
3. [x] Manifest format + `rotcheck init <dir>` writes `<dir>/.rotcheck.sha256`
4. [x] `rotcheck verify <dir>`: missing / new / modified / corrupted report
5. [x] `rotcheck update <dir>`: accept changes
6. [x] Paths with newlines/backslashes (sha256sum's `\` escaping convention)
7. [x] Progress output for big trees, `--quiet` (`--json` dropped, see 2026-10-21)
8. [x] Integration tests with temp dirs; release builds / install docs

## 2026-10-09

- Picked the project and ran `cargo init` (crate `rotcheck`).
- Wrote a std-only SHA-256 (`src/sha256.rs`). Tests cover the NIST vectors
  (empty, "abc", 448-bit message, one million 'a') and incremental-update splits.
- Added `rotcheck hash <FILE>...`. Its output matches `sha256sum` byte for byte.
- Wrote the README and this roadmap.

**Next:** roadmap item 2: a recursive directory walker that returns sorted
relative paths with forward slashes, skips symlinks and the manifest file, and
has tests using a temp dir under `std::env::temp_dir()`.

## 2026-10-10

- Added `src/walk.rs`: recursive walk returning sorted, `/`-separated relative
  paths. Skips symlinks (files and dirs), special files, and `.rotcheck.sha256`
  at the top level only. Non-UTF-8 names are a hard error for now (revisit with
  roadmap item 6).
- Tests use a small self-cleaning `TempDir` helper under `std::env::temp_dir()`.
- Added `rotcheck list [DIR]` to preview what a manifest would cover; README updated.

**Next:** roadmap item 3: `rotcheck init <dir>` writing `<dir>/.rotcheck.sha256`.
Decide where size/mtime go. `#` comment lines (e.g. `# size=123 mtime=1700000000`)
are the idea, but first confirm that `sha256sum -c` really ignores them; if it
doesn't, use a sidecar file. Write the manifest atomically (temp file + rename).

## 2026-10-11

- Checked it: GNU `sha256sum -c --strict` skips `#` lines, so metadata goes in
  comments and no sidecar file is needed.
- Added `src/manifest.rs`. The format is a `# rotcheck manifest v1` header,
  then a `# size=N mtime=SECS` line before each `<hex>  <path>` line. The
  manifest is written atomically (`.tmp` + fsync + rename). `parse` also
  accepts plain `sha256sum` output (`*` binary marker too); those entries get
  size 0 and mtime 0. Paths with `\n`, `\r` or `\` are rejected until item 6.
- Added `rotcheck init [DIR]`. It refuses to overwrite an existing manifest.
  Metadata is read before hashing, so a file written during the hash shows
  up as "modified", not "corrupted".
- Roadmap item 3 done.

**Next:** roadmap item 4: `rotcheck verify [DIR]`. `manifest::parse` is ready
(it has `#[allow(dead_code)]` for now; remove that). Classify each entry:
missing, new (on disk but not in the manifest), modified (hash differs and
size or mtime differs), corrupted (hash differs, size and mtime the same).
Exit with 1 if anything is missing or corrupted. Decide whether "modified" or
"new" should also give exit 1, or need a flag. Possibly also skip a leftover
`.rotcheck.sha256.tmp` in the walker.

## 2026-10-12

- Added `src/verify.rs` and `rotcheck verify [DIR]`. Every manifest entry is
  re-hashed and classified as ok / missing / modified / corrupted /
  unreadable; files on disk that the manifest doesn't list are "new". Same
  hash with a different mtime counts as ok.
- Decisions: exit 1 for corrupted, modified, missing or unreadable. New files
  alone give exit 0 (a live folder gains files all the time). Exit 2 when the
  check can't run at all (no manifest, bad manifest, unreadable folder).
  Entries from a plain `sha256sum` list have no metadata, so a mismatch there
  is always "modified".
- Output: one `STATUS  path` line per non-ok file on stdout, manifest entries
  first, then new files, then a one-line summary.
- The walker now also skips a leftover `.rotcheck.sha256.tmp` at the top level.
- Started roadmap item 8: `tests/cli.rs` runs the real binary on temp dirs
  (5 tests). It uses `File::set_modified` to fake the "same mtime, different
  bytes" case, so it needs Rust 1.75+.
- Not done by hand: the sandbox blocked running the binary from a shell this
  session, so the end-to-end checks are the `tests/cli.rs` ones only.

**Next:** roadmap item 5: `rotcheck update [DIR]`. Rewrite the manifest to
match the disk: add new files, drop missing ones, re-record modified ones.
Speed-up idea: reuse the old hash when size and mtime are unchanged, but that
would silently skip corrupted files, so by default re-hash everything and
*refuse* to accept a corrupted file unless a flag (`--accept-corrupted`?) is
given. Print what changed, reusing `verify::Status`. Small follow-ups: a
`--strict` flag for `verify` (new files give exit 1), and rejecting manifest
paths that are absolute or contain `..` so a hand-edited manifest can't make
rotcheck read outside the folder.

## 2026-10-13

- Added `src/update.rs` and `rotcheck update [--accept-corrupted] [DIR]`.
  It re-hashes everything, then rewrites the manifest (atomically, sorted by
  path): new files added, missing dropped, modified re-recorded. Unchanged
  files get their size/mtime refreshed, which also fills in metadata for
  entries that came from a plain `sha256sum` list.
- Corrupted files keep their old entry unless `--accept-corrupted` is given,
  so `verify` keeps flagging them. Unreadable files keep their old entry too.
  Exit 1 if either kind was left behind, 0 otherwise, 2 if it couldn't run.
- Refactor: `verify::scan` is the shared loop. It hands the caller the
  freshly hashed `Entry` so `update` doesn't read files twice.
  `verify::current_entry` replaces the duplicated meta-then-hash code in
  `init` and `verify`. `load_manifest` in `main.rs` is shared by both commands.
- Tests: 3 unit tests in `update.rs`, 2 more in `tests/cli.rs` (19 unit + 7
  CLI now). As before, the binary was only exercised through `tests/cli.rs`,
  not by hand.
- Not done: no dry-run for `update`; the README tells people to run `verify`
  first. An unreadable *new* file is covered by code but not by a test.

**Next:** harden manifest parsing (small, do first): reject paths that are
absolute or contain `..` / empty components, with a test. They can't be read
today because `scan` only opens paths the walker returned, but a clear error
beats a confusing MISSING. Then `verify --strict` (new files give exit 1).
After that roadmap item 6: `sha256sum`'s backslash escaping (line starts with
`\`, and `\\`, `\n`, `\r` in the name) so odd file names stop blocking `init`.

## 2026-10-14

- Manifest parsing is stricter now: absolute paths and paths with empty, `.`
  or `..` parts are a parse error that names the line (exit 2), not a
  confusing MISSING. A leading `./` is stripped, so a list made with
  `find . -type f -exec sha256sum {} +` works as a manifest.
- Added `verify --strict`: new files also give exit 1.
- Refactor: `split_flags` in `main.rs` handles `--flags` for both `verify`
  and `update` (unknown flag gives exit 2).
- Tests: 2 unit tests in `manifest.rs`, 2 CLI tests (21 unit + 9 CLI).
  README updated (exit codes, `./` and `..` rules).

**Next:** roadmap item 6, `sha256sum`'s backslash escaping. When a name
contains `\`, `\n` or `\r`, sha256sum writes the line with a leading `\` and
escapes them as `\\`, `\n`, `\r`. Do it in `manifest::write_to` and `parse`,
remove `check_path`, and test a round trip plus parsing real
`sha256sum` output for such a name. Watch out: `clean_path` must run on the
*unescaped* path.

## 2026-10-15

- Roadmap item 6 done: the manifest uses `sha256sum`'s escaping. If a name
  contains `\`, `\n` or `\r`, the checksum line starts with `\` and the name
  is written with `\\`, `\n`, `\r`. `parse` reverses it, and `clean_path`
  runs on the *unescaped* name, so `..` can't be hidden behind an escape.
  Any other escape (or a trailing lone `\`) is a parse error. Without the
  leading `\`, a backslash in the name is taken literally, as sha256sum does.
  `check_path` is gone; `init` no longer refuses such names.
- Tests: 4 unit tests in `manifest.rs` (round trip, sha256sum-style lines
  incl. `*` binary marker, literal backslash, bad escapes) and 1 unix-only
  CLI test with real files named `back\slash.txt` and `new<LF>line.txt`
  (24 unit + 10 CLI). README updated.
- Not checked: the sandbox wouldn't let me create odd-named files from the
  shell, so I couldn't compare against real GNU `sha256sum` output. The test
  strings follow the documented coreutils format. Worth checking by hand:
  `sha256sum -c .rotcheck.sha256` in a folder with such a name.

**Next:** rotcheck's own output still prints names raw: `verify`/`update`
status lines, `list` and `hash`. A name with a newline would split a report
line. Use the same escaping there (make `escape_path` `pub`; for `hash`,
match sha256sum exactly with the leading `\`). Then roadmap item 7
(`--quiet`, progress for big trees).

## 2026-10-16

- rotcheck's output now escapes odd names too, so one file is always one
  line. New in `manifest.rs`: `display_path` (escapes `\`, `\n`, `\r` only
  when the name needs it) and `checksum_line` (sha256sum line with the
  leading `\` marker). `write_to` uses `checksum_line`. `hash` prints
  through `checksum_line`, so it matches `sha256sum` for such names.
  `list` and the `verify`/`update` status lines use `display_path` (no
  leading `\` marker there; since every `\` is escaped, the name can still
  be recovered).
- Tests: 1 unit test, and the unix-only CLI odd-names test now also covers
  the verify report (MODIFIED/NEW), `list` and `hash` (25 unit + 10 CLI).
  README updated.
- Note for later: the `rotcheck()` helper in `tests/cli.rs` always adds the
  dir as the last argument, so `hash` tests call the binary directly.

**Next:** roadmap item 7. Start with `--quiet` for `verify` (print only the
problem lines, no summary; or nothing at all, just the exit code?). Pick one
and write it down. Then a simple progress line on stderr for big trees (only
when stderr is a terminal; std has `IsTerminal`).

## 2026-10-17

- Roadmap item 7, part 1: `verify --quiet`. Decision: print only the lines
  that affect the exit code, and no summary line (like `sha256sum -c
  --quiet`). So `NEW` lines show only with `--strict`. A silent run means
  exit 0, which is what cron wants (it mails only when there is output).
  Errors (exit 2) still go to stderr.
- Test: 1 CLI test (new file alone is silent/exit 0, shown with `--strict`,
  missing file shown/exit 1) (25 unit + 11 CLI). README: cron example.

**Next:** progress line on stderr for big trees in `init`/`verify`/`update`
(only when stderr is a terminal, `std::io::IsTerminal`; never with
`--quiet`). Something like `\r[1234/5678] hashing...` redrawn at most a few
times a second, cleared at the end. Maybe `update --quiet` too.

## 2026-10-18

- Roadmap item 7, part 2: progress line. New `src/progress.rs`: a
  `Progress` counter that draws `\r ESC[K rotcheck: ...` on stderr at most
  every 100 ms, only when stderr is a terminal (`std::io::IsTerminal`).
  `clear()` wipes it before each status line so report lines stay clean;
  `Drop` clears it too. `init` knows the total (`hashing [n/total]`);
  `verify`/`update` show `checked n files` (no total up front, since new
  files are only found during the scan). `verify --quiet` disables it.
- Tests: 2 unit tests (line text; disabled counter never draws)
  (27 unit + 11 CLI). README: "Progress" section.
- Not checked: the sandbox blocked `script`, so I couldn't watch it in a
  real pty. Try `rotcheck init` on a big folder by hand.

**Next:** have `verify::scan` tell the caller the total (entries + new
files) before hashing, so verify/update can show `[n/total]` too. Then
maybe `update --quiet`, and look at roadmap item 8.

## 2026-10-19

- Progress now shows `[n/total]` for `verify` and `update` too, not just
  `init`. `verify::scan` (and so `verify`/`update`) takes a new `total`
  callback, called once after the walk and before any hashing, with the
  number of `report` calls to come (unique manifest entries + new files).
- `Progress` keeps its state in `Cell`s and its methods take `&self`, so
  the `total` closure and the `report` closure can both borrow it. New
  `Progress::set_total`.
- Tests: `verify_reports_every_kind` checks the announced total equals the
  number of reports; the disabled-counter test covers `set_total`
  (27 unit + 11 CLI). README's "Progress" section already described this.

**Next:** `update --quiet` (print nothing on success, for scripts), then
roadmap item 8: release build notes / install docs (`cargo install --path .`,
static musl build?), and decide whether `--json` (item 7) is worth it.

## 2026-10-20

- `update --quiet`, matching `verify --quiet`: no progress line, no summary,
  and only the status lines that affect the exit code (`CORRUPTED` unless
  `--accept-corrupted`, and `UNREADABLE`). The stderr hint about corrupted
  files still shows, since it only appears on failure. So a silent
  `update --quiet` means the manifest now matches the folder.
- Test: 1 CLI test (added + removed files: no output, exit 0, then
  `verify` is clean) (27 unit + 12 CLI). README and `help` text updated.

**Next:** roadmap item 8: install docs (`cargo install --path .`, maybe a
static musl build note), and decide whether `--json` output (item 7) is
worth it or should be dropped from the roadmap.

## 2026-10-21

- Roadmap item 8: `[profile.release]` with `lto`, `codegen-units = 1`,
  `strip`. Release binary is about 390 KB on Linux.
- README "Install": what `cargo install --path .` does, building offline,
  copying the single binary next to an archive, `cargo uninstall`. I left
  out a musl/static build note because I couldn't test it here.
- Decided against `--json`. The report lines are already one file per line
  with a fixed layout (status padded to 10, two spaces, escaped path at
  column 13), which `grep`/`cut` handle fine. A JSON format would be a
  second format to keep stable. README now has "Using the output in
  scripts", which promises this layout.
- Test: `report_paths_start_at_column_13` checks the `cut -c13-` recipe
  from the README (27 unit + 13 CLI).
- Roadmap items 7 and 8 are done, so the original roadmap is finished.

**Next:** pick the next round of work. Ideas: `rotcheck verify --since`
or a way to skip hashing files whose size/mtime changed (faster "quick"
check)? Excluding paths (`.rotcheck-ignore`)? Releasing 1.0 with a
CHANGELOG and a written-down manifest format spec (FORMAT.md) so the format
is clearly stable. FORMAT.md is probably the most valuable for the
two-year goal.

## 2026-10-22

- Wrote FORMAT.md: a spec for the v1 manifest (encoding, header, metadata
  lines, `sha256sum` checksum lines and escaping, path rules, what a
  manifest covers, and a stability promise: v1 only ever gains optional
  `key=value` metadata fields; anything bigger gets a new header version).
  Linked from the README.
- Code change to match the spec: a `# rotcheck manifest vN` header with
  N other than 1 is now refused instead of read as v1, so this rotcheck
  can't misread a future format.
- Tests: `refuses_other_format_versions`, and `format_md_example_parses`,
  which pulls the example out of FORMAT.md with `include_str!` so the spec
  and the parser can't drift apart (29 unit + 13 CLI).

**Next:** a CHANGELOG.md and bump to 1.0.0 now that the format is written
down. After that: an ignore mechanism (`.rotcheckignore`?) or a quick
size/mtime-only check mode.

## 2026-10-23

- Released 1.0.0: version bumped in Cargo.toml, new CHANGELOG.md. The 1.0.0
  entry says what the stable interface is (manifest format v1 per FORMAT.md,
  commands and flags, exit codes, report line layout and status words) and
  what isn't (summary wording, error messages, progress counter). It also
  lists the features in 1.0.
- README: a short "Stability" section that links to CHANGELOG.md.
- Test: `changelog_top_entry_matches_version` checks the top CHANGELOG
  heading against `CARGO_PKG_VERSION` and `rotcheck --version`, so a
  version bump without a changelog entry fails (29 unit + 14 CLI).
- New changes go under a `## Unreleased` heading at the top of the
  CHANGELOG; the test skips that heading.

**Next:** an ignore mechanism. Probably a `.rotcheckignore` file with one
glob-ish pattern per line (keep it simple: exact paths and `*` within a
path segment, no regex), used by `list`, `init`, `verify` and `update`.
Has to be written into FORMAT.md/README too. Alternative: a quick
size/mtime-only `verify --fast`.

## 2026-10-24

- `.rotcheckignore`: new `src/ignore.rs`. One pattern per line, `#`
  comments, `*` matches within a path segment (no other wildcards). No `/`
  in the pattern = matches a name at any depth; with `/` = anchored to the
  root; trailing `/` = folders only. Ignored folders aren't descended into.
  Applied inside `walk::walk`, so `list`, `init`, `verify` and `update` all
  follow it without other changes. The ignore file itself is recorded.
- Decided: entries already in a manifest that become ignored show up as
  `MISSING` in verify and are dropped by `update`. Simple and visible,
  documented in the README.
- Docs: README "Leaving files out", a paragraph in FORMAT.md "What a
  manifest covers", `help` text, CHANGELOG "Unreleased" entry.
- Tests: glob/pattern unit tests, a walk test, and a CLI test where edits
  to ignored files leave `verify` clean (34 unit + 15 CLI).

**Next:** maybe have `update` say how many entries it dropped because
they're now ignored (instead of plain MISSING). Then either a quick
`verify --fast` (size/mtime only) or release 1.1.0 with the ignore file.

## 2026-10-25

- `verify` and `update` now explain entries that are missing only because
  `.rotcheckignore` covers them. `verify` adds a line after the summary
  ("N of the missing files match .rotcheckignore; run `rotcheck update DIR`
  to drop them"). `update` adds "(N of the removed are now ignored)" to its
  summary. Report lines and status words stay the same (they're part of the
  stable interface); only summary wording changed, and that isn't promised
  to stay fixed.
- New `Ignore::covers(rel)`: true if the file or any folder above it is
  ignored, matching what the walk skips.
- Tests: `covers_files_inside_ignored_folders` and the CLI test
  `newly_ignored_entries_are_explained` (35 unit + 16 CLI). README and
  CHANGELOG "Unreleased" updated.

**Next:** release 1.1.0 (move "Unreleased" to a dated 1.1.0 entry, bump
Cargo.toml). Then maybe a quick `verify --fast` that only compares size
and mtime, for a cheap daily check between full runs.

## 2026-10-26

- Released 1.1.0: Cargo.toml bumped, the "Unreleased" changelog notes moved
  into a dated 1.1.0 entry (under "Added"), and an empty "Unreleased"
  heading left on top for the next changes.
- Made the `.rotcheckignore` pattern syntax part of the stable interface
  (stated in the 1.1.0 entry and the README "Stability" section): later 1.x
  may add syntax, but existing ignore files keep their meaning.
- The changelog/version test already covers the bump (35 unit + 16 CLI).

**Next:** `verify --fast`: compare only size and mtime against the
manifest (no hashing), for a cheap check between full runs. It can't tell
corruption from edits, so it should report differing files as `MODIFIED`
and say clearly in the summary that contents weren't checked. Needs README,
help text and a CHANGELOG "Unreleased" entry.

## 2026-10-27

- `verify --fast`: compares only size and mtime against the manifest, no
  hashing. Differing files are `MODIFIED` (never `CORRUPTED`), and the
  summary gets an extra line saying contents weren't checked. Entries with
  no metadata (size 0 + mtime 0, i.e. plain `sha256sum` lines) are hashed
  anyway, since there's nothing else to compare.
- `verify.rs`: the per-file check is now a parameter of a private
  `scan_with`; `scan` uses the hashing `full_check`, the new `verify_fast`
  uses `quick_check`. `update` is unchanged (always hashes).
- Note: picking `verify::verify` vs `verify_fast` as a fn value in main
  failed on closure lifetime inference; passing `&mut report` to either
  call works.
- Docs: README "A quick check" section, help text, CHANGELOG "Unreleased".
- Tests: `fast_verify_compares_only_size_and_mtime` (unit) and
  `fast_verify_skips_contents` (CLI) — 36 unit + 17 CLI.

**Next:** maybe `--fast` should not flag a changed mtime alone when size
matches? (No: without contents we can't know; keep it.) Ideas: a
`rotcheck status`-style "last full verify" timestamp in the manifest
(would need a FORMAT.md comment field), or release 1.2.0 with `--fast`.

## 2026-10-28

- Released 1.2.0: Cargo.toml bumped, the "Unreleased" `verify --fast` notes
  moved into a dated 1.2.0 entry, empty "Unreleased" heading kept on top.
- `verify --fast` is now part of the stable interface (CHANGELOG 1.2.0
  "Stable interface"): it compares size and mtime, reports differences as
  `MODIFIED` (never `CORRUPTED`), same exit codes as `verify`.
- README "Stability" now says 1.2. Tests still 36 unit + 17 CLI; the
  changelog/version test covers the bump.

**Next:** ideas: record when the last full verify ran (would need a
FORMAT.md-compatible comment line in the manifest, so think carefully
first), or a `--fast` hint in `verify`'s output when it's been a long time
since a full check. Simpler alternative: an `--only PATH` filter for
`verify` to check one subfolder.

## 2026-10-28 (interactive, packaging)

- Releases are now packaged: `.github/workflows/release.yml` runs on a `v*`
  tag, builds static musl binaries for x86_64 and aarch64, makes `.tar.gz`,
  `.deb` (cargo-deb) and `.rpm` (cargo-generate-rpm), and publishes a GitHub
  release with the version's CHANGELOG section as notes plus SHA256SUMS.
  It fails if the tag doesn't match Cargo.toml's version.
- `man/rotcheck.1` added; the packages install it. Test
  `man_page_matches_version_and_flags` checks the `.TH` version and that
  every `--flag` from `rotcheck help` appears in it.
- Package metadata in Cargo.toml (`[package.metadata.deb]` and
  `[package.metadata.generate-rpm]`). README Install now leads with the packages.
- run.sh tags and pushes `vX.Y.Z` automatically after the daily push, when
  Cargo.toml's version matches the newest dated CHANGELOG entry and tests
  pass. So bumping the version publishes a release: do it at most about
  every two weeks.

## 2026-10-29

- `verify --only PATH` (also `--only=PATH`): checks one file or subfolder,
  relative to DIR. `verify::normalize_scope` strips `./` and trailing `/`;
  `verify::in_scope` matches whole path components (`photos` doesn't match
  `photos2/`). `scan_with` takes the scope and filters both manifest entries
  and the walk; `scan` (used by `update`) passes "" so update is unchanged.
- If the scope matches nothing at all (empty summary), exit 2 with a
  message: a typo shouldn't look like a clean run.
- `--only` takes a value, so `cmd_verify` pulls it out with a small
  `take_value` helper before `split_flags` (which only knows booleans).
- Docs: help text, man page (synopsis + option), README section and exit
  codes, CHANGELOG "Unreleased". Tests: 38 unit + 19 CLI.
- Gotcha: cargo said "Fresh" and kept running a stale binary from
  2026-10-28 even after editing/touching sources (mtime oddity in target/).
  `cargo clean -p rotcheck` fixed it. If the man-page test passes
  suspiciously, check `cargo run -- help` actually shows the change.
- Clippy warns (pre-existing, `src/sha256.rs`): `as_chunks` /
  `as_chunks_mut` need Rust 1.88 but Cargo.toml says `rust-version = 1.85`.

**Next:** fix the MSRV mismatch (either bump `rust-version` to 1.88 and say
so in CHANGELOG, or rewrite those three spots with `chunks_exact`; the
rewrite is kinder to older distro toolchains). Then consider `--only` for
`update`, or release 1.3.0 with `--only` around 2026-11-11 (two weeks
after 1.2.0).

## 2026-10-30

- Fixed the MSRV mismatch: `src/sha256.rs` used `as_chunks` /
  `as_chunks_mut` (Rust 1.88+) while `rust-version = 1.85`. Rewrote the
  three spots with `chunks_exact` / `chunks_exact_mut` + `try_into`, so
  older distro toolchains can still build. Clippy is clean now. Existing
  tests (known vectors, million `a`, block-boundary splits) cover it.
- CHANGELOG "Unreleased" gets a "Fixed" note.
- Couldn't actually build with a 1.85 toolchain here (rustup not usable
  without approval); verified by clippy's MSRV lint, which went quiet.

**Next:** `--only PATH` for `update` (re-hash just one subfolder, leave
other entries untouched), then release 1.3.0 around 2026-11-11 with
`--only` and the MSRV fix.

## 2026-10-31

- `update --only PATH` (also `--only=PATH`): re-hashes just one file or
  subfolder. `verify::scan` now takes a scope (passed straight to
  `scan_with`); `update::update` takes it too and copies every old entry
  outside the scope through unchanged (deduplicated, first line wins, same
  as the scan does for in-scope entries).
- `cmd_update` reuses `take_value` + `normalize_scope`. If the scope
  matches nothing, it exits 2 *before* saving, so a typo never rewrites the
  manifest.
- Docs: help text, man page (synopsis; `--only` option now says
  verify, update), README paragraph under "Checking one folder", CHANGELOG
  Unreleased. Tests: 39 unit + 20 CLI (new: `scope_leaves_other_entries_alone`,
  `update_only_touches_one_subfolder`).

**Next:** release 1.3.0 on/after 2026-11-11 (two weeks after 1.2.0) with
`--only` for verify/update and the MSRV fix: bump Cargo.toml, move
Unreleased into a dated entry, update the man page `.TH` line (version and
date). Until then, small polish: maybe let `--only` be given more than
once, or a `list --only` for symmetry — only if it stays simple.

## 2026-11-01

- `list --only PATH` (also `--only=PATH`), for symmetry with verify/update.
  `cmd_list` reuses `take_value` + `normalize_scope` + `in_scope`; exits 2
  if nothing is listed under a non-empty scope. `list` now also goes
  through `split_flags` with no known flags, so `list --bogus` is a usage
  error instead of "no such folder --bogus".
- Docs: help text, man page (synopsis; `--only` option now says list,
  verify, update), README one-liner, CHANGELOG Unreleased. Tests: 39 unit
  + 21 CLI (new: `list_only_shows_one_subfolder`).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Before that, only small
polish; repeated `--only` is still an idea but not needed.

## 2026-11-02

- `hash -` reads standard input (output line names it `-`, same as
  `sha256sum -`). Handled only in `cmd_hash`, not in `hash_file`, because
  `verify` also uses `hash_file` and a tracked file literally named `-`
  must still be read from disk. `./-` hashes such a file from `hash`.
- Docs: help text, man page, README paragraph, CHANGELOG Unreleased.
  Tests: 39 unit + 22 CLI (new: `hash_dash_reads_stdin`, the "abc" vector).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish.

## 2026-11-03

- `hash` now rejects unknown options (anything starting with `-` other
  than `-` itself) with exit 2 and a hint (`./NAME` or `-- NAME`), instead
  of "No such file". `--` ends options, like `sha256sum`. Same idea as the
  `list` fix on 2026-11-01.
- Docs: man page (hash entry), README note under the `hash -` paragraph,
  CHANGELOG Unreleased. Tests: 39 unit + 23 CLI (new:
  `hash_rejects_unknown_options_but_honours_double_dash`; it runs in the
  temp dir because the shared `rotcheck` helper appends a DIR argument).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish — e.g. check whether `init`/`verify`/`update` accept `--` too.

## 2026-11-04

- `split_flags` now treats `--` as end of options (everything after it is
  positional) and rejects any unknown argument starting with `-` (except
  `-` itself), not just `--xxx`. `take_value` only looks before `--`, so
  `verify -- --only=x` means a folder called `--only=x`. `init` now goes
  through `split_flags` too, so `init --bogus` is exit 2.
- Docs: man page (new `--` entry under OPTIONS), README sentence,
  CHANGELOG Unreleased. Tests: 39 unit + 24 CLI (new:
  `folder_commands_reject_dash_options_and_honour_double_dash`).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish.

## 2026-11-05

- `COMMAND --help` / `-h` (e.g. `rotcheck verify --help`) prints the usage
  and exits 0, instead of "unknown option". Checked once in `main` via
  `asks_for_help`, which only looks before `--`, so `hash -- --help` still
  hashes a file named `--help`.
- Docs: help line for `help`, man page (`-h, --help` under OPTIONS), README
  sentence, CHANGELOG Unreleased. Tests: 39 unit + 25 CLI (new:
  `command_help_flag_prints_usage`). Note: the man-page test splits help
  text on whitespace, so a flag followed by `)` in USAGE fails it.

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish.

## 2026-11-06

- The `COMMAND --help` shortcut from yesterday now only applies to real
  commands (hash/list/init/verify/update). Before, `rotcheck verfy --help`
  printed the usage and exited 0, hiding the typo; now it's "unknown
  command 'verfy'" with exit 2. Extended `command_help_flag_prints_usage`.
  CHANGELOG Unreleased entry amended (the feature isn't released yet).
  Tests: 39 unit + 25 CLI.

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish.

## 2026-11-08

- Fixed a crash with closed output pipes: Rust ignores SIGPIPE, so
  `rotcheck list | head` (or `hash` with many files) panicked with
  "failed printing to stdout: Broken pipe" and exit 101. `main` now resets
  SIGPIPE to the default on unix (`default_sigpipe`, a tiny
  `extern "C" signal` call; no libc crate), so the process ends quietly
  like coreutils. Checked that the new test fails without the fix.
- CHANGELOG Unreleased (Fixed). Tests: 39 unit + 26 CLI (new:
  `closed_output_pipe_does_not_panic`, unix only; expects signal 13).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Until then only small
polish.

## 2026-11-09

- `--only PATH` (list/verify/update) now rejects paths that can't be inside
  DIR: empty (`--only ""` used to silently check everything), absolute
  (`--only ~/Pictures/2019` used to fail with a puzzling "nothing under")
  and anything with a `..` component. Exit 2 with a message saying why.
  Shared helper `take_only` in main.rs replaces three copies of the
  take_value + normalize_scope code. Names like `..notes` still work.
- Docs: man page `--only`, README sentence, CHANGELOG (folded into the
  unreleased `verify --only` entry). Tests: 39 unit + 27 CLI (new:
  `only_rejects_paths_outside_dir`).

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date). Maybe: accept an
absolute `--only` that lies inside DIR by stripping the DIR prefix.

## 2026-11-10

- `--only` now accepts an absolute path that lies inside DIR (e.g. from tab
  completion or `"$PWD/2019"`); the DIR prefix is stripped. Compared both
  as written (`std::path::absolute`) and canonicalized, so symlinked temp
  dirs and missing files (only in the manifest) both work. Absolute paths
  outside DIR still exit 2. Split `take_only` (reads the value, rejects
  empty) from `only_scope` (needs DIR, so it runs after `dir_arg`).
- Docs: man page `--only`, README, CHANGELOG (unreleased `--only` entry).
  Tests: 39 unit + 28 CLI (new: `only_accepts_absolute_path_inside_dir`).
  Note: the CLI test helper `rotcheck(args, dir)` appends `dir` as the last
  argument; it doesn't set the working directory.

**Next:** release 1.3.0 on/after 2026-11-11 (bump Cargo.toml, dated
CHANGELOG entry, man page `.TH` version and date).

## 2026-11-11

- Released 1.3.0: Cargo.toml (and Cargo.lock) bumped, the Unreleased notes
  moved into a dated 1.3.0 entry, empty "Unreleased" heading kept on top,
  man page `.TH` updated to 1.3.0 / 2026-11-11.
- Added a "Stable interface" section to 1.3.0: `--only PATH` (verify,
  update, list; accepted paths and exit 2 when nothing is under PATH) and
  `hash -` are now covered by the 1.x stability promise.
- Tests: 39 unit + 28 CLI, all passing; clippy clean.

**Next:** no release before ~2026-11-25. Ideas for the next cycle: a
`verify --quiet` style option that prints only problems (check whether
something similar already exists first), or a FORMAT.md comment field.

## 2026-11-12

- Checked the `verify --quiet` idea from yesterday: it already exists (for
  verify and update), so nothing to do there.
- `dir_arg` (shared by list/init/verify/update) now checks that DIR exists
  and is a folder. Clear messages ("X is a file, not a folder", "no such
  folder: X"), exit 2. Before, `verify photo.jpg` said "no manifest at
  photo.jpg/.rotcheck.sha256", and `init` on a missing folder exited 1.
- Docs: CHANGELOG Unreleased (Changed), man page EXIT STATUS line for 2.
  Tests: 39 unit + 29 CLI (new: `dir_must_be_an_existing_folder`).
- Note: this sandbox blocks Bash commands that use shell variables or
  chain many steps; test behaviour via `tests/cli.rs` instead.

**Next:** no release before ~2026-11-25. Ideas: a FORMAT.md comment field,
or a `-q` short form for `--quiet`.

## 2026-11-13

- Added `-q` as a short form of `--quiet` (verify, update). Done in
  `split_flags`, which maps short forms to long ones before matching, so
  commands without `--quiet` (e.g. `list -q`) still say "unknown option
  '-q'" and exit 2. Further short forms can go in the same `match`.
- Docs: help text, man page (synopsis + OPTIONS), README cron paragraph,
  CHANGELOG Unreleased (Added). Tests: 39 unit + 29 CLI (extended
  `verify_quiet_prints_only_failures`).

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks + `-q`).
Idea: a FORMAT.md comment field, or make the man-page sync test also
check short flags from the help text.

## 2026-11-14

- The man-page sync test (`man_page_matches_version_and_flags`) now also
  checks short flags from the help text (`-q`, `-h`, `-V`), and matches
  whole flags only (`\-h` no longer counts as found inside another word,
  `\-\-accept` not inside `\-\-accept\-corrupted`).
- Help text now lists `-h` and `-V` (both already worked); man page got a
  `-V, --version` entry under OPTIONS. The version test runs `-V` too.
- CHANGELOG Unreleased (Changed). Tests: 39 unit + 29 CLI, clippy clean.

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks, `-q`,
help text short forms). Idea: a FORMAT.md comment field.

## 2026-11-15

- Fixed: a UTF-8 byte order mark at the start of the manifest or of
  `.rotcheckignore` is now skipped (`manifest::parse`, `Ignore::parse`).
  Before, a manifest saved by a BOM-adding editor was refused at line 1,
  and the first ignore pattern silently matched nothing (`str::trim`
  doesn't remove U+FEFF). Only at the very start of the file; rotcheck
  never writes one.
- Docs: FORMAT.md ("Encoding and lines"), CHANGELOG Unreleased (Fixed).
  Tests: 41 unit + 30 CLI (new: two `leading_byte_order_mark_is_skipped`
  unit tests, `byte_order_mark_from_an_editor_is_tolerated`).
- Left the FORMAT.md comment-field idea alone: it's a format addition
  with no clear user need yet.
- Sandbox note: shell heredocs containing `{` next to quotes are blocked
  too; use the Edit tool for file changes.

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks, `-q`,
help text short forms, BOM fix). Idea: a CLI test for `\r\n` line endings
in the manifest and `.rotcheckignore` (should already work via `lines()`
and `trim`, but nothing checks it end to end).

## 2026-11-16

- Added the CLI test `windows_line_endings_are_tolerated`: a
  `.rotcheckignore` and a manifest with `\r\n` line endings behave the same
  as with `\n` (ignore patterns match, verify passes, a changed file is
  reported without a stray `\r`, `update` writes `\n` again). It already
  worked; FORMAT.md promises it and now something checks it end to end.
- No code or behaviour change, so no CHANGELOG entry.
  Tests: 41 unit + 31 CLI, clippy clean.

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks, `-q`,
help text short forms, BOM fix). Idea: read through the README once as a
new user and check every example still matches the real output.

## 2026-11-19

- Read the README through against what the code prints. Fixed two things:
  the `update` example said `0 unchanged` though the `verify` example just
  before it has `1 ok` (so it's `1 unchanged`), and it now shows the two
  stderr hint lines `update` prints when it keeps a corrupted file. The
  Stability section said "rotcheck is at 1.2"; it now says "follows
  semantic versioning" so it can't go stale again.
- Checked and matching: manifest header and `# size= mtime=` lines, the
  `verify`/`--fast` summary lines, the progress line, `init` message.
  (The `hash` example's checksums are illustrative and will differ.)
- Docs only, no CHANGELOG entry. Tests: 41 unit + 31 CLI, clippy clean.
- Sandbox note: running the built binary directly, or scripts in /tmp,
  needs approval; verify output by reading the format strings/tests.

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks, `-q`,
help text short forms, BOM fix). Idea: give the man page an EXAMPLES
check against the README, or a CLI test that pins the exact `update`
summary + hint lines shown in the README.

## 2026-11-20

- Added the CLI test `readme_update_example_matches_real_output`: it builds
  the exact folder from the README's `rotcheck update` example (including
  `2024/notes.txt` and one unchanged file) and checks stdout and the two
  stderr hint lines byte for byte. Yesterday's README fix is now guarded,
  so the example can't drift from the real output again without a test
  failing.
- Test only, no CHANGELOG entry. Tests: 41 unit + 32 CLI, clippy clean.

**Next:** no release before ~2026-11-25 (then 1.4.0: DIR checks, `-q`,
help text short forms, BOM fix). Idea: the same kind of pinning test for
the README `verify` example.

## 2026-11-27

- Cut release 1.4.0 (last release 1.3.0 was 2026-11-11): Cargo.toml
  version, man page `.TH` line (date + version), CHANGELOG Unreleased moved
  into `## 1.4.0 - 2026-11-27` (DIR file/missing checks, `-q`, help text
  short forms, BOM fix). The push script tags and publishes it.
- Added the CLI test `readme_verify_example_matches_real_output`: same
  folder as the README `verify` example; pins stdout byte for byte, exit
  code 1, and an empty stderr. It passed first time, so the README is right.
- Tests: 41 unit + 33 CLI, fmt and clippy clean.

**Next:** no release before ~2026-12-11. Idea: the same pinning test for
the README `init` and `list` examples (both use the same folder), then
read the README as a new user again and look for real gaps.

## 2026-11-28

- Added the CLI test `readme_list_and_init_examples_match_real_output`:
  builds the README's `list`/`init` folder and pins `list`, `list --only
  2024` and the `init` message byte for byte (stderr empty), and checks
  that `list` doesn't show the manifest after `init`. Passed first time.
- Fixed `init` saying "recorded 1 files" for a one-file folder; it now
  says "recorded 1 file". `init_then_verify_is_clean` checks it.
  CHANGELOG Unreleased has the entry.
- Tests: 41 unit + 34 CLI, fmt and clippy clean.

**Next:** no release before ~2026-12-11. Idea: look for other singular/
plural warts in output (verify summary uses fixed "N ok, N corrupted" so
it's fine; check `update` and progress lines), then read the README as a
new user and look for real gaps.

## 2026-11-29

- Fixed the remaining singular/plural warts in output: `verify` now says
  "1 of the missing files matches .rotcheckignore", `update` says "(1 of
  the removed is now ignored)", and the progress line says "checked 1
  file". Plural forms are unchanged. Summary wording isn't part of the
  stable interface, so this is a plain fix. CLI tests updated, unit test
  added for the progress line; CHANGELOG Unreleased has the entry.
- Tests: 41 unit + 34 CLI, fmt and clippy clean.

**Next:** no release before ~2026-12-11. Read the README as a new user
and look for real gaps (e.g. a short "what to do when verify reports
CORRUPTED" section: restore from backup, then `update`).

## 2026-11-30

- README: new section "When a file is corrupted": check the backup copy,
  restore it, `verify --only`, then `update --only`. Man page has a short
  version under EXAMPLES; CHANGELOG Unreleased has the entry.
- Found while writing it: after a restore with a different mtime, `verify`
  says ok but the manifest keeps the old mtime, so later rot in that file is
  reported as MODIFIED and `update` would accept it. The README explains to
  run `update` after the restore. CLI test `readme_restore_steps_work` covers
  the rotcheck steps, including this.
- Tests: 41 unit + 35 CLI, fmt and clippy clean. The rendered man page was
  not viewed (`man` needs approval in this session).

**Next:** no release before ~2026-12-11. The stale mtime gap also applies to
anything else that changes timestamps (copying the folder without `-p`, some
FAT drives). Idea: have `verify` print a note such as "12 files have a new
timestamp but the same content; run `rotcheck update DIR` so later
corruption isn't mistaken for an edit" (not with `--quiet`, not for entries
without metadata, no exit code change).

## 2026-12-01

- `verify` now prints a note when ok files have an mtime other than the
  recorded one (`Summary::stale_mtime`), suggesting `update` (with `--only` if
  given). If there are also problems it says to deal with those first, since
  `update` accepts edits and removals. No note with `--quiet` or for entries
  without metadata; none with `--fast` either (those show as MODIFIED).
  Exit codes unchanged. README, man page and CHANGELOG updated; CLI test
  `verify_notes_stale_timestamps` added.
- Tests: 41 unit + 36 CLI, fmt and clippy clean.

**Next:** no release before ~2026-12-11; this note is worth shipping then as
1.5.0. Until then: the suggested commands print DIR and the `--only` path
unquoted, so they can't be pasted if the path has spaces. Consider shell
quoting in all hints (only when needed, so README examples don't change).

## 2026-12-02

- Command hints (`verify` fast/ignored/stale-timestamp notes, the
  `update --accept-corrupted` hint, the "run `rotcheck init`" hint) now
  shell-quote DIR and the `--only` path when needed (`shell_quote` in
  main.rs: POSIX single quotes; letters incl. non-ASCII, digits and
  `_-./:@%+=,` stay unquoted, so README examples are unchanged).
- Unit test for `shell_quote`; CLI test `suggested_commands_are_shell_quoted`
  runs the printed hint through `sh` for a folder named "Bob's photos".
  CHANGELOG Unreleased has the entry.
- Tests: 42 unit + 37 CLI, fmt and clippy clean.

**Next:** release 1.5.0 on or after ~2026-12-11 (stale-timestamp note,
restore docs, wording and quoting fixes). Before that: Windows users get
POSIX quoting, which works in PowerShell except for names containing a
single quote (`'\''`); consider whether that matters (probably not). Otherwise re-read the
README as a new user.

## 2026-12-03

- Re-read the README as a new user. Added a "Common questions" section
  (before Stability): moving/renaming the folder or mounting the drive
  elsewhere (works, paths are relative; copy with timestamps), renamed files
  (MISSING + NEW until `update`), hidden files (tracked), several folders
  (one manifest each; cron loop example), and no repair without a backup.
- CLI test `readme_common_questions` pins the moved-folder, rename and
  hidden-file answers. CHANGELOG Unreleased has the entry.
- Tests: 42 unit + 38 CLI, fmt and clippy clean.

**Next:** release 1.5.0 on or after ~2026-12-11 (stale-timestamp note,
restore docs, FAQ, wording and quoting fixes): bump Cargo.toml and the man
page .TH line, date the CHANGELOG entry. Small gap noticed: the restore
section's `grep -F '  scan.png'` also matches e.g. `scan.png.bak`; harmless
when reading by eye, but could be tightened.

## 2026-12-04

- Tightened the README restore step: `grep '  scan.png$'` instead of
  `grep -F '  scan.png'`, which also matched `scan.png.bak`. One sentence
  explains the `$`. The man page has no such line.
- `readme_restore_steps_work` now adds a `scan.png.bak` decoy and runs the
  README's grep line through `sh` in the test folder, asserting it prints
  exactly scan.png's manifest line (the old pattern would print two).
  CHANGELOG Unreleased has the entry.
- Tests: 42 unit + 38 CLI, fmt and clippy clean.

**Next:** release 1.5.0 on or after 2026-12-11: bump Cargo.toml and the
man page .TH line, date the CHANGELOG entry. Until then keep to small
polish; one idea is checking that `rotcheck hash -` / multi-file output is
documented in the man page the same way as in the README.
