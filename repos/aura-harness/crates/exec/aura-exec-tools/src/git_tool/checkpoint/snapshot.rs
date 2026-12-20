//! The checkpoint's commit: the working tree written as a tree from a
//! scratch copy of the index, so the member's own index is never touched,
//! and committed on no branch.
//!
//! Untracked files `.gitignore` excludes are never in it (`git add -A`
//! honours it). When the uncommitted files together pass the size limit,
//! the largest untracked ones are left out until the rest fits (R7.2);
//! commits are always in, as the commit's first parent.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::push::check_branch_name;
use super::super::GitToolError;
use super::{
    git, git_env, git_ok, CheckpointRequest, FailKind, Failed, DETACHED, IDENTITY, MAX_LIST, STEP,
};

/// Numbers the scratch indexes of one process.
static SCRATCH: AtomicU64 = AtomicU64::new(0);

/// Where the workspace is: its branch and that branch's tip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Head {
    /// The branch, or [`DETACHED`]
    pub(super) branch: String,
    pub(super) head: String,
}

/// `root`'s branch and tip.
pub(super) async fn head_of(root: &Path) -> Result<Head, Failed> {
    let head = git(root, "rev-parse", &["-q", "--verify", "HEAD^{commit}"])
        .await
        .map_err(|e| Failed::new(FailKind::NotARepo, format!("no commit to checkpoint: {e}")))?;
    let branch = git_ok(root, "rev-parse", &["--abbrev-ref", "HEAD"])
        .await
        .filter(|name| name != "HEAD" && check_branch_name(name).is_ok())
        .unwrap_or_else(|| DETACHED.to_string());
    Ok(Head { branch, head })
}

/// A working tree written as a git tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tree {
    pub(super) tree: String,
    /// The untracked files that are not ignored, in it or not
    pub(super) untracked: Vec<String>,
    /// Untracked files left out of it
    pub(super) skipped: Vec<String>,
}

/// A scratch index, removed when dropped.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    /// A scratch copy of `root`'s index.
    async fn new(root: &Path) -> Result<Self, GitToolError> {
        let (index, scratch) = Self::beside_index(root).await?;
        if tokio::fs::try_exists(&index).await.unwrap_or(false) {
            tokio::fs::copy(&index, &scratch.0)
                .await
                .map_err(|e| GitToolError::Spawn("checkpoint scratch index", e))?;
        }
        Ok(scratch)
    }

    /// A scratch index with nothing in it yet, for a tree read into it.
    pub(super) async fn empty(root: &Path) -> Result<Self, GitToolError> {
        Ok(Self::beside_index(root).await?.1)
    }

    /// `root`'s index, and a scratch one named beside it.
    async fn beside_index(root: &Path) -> Result<(PathBuf, Self), GitToolError> {
        let index = git(root, "rev-parse", &["--git-path", "index"]).await?;
        let index = root.join(index);
        let n = SCRATCH.fetch_add(1, Ordering::Relaxed);
        let name = format!("aura-checkpoint-{}-{n}.index", std::process::id());
        let path = index.with_file_name(name);
        Ok((index, Self(path)))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // A scratch index left behind is only a stray file in .git.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Write `root`'s working tree as a tree, leaving out the untracked files
/// in `drop` and, past `max_bytes`, the largest untracked ones.
pub(super) async fn build_tree(
    root: &Path,
    max_bytes: u64,
    drop: &[String],
) -> Result<Tree, GitToolError> {
    let scratch = Scratch::new(root).await?;
    let index = scratch.0.to_string_lossy().into_owned();
    let env = [("GIT_INDEX_FILE", index.as_str())];
    let untracked = paths_z(
        &git_env(
            root,
            "ls-files",
            &["--others", "--exclude-standard", "-z"],
            &[],
            STEP,
        )
        .await?,
    );
    let changed = paths_z(&git_env(root, "diff", &["--name-only", "-z", "HEAD"], &[], STEP).await?);
    let mut skipped = over_limit(root, &untracked, &changed, max_bytes).await;
    for path in drop {
        if untracked.contains(path) && !skipped.contains(path) {
            skipped.push(path.clone());
        }
    }
    let excludes: Vec<String> = skipped
        .iter()
        .map(|path| format!(":(exclude,literal){path}"))
        .collect();
    let mut args = vec!["-A", "--ignore-errors", "--", "."];
    args.extend(excludes.iter().map(String::as_str));
    if let Err(error) = git_env(root, "add", &args, &env, STEP).await {
        if super::LOCAL_ONLY.try_with(|()| ()).is_ok() {
            return Err(error);
        }
        // Files that couldn't be read are left out; the rest is written.
        tracing::warn!(%error, "checkpoint: some files could not be added");
    }
    let tree = git_env(root, "write-tree", &[], &env, STEP).await?;
    Ok(Tree {
        tree: tree.trim().to_string(),
        untracked,
        skipped,
    })
}

/// The paths of a `-z` listing.
pub(super) fn paths_z(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
}

/// The untracked files to leave out so `untracked` and `changed` together
/// fit in `max_bytes`: the largest first.
async fn over_limit(
    root: &Path,
    untracked: &[String],
    changed: &[String],
    max_bytes: u64,
) -> Vec<String> {
    let mut total = 0u64;
    for path in changed {
        total = total.saturating_add(size_of(root, path).await);
    }
    let mut sized = Vec::with_capacity(untracked.len());
    for path in untracked {
        let size = size_of(root, path).await;
        total = total.saturating_add(size);
        sized.push((size, path));
    }
    if total <= max_bytes {
        return Vec::new();
    }
    sized.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut skipped = Vec::new();
    for (size, path) in sized {
        if total <= max_bytes {
            break;
        }
        total -= size;
        skipped.push(path.clone());
    }
    skipped
}

/// The size of `path` under `root`; 0 when it is gone.
async fn size_of(root: &Path, path: &str) -> u64 {
    tokio::fs::symlink_metadata(root.join(path))
        .await
        .map_or(0, |meta| meta.len())
}

/// Commit `tree` on no branch with `parents`.
pub(super) async fn commit(
    root: &Path,
    tree: &str,
    parents: &[&str],
    message: &str,
) -> Result<String, GitToolError> {
    let mut args = vec![tree, "--no-gpg-sign"];
    for parent in parents {
        args.extend(["-p", parent]);
    }
    args.extend(["-m", message]);
    let sha = git_env(root, "commit-tree", &args, &IDENTITY, STEP).await?;
    Ok(sha.trim().to_string())
}

/// What the checkpoint's message says: its trailers, never file contents.
pub(super) fn message(
    request: &CheckpointRequest,
    head: &Head,
    skipped: &[String],
    flagged: &[String],
) -> String {
    let mut text = format!(
        "aura checkpoint of {}\n\nAura-Member: {}\nAura-Branch: {}\nAura-Head: {}\nAura-Time: {}\n",
        head.branch, request.member, head.branch, head.head, request.now_ms
    );
    for path in skipped.iter().take(MAX_LIST) {
        text.push_str(&format!("Aura-Skipped: {}\n", one_line(path)));
    }
    for path in flagged.iter().take(MAX_LIST) {
        text.push_str(&format!("Aura-Flagged: {}\n", one_line(path)));
    }
    text
}

fn one_line(path: &str) -> String {
    path.replace(['\n', '\r'], " ")
}

/// The value of the first `key: value` trailer line of `message`.
pub(super) fn trailer<'a>(message: &'a str, key: &str) -> Option<&'a str> {
    message.lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(": "))
            .map(str::trim)
    })
}
