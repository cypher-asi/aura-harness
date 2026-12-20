//! The checkpoint's secret scan (R1.4): files of the checkpoint that no
//! remote branch has seen, read for strong token formats. A match is
//! stored all the same, and flagged so the coordinator is told.
//!
//! Aura's shipping runs no scan of its own; the forge's (GitHub push
//! protection) applies to checkpoints as it does to ships. The patterns
//! here are the formats that scan blocks, so a flag here is rarely a
//! false alarm.

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

use super::{git, git_env, git_ok, STEP};

/// Files larger than this are not read.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Most files read in one scan.
const MAX_FILES: usize = 5_000;
/// Most files read when each one is read through git, from a tree.
const MAX_TREE_FILES: usize = 1_000;
/// The empty tree's id, for a branch with no commit on a remote.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        // Each prefix starts at a word boundary, as GitHub's scan does:
        // without it, a branch name such as `task-` followed by 32 more
        // characters reads as an `sk-` key.
        [
            r"\bsk-(?:ant-|proj-)?[A-Za-z0-9_\-]{32,}",
            r"\bgh[pousr]_[A-Za-z0-9]{36,}",
            r"\bgithub_pat_[A-Za-z0-9_]{50,}",
            r"\bAKIA[0-9A-Z]{16}",
            r"\bxox[abprs]-[0-9]{6,}-[A-Za-z0-9\-]{10,}",
            r"\bAIza[0-9A-Za-z_\-]{35}",
            r"-----BEGIN (?:[A-Z]+ )*PRIVATE KEY-----",
        ]
        .iter()
        .filter_map(|pattern| Regex::new(pattern).ok())
        .collect()
    })
}

/// Whether `text` holds what looks like a secret.
#[must_use]
pub(crate) fn looks_secret(text: &str) -> bool {
    patterns().iter().any(|pattern| pattern.is_match(text))
}

/// The files of `tree` that changed since the newest commit of `HEAD`'s
/// history on a remote branch and look like they hold a secret, read from
/// `root`. Binary files and files over 1 MB are not read.
pub(super) async fn scan(root: &Path, tree: &str) -> Vec<String> {
    let mut flagged = Vec::new();
    for path in changed(root, "HEAD", tree).await.iter().take(MAX_FILES) {
        if file_looks_secret(&root.join(path)).await {
            flagged.push(path.clone());
        }
    }
    flagged
}

/// [`scan`] for a `tree` that is no working tree of `root`: the files
/// that changed since the newest commit of `head`'s history on a remote
/// branch, read from the tree itself. At most [`MAX_TREE_FILES`].
pub(super) async fn scan_tree(root: &Path, head: &str, tree: &str) -> Vec<String> {
    let mut flagged = Vec::new();
    for path in changed(root, head, tree).await.iter().take(MAX_TREE_FILES) {
        if blob_looks_secret(root, &format!("{tree}:{path}")).await {
            flagged.push(path.clone());
        }
    }
    flagged
}

/// The files added or changed in `tree` since the newest commit of
/// `head`'s history that some remote branch has.
async fn changed(root: &Path, head: &str, tree: &str) -> Vec<String> {
    let base = base_of(root, head).await;
    let base = base.as_deref().unwrap_or(EMPTY_TREE);
    let args = [
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=AM",
        base,
        tree,
    ];
    let Ok(listed) = git_env(root, "diff", &args, &[], STEP).await else {
        return Vec::new();
    };
    let paths = listed.split('\0').filter(|path| !path.is_empty());
    paths.map(str::to_string).collect()
}

/// The newest commit of `head`'s history some remote branch has: `head`
/// itself when it is on one, else the parent of the oldest commit no
/// remote has. `None` when no commit of it is on a remote.
async fn base_of(root: &Path, head: &str) -> Option<String> {
    let ahead = git(root, "rev-list", &["--reverse", head, "--not", "--remotes"])
        .await
        .ok()?;
    match ahead.lines().next() {
        None => git_ok(root, "rev-parse", &[head]).await,
        Some(oldest) => {
            git_ok(
                root,
                "rev-parse",
                &["-q", "--verify", &format!("{oldest}^")],
            )
            .await
        }
    }
}

/// Whether the blob `object` (`<tree>:<path>`) of `root` is text of at
/// most 1 MB that holds what looks like a secret.
async fn blob_looks_secret(root: &Path, object: &str) -> bool {
    let size = git_ok(root, "cat-file", &["-s", object]).await;
    let small = size
        .and_then(|size| size.parse::<u64>().ok())
        .is_some_and(|size| size <= MAX_FILE_BYTES);
    if !small {
        return false;
    }
    let Ok(text) = git_env(root, "cat-file", &["blob", object], &[], STEP).await else {
        return false;
    };
    !text.chars().take(8_000).any(|c| c == '\0') && looks_secret(&text)
}

/// Whether the file at `path` is text of at most 1 MB that holds what
/// looks like a secret.
async fn file_looks_secret(path: &Path) -> bool {
    let small = tokio::fs::symlink_metadata(path)
        .await
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE_BYTES);
    if !small {
        return false;
    }
    let Ok(bytes) = tokio::fs::read(path).await else {
        return false;
    };
    if bytes.iter().take(8_000).any(|&b| b == 0) {
        return false;
    }
    looks_secret(&String::from_utf8_lossy(&bytes))
}
