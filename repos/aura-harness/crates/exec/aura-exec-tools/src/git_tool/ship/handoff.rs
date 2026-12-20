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

use std::path::Path;

use async_trait::async_trait;
use tracing::info;

use super::{head_commit, GitToolError, PreshipHook, ShipRequest, Shipped, NO_ORIGIN};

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
}

/// What a ship runs through instead of doing it here.
#[derive(Clone, Copy, Default)]
pub struct ShipHooks<'a> {
    /// Runs the pre-ship check on the merge runner ([`crate::git_tool::preship`]).
    pub preship: Option<&'a dyn PreshipHook>,
    /// Publishes the branch of a workspace without `origin` ([`ShipRelay`]).
    pub relay: Option<&'a dyn ShipRelay>,
}

/// Finish a ship of `branch` in a `workspace` without `origin`: through
/// `relay` when there is one, else as a local branch.
pub(super) async fn ship_without_origin(
    workspace: &Path,
    branch: String,
    commit: Option<String>,
    request: &ShipRequest<'_>,
    relay: Option<&dyn ShipRelay>,
) -> Result<Shipped, GitToolError> {
    let head = head_commit(workspace, request.timeout).await?;
    let mut shipped = Shipped {
        clean_noop: false,
        commit,
        pulled: NO_ORIGIN.to_string(),
        branch,
        head,
        pushed: None,
        published: None,
        preship: None,
    };
    let Some(relay) = relay else {
        info!(branch = %shipped.branch, head = %shipped.head, "no origin: shipped the local branch");
        return Ok(shipped);
    };
    match relay.publish(&shipped.branch, &shipped.head).await {
        Ok(remote) => {
            info!(branch = %shipped.branch, head = %shipped.head, ?remote, "no origin: the hub published the branch");
            shipped.pulled =
                "skipped: this workspace has no `origin`; the hub published the branch".to_string();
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
