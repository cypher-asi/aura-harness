//! The merge queue's target in a workspace its hub seeded.
//!
//! A managed cloud machine's workspace has no `origin`: it can't fetch
//! the target, so a branch there would start and ship from the commit
//! the machine was seeded at for as long as the machine lives. Its hub
//! can fetch. Asked through the workspace's [`ShipRelay`], the hub sends
//! the target's commits the machine lacks, and the node keeps them at
//! [`TARGET_REFS`]`/<target>`. `git_ship` merges that ref before it
//! ships and `git_start_task` starts from it.
//!
//! # Invariants
//!
//! - Only a workspace without `origin` that has the seed's ref
//!   ([`SEEDED_REF`]) asks: one with a remote fetches for itself, and a
//!   plain local repository without one is left alone.
//! - A hub that can't send the target (an app from before the call, a
//!   project without `origin`, no link) stops nothing: the ship and the
//!   task go on from what the machine has, and the answer says so.
//! - Nothing here moves a ref: the node writes [`TARGET_REFS`], on the
//!   hub's upload.

use std::path::Path;
use std::time::Duration;

use tracing::{info, warn};

use super::executor::spawn_git;
use super::push::remote_url;
use super::{GitToolError, ShipRelay};

/// Where a seeded workspace keeps the target's commits its hub sent,
/// `<TARGET_REFS>/<target>`.
pub(super) const TARGET_REFS: &str = "refs/aura/target";
/// Where a seeded workspace notes the commit of each branch its hub
/// published, `<PUBLISHED_REFS>/<branch>`: those commits are off the
/// machine, as a pushed branch's are.
pub(super) const PUBLISHED_REFS: &str = "refs/aura/published";
/// Where a seeded workspace keeps the commit its hub seeded it at.
pub(super) const SEEDED_REF: &str = "refs/aura/hub-head";

/// What asking the hub for the newest target came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Latest {
    /// Not asked: the workspace was not seeded by a hub, or has none
    NotAsked,
    /// The machine has the target as `origin` has it, at this commit
    At(String),
    /// The hub could not send it: why
    Unavailable(String),
}

/// The ref the hub's copy of `target` is kept at.
pub(super) fn target_ref(target: &str) -> String {
    format!("{TARGET_REFS}/{target}")
}

/// The commit `rev` names in `workspace`, when it names one.
pub(super) async fn commit_of(
    workspace: &Path,
    rev: &str,
    timeout: Duration,
) -> Result<Option<String>, GitToolError> {
    let commit = format!("{rev}^{{commit}}");
    let args = ["-q", "--verify", commit.as_str()];
    let out = spawn_git(workspace, "rev-parse", &args, timeout, "rev-parse").await?;
    Ok(out
        .status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// Have the hub of the seeded `workspace` send the newest `target`
/// through `relay`. On [`Latest::At`] the commit is in the workspace.
///
/// # Errors
/// When the repository can't be read.
pub(super) async fn latest_target(
    workspace: &Path,
    target: &str,
    relay: Option<&dyn ShipRelay>,
    timeout: Duration,
) -> Result<Latest, GitToolError> {
    let Some(relay) = relay else {
        return Ok(Latest::NotAsked);
    };
    // A workspace with `origin` fetches the target itself.
    match remote_url(workspace, timeout).await {
        Err(GitToolError::NoOrigin) => {}
        Ok(_) => return Ok(Latest::NotAsked),
        Err(err) => return Err(err),
    }
    let kept = commit_of(workspace, &target_ref(target), timeout).await?;
    let have = match kept {
        Some(commit) => commit,
        None => match commit_of(workspace, SEEDED_REF, timeout).await? {
            Some(commit) => commit,
            None => return Ok(Latest::NotAsked),
        },
    };
    let tip = match relay.latest_target(target, &have).await {
        Ok(Some(tip)) => tip,
        Ok(None) => return Ok(Latest::NotAsked),
        Err(why) => {
            warn!(%target, %why, "the hub did not send the newest target");
            return Ok(Latest::Unavailable(why));
        }
    };
    let is_id = tip.len() >= 40 && tip.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_id || commit_of(workspace, &tip, timeout).await?.is_none() {
        let why = format!("its upload of {target} did not arrive here");
        warn!(%target, %tip, "the hub named a target commit this workspace lacks");
        return Ok(Latest::Unavailable(why));
    }
    info!(%target, %tip, "the hub sent the newest target");
    Ok(Latest::At(tip))
}

/// Note that `branch` at `head` is published: the hub holds the commit.
/// A note that can't be written is logged and no more; the commits then
/// read as unpushed until the next ship.
pub(super) async fn note_published(workspace: &Path, branch: &str, head: &str, timeout: Duration) {
    let reference = format!("{PUBLISHED_REFS}/{branch}");
    let noted = spawn_git(
        workspace,
        "update-ref",
        &[&reference, head],
        timeout,
        "update-ref",
    )
    .await;
    if !noted.is_ok_and(|out| out.status.success()) {
        warn!(%branch, %head, "could not note the published commit");
    }
}

/// The first seven characters of `commit`, for a sentence.
pub(super) fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}
