//! Bringing a member's newest checkpoint back into a workspace (R3).
//!
//! The member's `refs/aura/wip/<member>/*` are fetched and the newest by
//! its `Aura-Time` trailer is taken: S, its first parent P (the branch
//! tip) and its tree T (the working tree). Then:
//!
//! - `HEAD` is P and the working tree is T: nothing to do.
//! - The workspace has uncommitted changes of its own: nothing is
//!   overwritten, the checkpoint stays on the remote.
//! - `HEAD` moved past P with commits of its own that no remote has, or
//!   moved past P while the checkpoint holds no uncommitted files: the
//!   workspace is newer.
//! - Otherwise the checkpoint wins (R3.3), whatever a placement did to
//!   the branch before (a reset to the target, a merge of it): the old
//!   tip, when nothing else holds it, is kept at
//!   `refs/aura/displaced/<branch>`, the branch is checked out at P and
//!   the working tree made T, unstaged, so the files are exactly as saved.

use std::path::Path;

use super::super::push::check_branch_name;
use super::remote::is_ancestor;
use super::snapshot::{build_tree, trailer};
use super::{
    git, git_env, git_ok, is_member_id, lines, Restore, RestoreState, DETACHED, DISPLACED_PREFIX,
    MAX_LIST, NETWORK, STEP, WIP_PREFIX,
};

/// The checkpoint a restore brings back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    sha: String,
    at_ms: u64,
    branch: String,
    /// Its first parent: the branch tip
    head: String,
    tree: String,
}

/// Restore `member`'s newest checkpoint from `origin` into `root`, as
/// the module says. Never fails: a restore that couldn't be done says
/// why in its [`RestoreState::Failed`] report.
pub async fn restore(root: &Path, member: &str) -> Restore {
    if !is_member_id(member) {
        return Restore::only(RestoreState::Failed, format!("{member:?} is no member id"));
    }
    let refspec = format!("+{WIP_PREFIX}{member}/*:{WIP_PREFIX}{member}/*");
    let fetched = git_env(
        root,
        "fetch",
        &["-q", "--no-tags", "origin", &refspec],
        &[],
        NETWORK,
    )
    .await;
    if let Err(error) = fetched {
        let why = super::mask_credentials(&error.to_string());
        return Restore::only(
            RestoreState::Failed,
            format!("its checkpoints couldn't be fetched: {why}"),
        );
    }
    match newest(root, member).await {
        Some(found) => apply(root, found).await,
        None => Restore::only(
            RestoreState::NoCheckpoint,
            "it has no checkpoint on the remote",
        ),
    }
}

/// Apply only the broker-selected commit, never a local WIP ref or replacement.
/// Invalid object names, trailers and unreadable status fail closed.
pub async fn restore_exact(root: &Path, member: &str, reference: &str, sha: &str) -> Restore {
    super::LOCAL_ONLY
        .scope((), async {
            let failed = || Restore::only(RestoreState::Failed, "invalid managed checkpoint");
            if !is_member_id(member)
                || sha.len() != 40
                || !sha.bytes().all(|c| c.is_ascii_hexdigit())
            {
                return failed();
            }
            let Some(found) = read(root, sha).await else {
                return failed();
            };
            let Some(message) = git_ok(root, "log", &["-1", "--format=%B", sha]).await else {
                return failed();
            };
            if trailer(&message, "Aura-Member") != Some(member)
                || trailer(&message, "Aura-Head") != Some(found.head.as_str())
                || super::wip_ref(member, &found.branch) != reference
                || check_branch_name(&found.branch).is_err()
            {
                return failed();
            }
            apply(root, found).await
        })
        .await
}

/// The newest of `member`'s checkpoints here.
async fn newest(root: &Path, member: &str) -> Option<Found> {
    let prefix = format!("{WIP_PREFIX}{member}/");
    let listed = git_ok(root, "for-each-ref", &["--format=%(objectname)", &prefix]).await?;
    let mut best: Option<Found> = None;
    for sha in listed.lines().map(str::trim).filter(|sha| !sha.is_empty()) {
        let Some(found) = read(root, sha).await else {
            continue;
        };
        if best.as_ref().is_none_or(|best| found.at_ms > best.at_ms) {
            best = Some(found);
        }
    }
    best
}

/// The checkpoint `sha`, from its commit.
async fn read(root: &Path, sha: &str) -> Option<Found> {
    let message = git_ok(root, "log", &["-1", "--format=%B", sha]).await?;
    let at_ms = trailer(&message, "Aura-Time")?.parse().ok()?;
    let branch = trailer(&message, "Aura-Branch")?.to_string();
    let head = git_ok(root, "rev-parse", &[&format!("{sha}^1")]).await?;
    let tree = git_ok(root, "rev-parse", &[&format!("{sha}^{{tree}}")]).await?;
    Some(Found {
        sha: sha.to_string(),
        at_ms,
        branch,
        head,
        tree,
    })
}

async fn dirty_files(root: &Path) -> Result<Vec<String>, super::GitToolError> {
    git_env(
        root,
        "status",
        &[
            "--porcelain",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
        &[],
        STEP,
    )
    .await
    .map(|out| lines(&out))
}

/// Bring `found` into `root`, or say why not.
async fn apply(root: &Path, found: Found) -> Restore {
    let current = git_ok(root, "rev-parse", &["-q", "--verify", "HEAD^{commit}"]).await;
    let Ok(dirty) = dirty_files(root).await else {
        return Restore::only(RestoreState::Failed, "workspace status unavailable");
    };
    let mut report = Restore {
        sha: Some(found.sha.clone()),
        at_ms: Some(found.at_ms),
        branch: Some(found.branch.clone()),
        head: Some(found.head.clone()),
        replaced: current.clone(),
        ..Restore::only(RestoreState::Restored, "")
    };
    if let Some(state) = keep(root, &found, current.as_deref(), dirty.is_empty()).await {
        report.state = state;
        report.message = match state {
            RestoreState::AlreadyThere => "the workspace already holds its newest checkpoint",
            RestoreState::WorkspaceNewer => {
                "the workspace's own commits are newer than its checkpoint"
            }
            _ => "the workspace has uncommitted changes of its own, so it was left as it is",
        }
        .to_string();
        return report;
    }
    match put(root, &found, current.as_deref()).await {
        Ok(displaced) => {
            report.displaced = displaced;
            report.ahead = ahead_of(root, &found.head).await;
            report.files = files_of(root, &found).await;
            report.message = format!(
                "restored branch {} at {} with {} uncommitted file(s)",
                found.branch,
                short(&found.head),
                report.files.len()
            );
        }
        Err(why) => {
            report.state = RestoreState::Failed;
            report.message = super::mask_credentials(&why);
        }
    }
    report
}

/// What the workspace keeps instead of the checkpoint, if anything.
async fn keep(
    root: &Path,
    found: &Found,
    current: Option<&str>,
    clean: bool,
) -> Option<RestoreState> {
    let Some(current) = current else {
        return (!clean).then_some(RestoreState::RefusedDirty);
    };
    if current == found.head {
        let now = build_tree(root, u64::MAX, &[]).await.ok()?;
        if now.tree == found.tree {
            return Some(RestoreState::AlreadyThere);
        }
    }
    if !clean {
        return Some(RestoreState::RefusedDirty);
    }
    let saved_files = git_ok(root, "rev-parse", &[&format!("{}^{{tree}}", found.head)])
        .await
        .is_some_and(|tree| tree != found.tree);
    let past = current != found.head && is_ancestor(root, &found.head, current).await;
    // Commits of its own past the checkpoint are newer work; merges of
    // the target a placement made are not, and give way to saved files.
    let newer = past
        && (!saved_files
            || own_commits(root, current, &found.head)
                .await
                .is_none_or(|list| !list.is_empty()));
    newer.then_some(RestoreState::WorkspaceNewer)
}

/// Commits of `tip` past `base` that are no merge and on no remote.
async fn own_commits(root: &Path, tip: &str, base: &str) -> Option<String> {
    git_ok(
        root,
        "rev-list",
        &["-n", "1", "--no-merges", tip, "--not", base, "--remotes"],
    )
    .await
}

/// Check the branch out at the checkpoint and its files out as saved.
/// Returns where the commits it moved off are kept, if any.
async fn put(root: &Path, found: &Found, current: Option<&str>) -> Result<Option<String>, String> {
    let named = found.branch != DETACHED && check_branch_name(&found.branch).is_ok();
    let mut displaced = None;
    let old_tip = if named {
        git_ok(
            root,
            "rev-parse",
            &["-q", "--verify", &format!("refs/heads/{}", found.branch)],
        )
        .await
    } else {
        current.map(str::to_string)
    };
    if let Some(tip) = old_tip.filter(|tip| *tip != found.head) {
        let commits = own_commits(root, &tip, &found.head)
            .await
            .ok_or("cannot inspect prior commits")?;
        if !commits.is_empty() {
            let name = format!("{DISPLACED_PREFIX}{}", found.branch);
            git(root, "update-ref", &[&name, &tip])
                .await
                .map_err(|e| e.to_string())?;
            displaced = Some(name);
        }
    }
    let checkout: Vec<&str> = if named {
        vec!["-q", "-B", &found.branch, &found.head]
    } else {
        vec!["-q", "--detach", &found.head]
    };
    git(root, "checkout", &checkout)
        .await
        .map_err(|e| e.to_string())?;
    git(root, "read-tree", &["-u", "--reset", &found.tree])
        .await
        .map_err(|e| e.to_string())?;
    git(root, "reset", &["-q"])
        .await
        .map_err(|e| e.to_string())?;
    Ok(displaced)
}

/// Commits of `head` on no remote branch, one line each.
async fn ahead_of(root: &Path, head: &str) -> Vec<String> {
    let limit = MAX_LIST.to_string();
    git_ok(
        root,
        "log",
        &["--format=%h %s", "-n", &limit, head, "--not", "--remotes"],
    )
    .await
    .map(|out| lines(&out))
    .unwrap_or_default()
}

/// The uncommitted and untracked files the checkpoint held.
async fn files_of(root: &Path, found: &Found) -> Vec<String> {
    git_ok(root, "diff", &["--name-only", &found.head, &found.tree])
        .await
        .map(|out| lines(&out))
        .unwrap_or_default()
}

/// The first 8 characters of a commit id.
#[must_use]
pub(crate) fn short(sha: &str) -> &str {
    sha.get(..8).unwrap_or(sha)
}
