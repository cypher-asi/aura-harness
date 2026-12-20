//! `publish_branch` — the hub putting a branch on `origin` for a cloud
//! machine that has no `origin` of its own.
//!
//! A managed cloud machine's workspace is seeded from a bundle: it has
//! no remote and holds no credential, so `git_ship` there commits and
//! pushes nothing ([`super::ship`]). The hub brings the branch's commits
//! into the project's clone on the user's computer and calls
//! [`publish_branch`], which pushes them with git's own credentials
//! there.
//!
//! Invariants:
//! - Only refs move: never the working tree, the index or the branch
//!   checked out in `repo`. Here, only the remote-tracking refs of the
//!   branch and of the queue's target, by fetch.
//! - A [`PROTECTED_BRANCHES`] branch or the queue's target is refused
//!   before git contacts the remote.
//! - `origin`'s branch is replaced only when every commit it has that
//!   the published one lacks is a merge or is on the target already:
//!   the tested merge the queue leaves on a pull request's branch. Any
//!   other commit there refuses the push
//!   ([`GitToolError::RemoteDiverged`]), and the replacement is leased
//!   on the tip that was checked.
//!
//! [`PROTECTED_BRANCHES`]: super::PROTECTED_BRANCHES

use std::path::Path;
use std::time::Duration;

use tracing::{info, instrument};

use super::branches::git_ok;
use super::executor::spawn_git;
use super::push::{check_branch_name, remote_url, RetriedPush, REMOTE};
use super::{check_not_protected, check_not_queue_target, GitToolError, PushPolicy};

/// Limit on each local read (`rev-parse`, `merge-base`, `rev-list`).
const LOCAL_TIMEOUT: Duration = Duration::from_secs(30);
/// Most of `origin`'s commits named in a refusal.
const MAX_NAMED: usize = 5;

/// How a branch reached `origin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Published {
    /// `origin`'s branch held the commit already; nothing was pushed.
    AlreadyThere,
    /// The branch was created or fast-forwarded.
    Pushed,
    /// `origin`'s branch held only merges on top of older work of the
    /// branch; it now points at the commit.
    Replaced,
}

/// Make `origin`'s `branch` hold `head`, a commit `repo` already has.
///
/// # Errors
/// [`GitToolError::ProtectedBranch`] for a protected branch or the
/// queue's target, [`GitToolError::NoOrigin`] without `origin`,
/// [`GitToolError::InvalidArg`] when `head` is no commit of `repo`,
/// [`GitToolError::RemoteDiverged`] when `origin`'s branch has work the
/// commit lacks, and the push's own failures otherwise.
#[instrument(skip_all, fields(op = "publish", %branch))]
pub async fn publish_branch(
    repo: &Path,
    branch: &str,
    head: &str,
    policy: PushPolicy,
) -> Result<Published, GitToolError> {
    check_branch_name(branch)?;
    check_not_protected(branch)?;
    check_commit(repo, head).await?;
    check_not_queue_target(repo, branch).await?;
    let remote = remote_url(repo, LOCAL_TIMEOUT).await?;

    let network = policy.per_attempt_timeout;
    let lease = match fetch_tracking(repo, branch, network).await? {
        None => None,
        Some(there) if is_ancestor(repo, head, &there).await? => {
            info!(%head, "origin's branch holds the commit already");
            return Ok(Published::AlreadyThere);
        }
        Some(there) if is_ancestor(repo, &there, head).await? => None,
        Some(there) => {
            refuse_work_of_others(repo, branch, head, &there, network).await?;
            Some(format!("--force-with-lease=refs/heads/{branch}:{there}"))
        }
    };

    let refspec = format!("{head}:refs/heads/{branch}");
    let mut args: Vec<&str> = lease.as_deref().into_iter().collect();
    args.extend([REMOTE, refspec.as_str()]);
    let push = RetriedPush {
        remote: &remote,
        branch,
        policy,
        cloud: true,
    };
    let attempt = push.run(repo, &args).await?;
    let replaced = lease.is_some();
    info!(%remote, %head, attempt, replaced, "published a cloud machine's branch");
    Ok(if replaced {
        Published::Replaced
    } else {
        Published::Pushed
    })
}

/// Refuse a `head` that is not the full id of a commit `repo` has.
async fn check_commit(repo: &Path, head: &str) -> Result<(), GitToolError> {
    let invalid = |reason: &str| GitToolError::InvalidArg {
        name: "head",
        reason: format!("{head:?} {reason}"),
    };
    if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid("is not a full commit id"));
    }
    let commit = format!("{head}^{{commit}}");
    let found = spawn_git(
        repo,
        "rev-parse",
        &["--verify", "--quiet", &commit],
        LOCAL_TIMEOUT,
        "rev-parse",
    )
    .await?;
    if found.status.success() {
        Ok(())
    } else {
        Err(invalid("is not a commit of this repository"))
    }
}

/// Fetch `origin`'s `branch` into its remote-tracking ref and return its
/// tip; `None` when `origin` has no such branch.
async fn fetch_tracking(
    repo: &Path,
    branch: &str,
    timeout: Duration,
) -> Result<Option<String>, GitToolError> {
    let tracking = format!("refs/remotes/{REMOTE}/{branch}");
    let spec = format!("+refs/heads/{branch}:{tracking}");
    let args = ["--no-tags", "--no-write-fetch-head", REMOTE, spec.as_str()];
    match git_ok(repo, "fetch", &args, timeout).await {
        Ok(_) => {}
        Err(GitToolError::NonZeroExit { stderr, .. })
            if stderr
                .to_ascii_lowercase()
                .contains("couldn't find remote ref") =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    let tip = git_ok(repo, "rev-parse", &["--verify", &tracking], LOCAL_TIMEOUT).await?;
    Ok(Some(tip))
}

/// Whether `ancestor` is `descendant` or one of its ancestors.
async fn is_ancestor(repo: &Path, ancestor: &str, descendant: &str) -> Result<bool, GitToolError> {
    let out = spawn_git(
        repo,
        "merge-base",
        &["--is-ancestor", ancestor, descendant],
        LOCAL_TIMEOUT,
        "merge-base",
    )
    .await?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        code => Err(GitToolError::NonZeroExit {
            op: "merge-base",
            exit_code: code.unwrap_or(-1),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        }),
    }
}

/// Fail when `there`, `origin`'s tip of `branch`, has a commit that
/// `head` lacks and that is neither a merge nor on the queue's target:
/// someone's work, which replacing the branch would drop.
async fn refuse_work_of_others(
    repo: &Path,
    branch: &str,
    head: &str,
    there: &str,
    network: Duration,
) -> Result<(), GitToolError> {
    let target = aura_exec_merge_queue::resolve_target(repo).await;
    let landed = fetch_tracking(repo, &target, network)
        .await?
        .map(|_| format!("refs/remotes/{REMOTE}/{target}"));
    let limit = format!("--max-count={MAX_NAMED}");
    let mut args = vec!["--no-merges", limit.as_str(), there, "--not", head];
    args.extend(landed.as_deref());
    let listed = git_ok(repo, "rev-list", &args, LOCAL_TIMEOUT).await?;
    let commits: Vec<String> = listed
        .lines()
        .map(|id| id.chars().take(12).collect())
        .collect();
    if commits.is_empty() {
        return Ok(());
    }
    Err(GitToolError::RemoteDiverged {
        branch: branch.to_string(),
        commits,
    })
}
