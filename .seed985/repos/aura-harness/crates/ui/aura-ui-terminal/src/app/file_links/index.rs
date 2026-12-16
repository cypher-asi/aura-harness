//! The files under a root, listed on a thread of their own for the last
//! tier of a file link's lookup, a path's end matched against them
//! ([`super::resolve::suffix_matches`]).
//!
//! The walk uses `std::fs` alone, follows no symlink, and leaves out
//! build output and other bulky folders ([`SKIPPED`]); it stops at
//! [`MAX_FILES`] files and [`MAX_DEPTH`] folders deep. The list is kept
//! for its root and used again while it answers; a lookup it misses,
//! once it is older than [`STALE`], lists the root again, so a file made
//! since is found.

use super::resolve::suffix_matches;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Folders never listed: what builds, tools and the app leave behind.
const SKIPPED: [&str; 8] = [
    ".git",
    "target",
    "target-agent",
    "node_modules",
    "aura_data",
    "workspaces",
    "__pycache__",
    "coverage",
];

/// Most files listed under one root.
const MAX_FILES: usize = 200_000;

/// Deepest folder listed, below the root.
const MAX_DEPTH: usize = 32;

/// How old a list is before a lookup it misses lists the root again.
const STALE: Duration = Duration::from_secs(5);

/// What a lookup of the list found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lookup {
    /// The files that end with the path, relative to the root, each still
    /// a file
    Ready(Vec<String>),
    /// The list is being made; ask again once [`FileIndex::poll`] says it
    /// is done
    Waiting,
}

/// The files of one root, or the list of them being made.
#[derive(Debug, Default)]
pub(crate) struct FileIndex {
    /// The root listed, or being listed
    root: Option<PathBuf>,
    /// Its files, relative to it, once listed
    files: Option<Arc<Vec<String>>>,
    /// When they were listed
    listed_at: Option<Instant>,
    /// The list being made
    building: Option<Receiver<Vec<String>>>,
}

impl FileIndex {
    /// The files under `root` whose paths end with `segments`; `Waiting`
    /// while they are being listed, started here when they were not.
    pub(super) fn lookup(&mut self, root: &Path, segments: &[String]) -> Lookup {
        self.search(root, |files| {
            suffix_matches(files, segments)
                .into_iter()
                .filter(|path| root.join(path).is_file())
                .collect()
        })
    }

    /// What `find` picks from the list of the files under `root`, as
    /// [`Self::lookup`] does: `Waiting` while they are being listed, and
    /// listed again when `find` picks nothing from a stale list.
    pub(super) fn search(
        &mut self,
        root: &Path,
        find: impl FnOnce(&[String]) -> Vec<String>,
    ) -> Lookup {
        if self.root.as_deref() != Some(root) {
            self.build(root);
            return Lookup::Waiting;
        }
        self.poll();
        if self.building.is_some() {
            return Lookup::Waiting;
        }
        let files = self.files.clone().unwrap_or_default();
        let found = find(&files);
        let stale = self.listed_at.is_none_or(|at| at.elapsed() >= STALE);
        if found.is_empty() && stale {
            self.build(root);
            return Lookup::Waiting;
        }
        Lookup::Ready(found)
    }

    /// Take the list when it is made. Returns whether it was, now.
    pub(super) fn poll(&mut self) -> bool {
        let Some(building) = &self.building else {
            return false;
        };
        let files = match building.try_recv() {
            Ok(files) => files,
            Err(TryRecvError::Empty) => return false,
            // The thread ended without a list: none, as of now.
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        self.listed(files);
        true
    }

    /// Whether the list is being made.
    pub(super) const fn is_building(&self) -> bool {
        self.building.is_some()
    }

    /// Wait for the list being made, for tests, which never sleep.
    #[cfg(test)]
    pub(super) fn finish(&mut self) {
        if let Some(building) = self.building.take() {
            let files = building.recv().unwrap_or_default();
            self.listed(files);
        }
    }

    /// Keep `files` as the root's list.
    fn listed(&mut self, files: Vec<String>) {
        self.building = None;
        self.files = Some(Arc::new(files));
        self.listed_at = Some(Instant::now());
    }

    /// List `root` on a thread of its own.
    fn build(&mut self, root: &Path) {
        self.root = Some(root.to_path_buf());
        self.files = None;
        self.listed_at = None;
        let (tx, rx) = mpsc::channel();
        let walked = root.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("aura-file-index".to_string())
            .spawn(move || {
                // The app may have gone; nobody is left to tell.
                let _ = tx.send(walk(&walked));
            });
        if let Err(error) = spawned {
            // Its sender went with it, so the list comes as none.
            tracing::warn!(%error, "could not start listing the workspace's files");
        }
        self.building = Some(rx);
    }
}

/// The files under `root`, relative to it with `/` between segments.
pub(super) fn walk(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut folders = vec![(root.to_path_buf(), 0_usize)];
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_file() {
                if let Some(relative) = relative(root, &path) {
                    files.push(relative);
                }
                if files.len() >= MAX_FILES {
                    return files;
                }
            } else if kind.is_dir() && depth < MAX_DEPTH && !is_skipped(&entry.file_name()) {
                folders.push((path, depth + 1));
            }
        }
    }
    files
}

/// Whether a folder named `name` is left out of the list.
fn is_skipped(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| SKIPPED.contains(&name))
}

/// `path` relative to `root`, `/` between segments; `None` for one not
/// under it or not UTF-8.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let segments: Option<Vec<&str>> = rest.iter().map(std::ffi::OsStr::to_str).collect();
    Some(segments?.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        dir
    }

    #[test]
    fn the_walk_skips_build_output_keeps_plans_and_follows_no_symlink() {
        let dir = tree(&[
            "src/a.rs",
            "target/debug/b.rs",
            ".git/HEAD",
            "crates/x/target/c.rs",
            ".aura/plans/p.plan.md",
        ]);
        let elsewhere = tree(&["far.rs"]);
        #[cfg(unix)]
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("link")).unwrap();
        let mut files = walk(dir.path());
        files.sort();
        assert_eq!(files, [".aura/plans/p.plan.md", "src/a.rs"]);
    }

    fn segments(path: &str) -> Vec<String> {
        super::super::resolve::link_segments(path).unwrap()
    }

    #[test]
    fn a_lookup_waits_for_the_list_then_answers_from_it() {
        let dir = tree(&["a/src/lib.rs", "b/src/lib.rs"]);
        let mut index = FileIndex::default();
        assert_eq!(
            index.lookup(dir.path(), &segments("a/src/lib.rs")),
            Lookup::Waiting
        );
        assert!(index.is_building());
        index.finish();
        assert!(!index.is_building());
        assert_eq!(
            index.lookup(dir.path(), &segments("a/src/lib.rs")),
            Lookup::Ready(vec!["a/src/lib.rs".into()])
        );
        let Lookup::Ready(both) = index.lookup(dir.path(), &segments("src/lib.rs")) else {
            panic!("listed already");
        };
        assert_eq!(both.len(), 2);
        assert_eq!(
            index.lookup(dir.path(), &segments("nope.rs")),
            Lookup::Ready(Vec::new()),
            "a fresh list that misses is not made again"
        );
    }

    #[test]
    fn another_root_or_a_stale_miss_lists_again_and_gone_files_are_dropped() {
        let dir = tree(&["a/x.rs"]);
        let other = tree(&["b/x.rs"]);
        let mut index = FileIndex::default();
        index.lookup(dir.path(), &segments("x.rs"));
        index.finish();
        std::fs::remove_file(dir.path().join("a/x.rs")).unwrap();
        assert_eq!(
            index.lookup(dir.path(), &segments("x.rs")),
            Lookup::Ready(Vec::new()),
            "listed but gone"
        );
        index.listed_at = Instant::now().checked_sub(STALE);
        std::fs::write(dir.path().join("new.rs"), "x").unwrap();
        assert_eq!(
            index.lookup(dir.path(), &segments("new.rs")),
            Lookup::Waiting
        );
        index.finish();
        assert_eq!(
            index.lookup(dir.path(), &segments("new.rs")),
            Lookup::Ready(vec!["new.rs".into()])
        );
        assert_eq!(
            index.lookup(other.path(), &segments("x.rs")),
            Lookup::Waiting
        );
        index.finish();
        assert_eq!(
            index.lookup(other.path(), &segments("x.rs")),
            Lookup::Ready(vec!["b/x.rs".into()])
        );
    }
}
