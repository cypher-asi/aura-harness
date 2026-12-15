//! The remote's default branch, for a repo whose target nothing names.
//!
//! [`remote_default`] only reads refs: `refs/remotes/origin/HEAD`, which
//! a clone sets to the branch the forge serves by default (unless that
//! is an agent's `aura/...` branch, which GitHub makes the default of an
//! empty repo it is pushed to first), else which of
//! `main` and `master` the repo has. [`learn_remote_default`] fills in a
//! missing `origin/HEAD` by asking the remote (`git remote set-head
//! origin --auto`), at most once every [`LEARN_EVERY`] per repo, so a
//! repo that was never cloned (an `origin` added by hand) learns it too.

use crate::config::GIT_TIMEOUT;
use crate::git;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The remote the default branch is read from.
const REMOTE: &str = "origin";
/// The ref a clone points at the remote's default branch.
const REMOTE_HEAD: &str = "refs/remotes/origin/HEAD";
/// The branches a repo without `origin/HEAD` is probed for, preferred
/// first when it has both.
const PROBED: [&str; 2] = ["main", "master"];
/// Least time between two asks of one repo's remote.
pub const LEARN_EVERY: Duration = Duration::from_secs(10 * 60);
/// Longest an ask of the remote may take.
const LEARN_TIMEOUT: Duration = Duration::from_secs(30);

/// When each repo's remote was last asked, by the folder it was asked in.
static ASKED: Mutex<Option<HashMap<PathBuf, Instant>>> = Mutex::new(None);

/// The remote's default branch as the repo `dir` knows it, without
/// asking the remote: `origin/HEAD`'s branch when it exists, else the
/// first of [`PROBED`] on origin, else the first a local branch has.
pub(super) async fn remote_default(dir: &Path) -> Option<String> {
    if let Some(branch) = origin_head(dir).await {
        return Some(branch);
    }
    for prefix in ["refs/remotes/origin/", "refs/heads/"] {
        for branch in PROBED {
            if has_ref(dir, &format!("{prefix}{branch}")).await {
                return Some(branch.to_string());
            }
        }
    }
    None
}

/// The branch `origin/HEAD` points at, when it points at one that exists
/// and isn't an agent's. GitHub makes the first branch pushed to an empty
/// repo its default, which there is an agent's `aura/...` branch, never a
/// target; the queue creates the real one with its first landing.
async fn origin_head(dir: &Path) -> Option<String> {
    let out = git::run(dir, &["symbolic-ref", "-q", REMOTE_HEAD], GIT_TIMEOUT)
        .await
        .ok()
        .filter(|out| out.ok)?;
    let pointed = out.stdout.trim();
    let branch = pointed.strip_prefix("refs/remotes/origin/")?;
    let agents = branch.starts_with(crate::scan::AGENT_BRANCH_PREFIX);
    if branch.is_empty() || branch == "HEAD" || agents || !has_ref(dir, pointed).await {
        return None;
    }
    Some(branch.to_string())
}

/// Whether `reference` names a commit in the repo `dir` is in.
pub(super) async fn has_ref(dir: &Path, reference: &str) -> bool {
    let commit = format!("{reference}^{{commit}}");
    git::run(
        dir,
        &["rev-parse", "--verify", "--quiet", &commit],
        GIT_TIMEOUT,
    )
    .await
    .is_ok_and(|out| out.ok && !out.stdout.is_empty())
}

/// Ask the remote for its default branch and point `origin/HEAD` at it,
/// when the repo `dir` is in has an `origin` but no `origin/HEAD`. Asks
/// at most once every [`LEARN_EVERY`] for a folder, within a timeout,
/// and never fails: a remote out of reach leaves the repo as it was.
/// Returns the branch `origin/HEAD` points at afterwards, if any.
pub async fn learn_remote_default(dir: &Path) -> Option<String> {
    if let Some(branch) = origin_head(dir).await {
        return Some(branch);
    }
    if !due(dir) {
        return None;
    }
    let has_origin = git::run(dir, &["remote", "get-url", REMOTE], GIT_TIMEOUT)
        .await
        .is_ok_and(|out| out.ok);
    if !has_origin {
        return None;
    }
    let asked = git::run(
        dir,
        &["remote", "set-head", REMOTE, "--auto"],
        LEARN_TIMEOUT,
    )
    .await;
    match asked {
        Ok(out) if out.ok => {}
        Ok(out) => {
            tracing::debug!(dir = %dir.display(), stderr = %out.stderr, "Could not learn origin's default branch");
        }
        Err(error) => {
            tracing::debug!(dir = %dir.display(), %error, "Could not learn origin's default branch");
        }
    }
    let learned = origin_head(dir).await;
    if let Some(branch) = &learned {
        tracing::info!(dir = %dir.display(), %branch, "Learned origin's default branch");
    }
    learned
}

/// Whether `dir`'s remote may be asked now; records the ask when it may.
fn due(dir: &Path) -> bool {
    let mut asked = ASKED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let asked = asked.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    match asked.get(dir) {
        Some(last) if now.duration_since(*last) < LEARN_EVERY => false,
        _ => {
            asked.insert(dir.to_path_buf(), now);
            true
        }
    }
}
