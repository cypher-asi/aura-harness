//! What a managed member is told of its checkpoint when its machine
//! can't restore it.
//!
//! A restore on a managed machine goes through the node's workspace API
//! and the recovery broker on the machine's host, which no machine has
//! yet; the hub has no route to put a checkpoint into a workspace
//! itself. Left at that, a member placed on a new machine would start
//! from the seeded commit and never hear that its unshipped work is on
//! `origin`. So when the node can't restore, the hub looks: the member's
//! newest checkpoint on `origin`, and what the machine holds now.
//!
//! - The machine holds the checkpoint's branch tip and working tree:
//!   nothing to do ([`RestoreState::AlreadyThere`]).
//! - The machine is as it was seeded: the checkpoint is work it lacks.
//!   The restore is reported failed with the checkpoint named, which the
//!   app turns into a note for the member's next turn.
//! - The machine has work of its own: it is left alone, as a restore
//!   leaves a workspace with changes ([`RestoreState::RefusedDirty`]) or
//!   with newer commits ([`RestoreState::WorkspaceNewer`]).
//!
//! Nothing changes on the machine or in the project but the project's
//! copies of the member's `refs/aura/wip/*`, fetched from `origin`.

use aura_core_types::AgentId;
use aura_exec_merge_queue::RepoPaths;
use aura_exec_tools::git_tool::checkpoint::{list_checkpoints, Listed, Restore, RestoreState};

use super::carried::{workspace_now, Work};
use super::position::read_ref;
use super::CloudHub;
use crate::delta;
use crate::hub::node_client::NodeClient;
use crate::hub::pull::blocking;
use crate::workspace::HUB_HEAD_REF;

/// What a machine's workspace is, next to a checkpoint.
enum Holds {
    /// The checkpoint's branch tip and working tree
    TheCheckpoint,
    /// What it was seeded with and nothing else
    OnlyTheSeed,
    /// Changes of its own that are not committed
    ChangesOfItsOwn,
    /// Commits of its own, and nothing uncommitted
    CommitsOfItsOwn,
}

impl Holds {
    /// How a restore the node could not do (`why`) is reported for a
    /// workspace that holds this, next to checkpoint `sha`.
    fn report(&self, why: &str, sha: &str) -> (RestoreState, String) {
        match self {
            Self::TheCheckpoint => (
                RestoreState::AlreadyThere,
                "the workspace already holds its newest checkpoint".to_string(),
            ),
            Self::ChangesOfItsOwn => (
                RestoreState::RefusedDirty,
                "the workspace has uncommitted changes of its own, so it was left as it is"
                    .to_string(),
            ),
            Self::CommitsOfItsOwn => (
                RestoreState::WorkspaceNewer,
                "the workspace has commits of its own, so it was left as it is".to_string(),
            ),
            Self::OnlyTheSeed => (
                RestoreState::Failed,
                format!(
                    "its machine can't take a checkpoint from the hub ({why}); the work is on \
                     origin at {sha}"
                ),
            ),
        }
    }
}

impl CloudHub {
    /// The report of a restore of managed `agent` that its node on
    /// `machine` could not do (`why`): what its newest checkpoint on
    /// `origin` is to the machine's workspace.
    pub(super) async fn unrestored(&self, agent: AgentId, machine: &str, why: &str) -> Restore {
        let failed = |message: String| Restore::only(RestoreState::Failed, message);
        let hex = agent.to_hex();
        let Some(placed) = self.placements.lock().agents.get(&hex).cloned() else {
            return failed(why.to_string());
        };
        let Ok(repo) = RepoPaths::of(&placed.project_dir).await else {
            return failed(why.to_string());
        };
        let newest = match list_checkpoints(&repo.top, &hex).await {
            Ok(listed) => listed.into_iter().next(),
            Err(_) => return failed(why.to_string()),
        };
        let Some(newest) = newest else {
            return Restore::only(RestoreState::NoCheckpoint, "no checkpoint on the remote");
        };
        let holds = match self.managed_node(&hex, machine) {
            Ok(node) => holds(&node, &repo.top, &newest).await,
            Err(_) => None,
        };
        // Nothing known of the machine: no note is made of a guess.
        let Some(holds) = holds else {
            return failed(why.to_string());
        };
        let (state, message) = holds.report(why, &newest.sha);
        Restore {
            sha: Some(newest.sha),
            at_ms: Some(newest.at_ms),
            branch: Some(newest.branch),
            head: Some(newest.head),
            ..Restore::only(state, message)
        }
    }
}

/// What the workspace on `node`'s machine holds next to checkpoint
/// `newest` of the repository at `top`; `None` when it can't be read.
async fn holds(node: &NodeClient, top: &std::path::Path, newest: &Listed) -> Option<Holds> {
    let Work { at, tree } = workspace_now(node).await.ok()?;
    let seeded = read_ref(node, HUB_HEAD_REF).await.ok()?;
    let (top, checkpoint, head) = (top.to_path_buf(), newest.sha.clone(), at.head.clone());
    let trees = blocking("read the checkpoint's tree", move || {
        (
            delta::tree_of(&top, &checkpoint),
            delta::tree_of(&top, &head),
        )
    });
    let (saved_tree, head_tree) = trees.await.ok()?;
    if at.head == newest.head && saved_tree.as_deref() == Some(tree.as_str()) {
        return Some(Holds::TheCheckpoint);
    }
    Some(match head_tree {
        // A tip the project has never seen is the machine's own.
        None => Holds::CommitsOfItsOwn,
        Some(committed) if committed != tree => Holds::ChangesOfItsOwn,
        Some(_) if seeded.as_deref() == Some(at.head.as_str()) => Holds::OnlyTheSeed,
        Some(_) => Holds::CommitsOfItsOwn,
    })
}
