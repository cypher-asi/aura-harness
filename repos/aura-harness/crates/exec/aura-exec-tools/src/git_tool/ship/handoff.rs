//! Shipping from a workspace that has no `origin`.
//!
//! A managed cloud machine's workspace is seeded from a bundle: it has
//! no remote and holds no credential, so the ship can't push. Its hub,
//! the app on the user's computer, publishes the branch instead
//! ([`crate::git_tool::publish_branch`]), asked through a [`ShipRelay`]
//! while the tool call runs.
//!
//! # Invariants
//!
//! - With a relay, a ship reports its branch queued only once the hub
//!   answered that it holds the commit. Any other outcome fails the tool
//!   ([`GitToolError::NotPublished`]); the commit stays on the branch.
//! - Without a relay the workspace is a plain local repository with no
//!   remote: its branch is queued for a local landing, as before.
//! - A workspace its hub seeded runs the pre-ship check of the commit it
//!   was seeded at before the relay is asked
//!   ([`check_preship_seeded`]), within what is left until the ship's
//!   deadline after [`PUSH_RESERVE_MAX`], kept back for the hub's push.
//!   A check that fails stops the ship with nothing published.
//! - Before that check, the newest target the hub can send is merged
//!   into the branch ([`crate::git_tool::target_home`]); a conflict
//!   aborts the merge and stops the ship. A hub that can't send it
//!   stops nothing.
//! - A branch the hub published is noted in the workspace, so its
//!   commits no longer read as unpushed there.

use std::path::Path;

use async_trait::async_trait;
use tokio::time::Instant;
use tracing::info;

use super::merge::merge_rev;
use super::{
    head_commit, GitToolError, PreshipHook, ShipRequest, Shipped, NO_ORIGIN, PUSH_RESERVE_MAX,
};
use crate::git_tool::preship::check_preship_seeded;
use crate::git_tool::target_home::{latest_target, note_published, short, target_ref, Latest};

/// Publishes a branch shipped where there is no `origin`: on a cloud
/// machine, its hub.
#[async_trait]
pub trait ShipRelay: Send + Sync {
    /// Have `branch` at commit `head` published. Returns the remote it
    /// is on now (`origin`), or `None` when the project it belongs to
    /// has no remote and keeps the commit for a local landing.
    ///
    /// # Errors
    /// Why it was not published, for the agent to read.
    async fn publish(&self, branch: &str, head: &str) -> Result<Option<String>, String>;

    /// Have the newest commits of `target`, the merge queue's target,
    /// sent to this workspace, which has it up to commit `have`
    /// ([`crate::git_tool::target_home`]). Returns the target's commit,
    /// which is in the workspace by then, or `None` from a relay that
    /// has no way to send it.
    ///
    /// # Errors
    /// Why the target could not be sent.
    async fn latest_target(&self, _target: &str, _have: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// What a ship runs through instead of doing it here.
#[derive(Clone, Copy, Default)]
pub struct ShipHooks<'a> {
    /// Runs the pre-ship check on the merge runner ([`crate::git_tool::preship`]).
    pub preship: Option<&'a dyn PreshipHook>,
    /// Publishes the branch of a workspace without `origin` ([`ShipRelay`]).
    pub relay: Option<&'a dyn ShipRelay>,
}

/// Finish a ship of `branch` in a `workspace` without `origin` by
/// `deadline`: through `relay` when there is one, else as a local
/// branch.
pub(super) async fn ship_without_origin(
    workspace: &Path,
    (branch, commit): (String, Option<String>),
    request: &ShipRequest<'_>,
    relay: Option<&dyn ShipRelay>,
    deadline: Instant,
) -> Result<Shipped, GitToolError> {
    let pulled = merge_latest_target(workspace, request, relay).await?;
    let left = deadline
        .saturating_duration_since(Instant::now())
        .saturating_sub(PUSH_RESERVE_MAX);
    let preship = check_preship_seeded(workspace, request.target, request.timeout, left).await?;
    let head = head_commit(workspace, request.timeout).await?;
    let mut shipped = Shipped {
        clean_noop: false,
        commit,
        pulled: pulled.clone().unwrap_or_else(|| NO_ORIGIN.to_string()),
        branch,
        head,
        pushed: None,
        published: None,
        preship,
    };
    let Some(relay) = relay else {
        info!(branch = %shipped.branch, head = %shipped.head, "no origin: shipped the local branch");
        return Ok(shipped);
    };
    match relay.publish(&shipped.branch, &shipped.head).await {
        Ok(remote) => {
            info!(branch = %shipped.branch, head = %shipped.head, ?remote, "no origin: the hub published the branch");
            if pulled.is_none() {
                shipped.pulled = "skipped: this workspace has no `origin`; the hub published the \
                                  branch"
                    .to_string();
            }
            note_published(workspace, &shipped.branch, &shipped.head, request.timeout).await;
            shipped.published = remote;
            Ok(shipped)
        }
        Err(why) => Err(GitToolError::NotPublished {
            branch: shipped.branch,
            head: shipped.head,
            why,
        }),
    }
}

/// Merge the newest target the hub sends into the current branch
/// ([`latest_target`]): what the ship says it pulled, `None` when the
/// hub was not asked.
///
/// # Errors
/// [`GitToolError::TargetConflict`], with the merge aborted, when the
/// target conflicts with the branch.
async fn merge_latest_target(
    workspace: &Path,
    request: &ShipRequest<'_>,
    relay: Option<&dyn ShipRelay>,
) -> Result<Option<String>, GitToolError> {
    let target = request.target;
    let tip = match latest_target(workspace, target, relay, request.timeout).await? {
        Latest::NotAsked => return Ok(None),
        Latest::Unavailable(why) => {
            return Ok(Some(format!(
                "skipped: the hub did not send the newest `{target}` ({why}); shipped from what \
                 this machine has"
            )))
        }
        Latest::At(tip) => tip,
    };
    let at = short(&tip);
    match merge_rev(workspace, &tip, request).await? {
        Ok(true) => Ok(Some(format!("merged {target} as the hub sent it ({at})"))),
        Ok(false) => Ok(Some(format!("up to date with {target} ({at})"))),
        Err(files) => Err(GitToolError::TargetConflict {
            target: target.to_string(),
            reference: target_ref(target),
            files,
        }),
    }
}
