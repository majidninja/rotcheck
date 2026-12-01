//! Compares a directory tree against its manifest.
//!
//! Every file the manifest lists is hashed again. A file whose content changed
//! is **modified** if its size or mtime changed too (somebody wrote to it) and
//! **corrupted** if both still match the manifest: nothing admitted to
//! touching the file, yet the bytes are different.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::Path;

use crate::manifest::{self, Entry};
use crate::walk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Listed in the manifest but not on disk.
    Missing,
    /// On disk but not in the manifest.
    New,
    /// Content differs and so does the size or mtime.
    Modified,
    /// Content differs although size and mtime are unchanged.
    Corrupted,
    /// The file is there but could not be read.
    Unreadable,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Status::Ok => "OK",
            Status::Missing => "MISSING",
            Status::New => "NEW",
            Status::Modified => "MODIFIED",
            Status::Corrupted => "CORRUPTED",
            Status::Unreadable => "UNREADABLE",
        })
    }
}

/// How many files ended up with each status.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub ok: usize,
    pub missing: usize,
    pub new: usize,
    pub modified: usize,
    pub corrupted: usize,
    pub unreadable: usize,
    /// How many of the `ok` files have another mtime than the manifest says.
    /// If one of these rots later, it will look modified, not corrupted.
    pub stale_mtime: usize,
}

impl Summary {
    fn count(&mut self, status: Status) {
        *match status {
            Status::Ok => &mut self.ok,
            Status::Missing => &mut self.missing,
            Status::New => &mut self.new,
            Status::Modified => &mut self.modified,
            Status::Corrupted => &mut self.corrupted,
            Status::Unreadable => &mut self.unreadable,
        } += 1;
    }

    /// True if a file the manifest covers is gone, different or unreadable.
    /// New files don't count: they are reported, but nothing was lost.
    pub fn has_problems(&self) -> bool {
        self.missing + self.modified + self.corrupted + self.unreadable > 0
    }
}

/// Decides the status of a file that exists on disk, given what the manifest
/// recorded and what is there now.
pub fn classify(entry: &Entry, size: u64, mtime: i64, hash: &str) -> Status {
    if entry.hash == hash {
        // Same content. A changed mtime alone (`touch`, a restore from
        // backup) is not worth reporting.
        Status::Ok
    } else if entry.size == size && entry.mtime == mtime {
        Status::Corrupted
    } else {
        // Also where entries from a plain `sha256sum` list end up: they carry
        // no metadata, so there is nothing to tell the two cases apart.
        Status::Modified
    }
}

/// Checks `root` against `entries`, calling `report` once per file: manifest
/// entries in manifest order first, then new files in path order. Before the
/// first `report`, `total` is told how many calls there will be.
///
/// Only paths [`in_scope`] of `scope` are checked or reported; an empty
/// `scope` covers everything.
pub fn verify<T: FnOnce(usize), F: FnMut(&str, Status)>(
    root: &Path,
    entries: &[Entry],
    scope: &str,
    total: T,
    mut report: F,
) -> io::Result<Summary> {
    scan_with(
        root,
        entries,
        scope,
        total,
        full_check,
        |path, status, _| report(path, status),
    )
}

/// Like [`verify`], but only compares size and mtime with the manifest and
/// reads no file contents. A file whose size or mtime differs is reported as
/// modified; nothing can be reported as corrupted, since that needs the
/// contents. Entries without metadata (size 0 and mtime 0, as from a plain
/// `sha256sum` list) are hashed anyway, because there is nothing to compare.
pub fn verify_fast<T: FnOnce(usize), F: FnMut(&str, Status)>(
    root: &Path,
    entries: &[Entry],
    scope: &str,
    total: T,
    mut report: F,
) -> io::Result<Summary> {
    scan_with(
        root,
        entries,
        scope,
        total,
        quick_check,
        |path, status, _| report(path, status),
    )
}

/// The [`verify_fast`] check for one listed file that is on disk.
fn quick_check(root: &Path, entry: &Entry) -> (Status, Option<Entry>) {
    if entry.size == 0 && entry.mtime == 0 {
        return full_check(root, entry);
    }
    match manifest::file_meta(&root.join(&entry.path)) {
        Ok((size, mtime)) if size == entry.size && mtime == entry.mtime => (Status::Ok, None),
        Ok(_) => (Status::Modified, None),
        Err(_) => (Status::Unreadable, None),
    }
}

/// The normal check for one listed file that is on disk: hash and classify.
fn full_check(root: &Path, entry: &Entry) -> (Status, Option<Entry>) {
    match current_entry(root, &entry.path) {
        Ok(now) => (classify(entry, now.size, now.mtime, &now.hash), Some(now)),
        Err(_) => (Status::Unreadable, None),
    }
}

/// Like [`verify`], but also hands `report` what is on disk right now for
/// every file that was hashed (ok, modified or corrupted), so `update` does
/// not have to read those files a second time. Only paths in `scope` (see
/// [`in_scope`]) are looked at.
pub fn scan<T: FnOnce(usize), F: FnMut(&str, Status, Option<Entry>)>(
    root: &Path,
    entries: &[Entry],
    scope: &str,
    total: T,
    report: F,
) -> io::Result<Summary> {
    scan_with(root, entries, scope, total, full_check, report)
}

/// Turns a user-given folder or file (`./photos/`, `photos/2019`) into the
/// form manifest paths use, for [`in_scope`].
pub fn normalize_scope(scope: &str) -> String {
    let mut s = scope.trim_end_matches('/');
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.trim_start_matches('/');
    }
    if s == "." {
        s = "";
    }
    s.to_string()
}

/// True if `path` is `scope` itself or lies inside the folder `scope`.
/// An empty `scope` covers every path.
pub fn in_scope(path: &str, scope: &str) -> bool {
    scope.is_empty()
        || path
            .strip_prefix(scope)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The walk shared by [`scan`] and [`verify_fast`]: `check` decides the
/// status of each listed file that is on disk.
fn scan_with<T, C, F>(
    root: &Path,
    entries: &[Entry],
    scope: &str,
    total: T,
    check: C,
    mut report: F,
) -> io::Result<Summary>
where
    T: FnOnce(usize),
    C: Fn(&Path, &Entry) -> (Status, Option<Entry>),
    F: FnMut(&str, Status, Option<Entry>),
{
    let on_disk: BTreeSet<String> = walk::walk(root)?
        .into_iter()
        .filter(|p| in_scope(p, scope))
        .collect();
    let entries: Vec<&Entry> = entries
        .iter()
        .filter(|e| in_scope(&e.path, scope))
        .collect();
    let listed: BTreeSet<&str> = entries.iter().map(|e| e.path.as_str()).collect();
    let new_count = on_disk
        .iter()
        .filter(|p| !listed.contains(p.as_str()))
        .count();
    total(listed.len() + new_count);
    let mut known = BTreeSet::new();
    let mut summary = Summary::default();
    for entry in entries {
        if !known.insert(entry.path.as_str()) {
            continue; // listed twice; the first line wins
        }
        let (status, current) = if on_disk.contains(&entry.path) {
            check(root, entry)
        } else {
            (Status::Missing, None)
        };
        summary.count(status);
        // Entries without metadata have no mtime to be stale.
        if status == Status::Ok
            && (entry.size, entry.mtime) != (0, 0)
            && current.as_ref().is_some_and(|c| c.mtime != entry.mtime)
        {
            summary.stale_mtime += 1;
        }
        report(&entry.path, status, current);
    }
    for path in on_disk.iter().filter(|p| !known.contains(p.as_str())) {
        summary.count(Status::New);
        report(path, Status::New, None);
    }
    Ok(summary)
}

/// Reads and hashes the file at `rel` under `root`. Metadata is read before
/// hashing so a file written to mid-hash looks modified (not corrupted) on
/// the next verify.
pub fn current_entry(root: &Path, rel: &str) -> io::Result<Entry> {
    let full = root.join(rel);
    let (size, mtime) = manifest::file_meta(&full)?;
    let hash = crate::hash_file(&full)?;
    Ok(Entry {
        path: rel.to_string(),
        hash,
        size,
        mtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::TempDir;
    use std::fs;

    fn entry(hash: &str, size: u64, mtime: i64) -> Entry {
        Entry {
            path: "f".to_string(),
            hash: hash.to_string(),
            size,
            mtime,
        }
    }

    #[test]
    fn classify_cases() {
        let e = entry("aa", 10, 100);
        assert_eq!(classify(&e, 10, 100, "aa"), Status::Ok);
        assert_eq!(classify(&e, 10, 999, "aa"), Status::Ok);
        assert_eq!(classify(&e, 10, 100, "bb"), Status::Corrupted);
        assert_eq!(classify(&e, 10, 101, "bb"), Status::Modified);
        assert_eq!(classify(&e, 11, 100, "bb"), Status::Modified);
    }

    #[test]
    fn verify_reports_every_kind() {
        let tmp = TempDir::new("verify");
        let root = &tmp.0;
        fs::create_dir(root.join("sub")).unwrap();
        for name in ["same.txt", "gone.txt", "edited.txt", "sub/rotten.bin"] {
            fs::write(root.join(name), name).unwrap();
        }
        let mut entries = crate::build_entries(root).unwrap();

        fs::remove_file(root.join("gone.txt")).unwrap();
        fs::write(root.join("edited.txt"), "a longer text than before").unwrap();
        fs::write(root.join("fresh.txt"), "hi").unwrap();
        // Same length, different bytes. Then record whatever mtime the file
        // has now, as if the timestamp had never moved.
        let rotten = root.join("sub/rotten.bin");
        fs::write(&rotten, "sub/rotten.biN").unwrap();
        let (_, mtime) = manifest::file_meta(&rotten).unwrap();
        entries
            .iter_mut()
            .find(|e| e.path == "sub/rotten.bin")
            .unwrap()
            .mtime = mtime;

        let mut seen = Vec::new();
        let mut announced = None;
        let summary = verify(
            root,
            &entries,
            "",
            |n| announced = Some(n),
            |p, s| seen.push((p.to_string(), s)),
        )
        .unwrap();
        assert_eq!(announced, Some(seen.len()));
        assert_eq!(
            seen,
            [
                ("edited.txt".to_string(), Status::Modified),
                ("gone.txt".to_string(), Status::Missing),
                ("same.txt".to_string(), Status::Ok),
                ("sub/rotten.bin".to_string(), Status::Corrupted),
                ("fresh.txt".to_string(), Status::New),
            ]
        );
        assert_eq!(
            summary,
            Summary {
                ok: 1,
                missing: 1,
                new: 1,
                modified: 1,
                corrupted: 1,
                unreadable: 0,
                stale_mtime: 0,
            }
        );
        assert!(summary.has_problems());
    }

    #[test]
    fn fast_verify_compares_only_size_and_mtime() {
        let tmp = TempDir::new("verify-fast");
        let root = &tmp.0;
        for name in ["same", "grown", "rotten", "nometa"] {
            fs::write(root.join(name), name).unwrap();
        }
        let mut entries = crate::build_entries(root).unwrap();
        fs::write(root.join("grown"), "grown bigger").unwrap();
        // Different bytes, but size and mtime as recorded: fast mode can't
        // see this.
        let rotten = root.join("rotten");
        fs::write(&rotten, "rottem").unwrap();
        let (_, mtime) = manifest::file_meta(&rotten).unwrap();
        for e in &mut entries {
            match e.path.as_str() {
                "rotten" => e.mtime = mtime,
                // No metadata, like a sha256sum line: gets hashed.
                "nometa" => (e.size, e.mtime, e.hash) = (0, 0, "00".to_string()),
                _ => {}
            }
        }
        let mut seen = Vec::new();
        let summary = verify_fast(
            root,
            &entries,
            "",
            |_| {},
            |p, s| seen.push((p.to_string(), s)),
        )
        .unwrap();
        seen.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            seen,
            [
                ("grown".to_string(), Status::Modified),
                ("nometa".to_string(), Status::Modified),
                ("rotten".to_string(), Status::Ok),
                ("same".to_string(), Status::Ok),
            ]
        );
        assert_eq!(summary.corrupted, 0);
    }

    #[test]
    fn untouched_tree_is_clean() {
        let tmp = TempDir::new("verify-clean");
        fs::write(tmp.0.join("a"), "a").unwrap();
        let entries = crate::build_entries(&tmp.0).unwrap();
        let summary = verify(
            &tmp.0,
            &entries,
            "",
            |_| {},
            |_, s| assert_eq!(s, Status::Ok),
        )
        .unwrap();
        assert_eq!(summary.ok, 1);
        assert!(!summary.has_problems());
    }

    #[test]
    fn scope_matches_whole_path_components() {
        assert_eq!(normalize_scope("./photos/"), "photos");
        assert_eq!(normalize_scope("././a//"), "a");
        assert_eq!(normalize_scope("."), "");
        assert_eq!(normalize_scope("./"), "");
        assert!(in_scope("photos/a.jpg", "photos"));
        assert!(in_scope("photos", "photos"));
        assert!(in_scope("anything", ""));
        assert!(!in_scope("photos2/a.jpg", "photos"));
        assert!(!in_scope("old/photos/a.jpg", "photos"));
    }

    #[test]
    fn scoped_verify_ignores_other_folders() {
        let tmp = TempDir::new("verify-scope");
        let root = &tmp.0;
        fs::create_dir(root.join("in")).unwrap();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("in/a"), "a").unwrap();
        fs::write(root.join("out/b"), "b").unwrap();
        let entries = crate::build_entries(root).unwrap();
        fs::remove_file(root.join("out/b")).unwrap();
        fs::write(root.join("out/c"), "c").unwrap();
        fs::write(root.join("in/d"), "d").unwrap();
        let mut seen = Vec::new();
        let summary = verify(
            root,
            &entries,
            "in",
            |_| {},
            |p, s| seen.push((p.to_string(), s)),
        )
        .unwrap();
        assert_eq!(
            seen,
            [
                ("in/a".to_string(), Status::Ok),
                ("in/d".to_string(), Status::New),
            ]
        );
        assert!(!summary.has_problems());
    }
}
