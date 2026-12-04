//! Clearing the git lock files a dead run left behind.
//!
//! Git takes `<file>.lock` next to each ref, index or config it changes
//! and removes it when it ends, even on SIGTERM; a SIGKILL leaves it. The
//! queue's git calls are killed on drop (`git.rs`), so a run cut off by a
//! crash, a kill, an abort or a stall can leave a lock, and the next git
//! call on that ref then fails ("cannot lock ref"), failing its entry or
//! keeping the runner from its landing lease.
//!
//! ## Invariants
//!
//! - Nothing is removed while a git process works in the repo: one whose
//!   name starts with `git`, not a zombie, with its folder under the
//!   repo's top, its common git dir or the queue's work folder
//!   ([`procs`]). That covers git left running by a parent that crashed,
//!   which no count kept in memory would know of. [`clear`] waits up to
//!   its `wait` for them to end, then leaves every lock in place.
//! - A lock is only removed if it is the file listed before the process
//!   check (same inode, same modification time): a lock taken by a git
//!   that started after the check is never touched.
//! - Only locks in the [`LockScope`] are listed, and never anything in
//!   `<common>/aura/`, where the queue keeps its own held file locks.
//! - The walk never follows a symlink.
//!
//! ## Failure modes
//!
//! Where processes can't be listed (anything but Linux, or a `/proc` that
//! can't be read) nothing is removed ([`Cleanup::Unsupported`]), as
//! before this module. A lock that can't be removed is logged and the
//! others still are.

use crate::repo::RepoPaths;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

mod procs;
#[cfg(test)]
mod tests;

/// Longest [`clear`] waits for git at work in the repo to end, at a
/// processor's start or after a stall.
pub(crate) const CLEAR_WAIT: Duration = Duration::from_secs(20);
/// How often a busy repo is looked at again.
const LOOK: Duration = Duration::from_millis(200);
/// The queue's own folder in the common dir: never cleared.
const QUEUE_DIR: &str = "aura";

/// Which of the repo's git locks the queue may clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LockScope {
    /// Only the queue's own: its private `refs/aura-queue/*` refs and its
    /// worktree's. The user's repo, where the app's local queue runs.
    #[default]
    QueueOwned,
    /// Every git lock in the clone: a runner's, which no one else uses.
    WholeClone,
}

/// What [`clear`] did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cleanup {
    /// These stale locks were removed (none, when there were none)
    Cleared(Vec<PathBuf>),
    /// Git still worked in the repo after the wait; nothing was removed
    Busy {
        /// One such git process
        pid: u32,
    },
    /// Processes can't be listed here, so nothing was removed
    Unsupported,
}

/// A lock file as it was listed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    path: PathBuf,
    identity: Identity,
}

/// What tells a file apart from one made again at the same path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Identity {
    inode: u64,
    modified: Option<SystemTime>,
}

/// Remove the stale git locks in `scope` of `repo`, once no git process
/// works in it, waiting up to `wait` for that.
pub(crate) async fn clear(repo: &RepoPaths, scope: LockScope, wait: Duration) -> Cleanup {
    let listing = (repo.clone(), scope);
    let found = blocking(Vec::new(), move || candidates(&listing.0, listing.1)).await;
    if found.is_empty() {
        return Cleanup::Cleared(Vec::new());
    }
    let paths = repo.clone();
    let roots = blocking(Vec::new(), move || roots(&paths)).await;
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let scanning = roots.clone();
        let scan = blocking(Err(std::io::ErrorKind::Other.into()), move || {
            procs::live_git_in(&scanning)
        })
        .await;
        match scan {
            Ok(None) => break,
            Ok(Some(pid)) if tokio::time::Instant::now() >= deadline => {
                return Cleanup::Busy { pid };
            }
            Ok(Some(_)) => tokio::time::sleep(LOOK).await,
            Err(error) => {
                tracing::debug!(%error, "Can't list processes; leaving git's lock files alone");
                return Cleanup::Unsupported;
            }
        }
    }
    Cleanup::Cleared(blocking(Vec::new(), move || remove_unchanged(&found)).await)
}

/// [`clear`] with [`CLEAR_WAIT`], saying what it did in the log.
pub(crate) async fn clear_logged(repo: &RepoPaths, scope: LockScope) {
    match clear(repo, scope, CLEAR_WAIT).await {
        Cleanup::Cleared(removed) if removed.is_empty() => {}
        Cleanup::Cleared(removed) => {
            let paths: Vec<String> = removed.iter().map(|p| p.display().to_string()).collect();
            tracing::info!(locks = %paths.join(", "), "Removed git locks a cut-off run left behind");
        }
        Cleanup::Busy { pid } => tracing::warn!(
            pid,
            wait_s = CLEAR_WAIT.as_secs(),
            "Git still works in the merge queue's repo; its lock files stay"
        ),
        Cleanup::Unsupported => {}
    }
}

/// Run blocking file work off the async threads; `fallback` if it panicked.
async fn blocking<T: Send + 'static>(fallback: T, work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(error) => {
            tracing::warn!(%error, "Looking for stale git locks failed");
            fallback
        }
    }
}

/// The folders a git process at work in the repo is in: the top, the
/// common dir and the work folder, as the kernel names them.
fn roots(repo: &RepoPaths) -> Vec<PathBuf> {
    [repo.top.as_path(), repo.common.as_path(), repo.work()]
        .into_iter()
        .map(|root| std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()))
        .collect()
}

/// Every lock file in `scope` of `repo`, as it is now.
fn candidates(repo: &RepoPaths, scope: LockScope) -> Vec<Candidate> {
    let common = &repo.common;
    let mut found = Vec::new();
    for dir in ["refs/aura-queue", "logs/refs/aura-queue"] {
        walk(&common.join(dir), true, &mut found);
    }
    if let Some(admin) = worktree_admin(&repo.worktree(), common) {
        walk(&admin, true, &mut found);
    }
    if scope == LockScope::WholeClone {
        walk(common, false, &mut found);
        for dir in ["refs", "logs", "worktrees"] {
            walk(&common.join(dir), true, &mut found);
        }
        for dir in ["objects/info", "objects/pack"] {
            walk(&common.join(dir), false, &mut found);
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found.dedup_by(|a, b| a.path == b.path);
    let queue_dir = common.join(QUEUE_DIR);
    found.retain(|candidate| !candidate.path.starts_with(&queue_dir));
    found
}

/// The admin folder of the queue's worktree in the common dir
/// (`<common>/worktrees/<name>`), as its `.git` file names it; `None`
/// when there is none, or it names a folder anywhere else.
fn worktree_admin(worktree: &Path, common: &Path) -> Option<PathBuf> {
    let link = std::fs::read_to_string(worktree.join(".git")).ok()?;
    let named = link.trim().strip_prefix("gitdir:")?.trim();
    let admin = std::fs::canonicalize(worktree.join(named)).ok()?;
    let worktrees = std::fs::canonicalize(common.join("worktrees")).ok()?;
    (admin.starts_with(&worktrees) && admin != worktrees).then_some(admin)
}

/// Add the `*.lock` files in `dir` to `found`, and in its folders too
/// when `deep`; symlinks are skipped.
fn walk(dir: &Path, deep: bool, found: &mut Vec<Candidate>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            if deep {
                walk(&path, true, found);
            }
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "lock") {
            if let Some(identity) = identity_of(&path) {
                found.push(Candidate { path, identity });
            }
        }
    }
}

/// The file at `path` as it is now; `None` when it is gone or not a file.
fn identity_of(path: &Path) -> Option<Identity> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(Identity {
        inode: inode(&meta),
        modified: meta.modified().ok(),
    })
}

#[cfg(unix)]
fn inode(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(meta)
}

#[cfg(not(unix))]
fn inode(_meta: &std::fs::Metadata) -> u64 {
    0
}

/// Remove each of `found` that is still the file it was listed as;
/// returns those removed.
fn remove_unchanged(found: &[Candidate]) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for candidate in found {
        if identity_of(&candidate.path) != Some(candidate.identity) {
            continue;
        }
        match std::fs::remove_file(&candidate.path) {
            Ok(()) => removed.push(candidate.path.clone()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %candidate.path.display(), %error, "Could not remove a stale git lock");
            }
        }
    }
    removed
}
