//! The guard every destructive transition passes first (R2): a member's
//! work is checkpointed, and the transition goes ahead only once the
//! checkpoint is confirmed on the remote, when there is nothing to lose,
//! or when the user accepted the loss (R2.2), the same rule
//! `cloud_replace` follows.

use super::{checkpoint_member, unsaved_text, Why};
use crate::event_loop::subagents::AgentHub;
use aura_core_types::AgentId;
use aura_exec_tools::git_tool::checkpoint::{Failed, Saved};

/// A transition that could lose a member's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transition {
    /// Its session moves here from the cloud, or to the cloud from here
    Move,
    /// Its cloud machine is replaced
    Replace,
    /// Its cloud machine is destroyed without a copy
    Destroy,
    /// It is brought back from its cloud machine
    Recall,
    /// It is archived
    Archive,
}

impl Transition {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Replace => "machine replace",
            Self::Destroy => "machine destroy",
            Self::Recall => "recall",
            Self::Archive => "archive",
        }
    }
}

/// How a guard let a transition go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Passed {
    /// The member's work isn't checkpointed: not a channel member, or no
    /// workspace of its own
    NotChecked,
    /// Its work is on the remote
    Saved(Saved),
    /// Its checkpoint failed, but the workspace held nothing to lose
    NothingToLose,
    /// Its checkpoint failed and the user accepted losing what it held
    LossAccepted(Failed),
}

/// A transition refused: its work couldn't be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Blocked {
    pub(crate) transition: Transition,
    pub(crate) failed: Failed,
}

impl Blocked {
    /// Why, naming the unsaved work and how to go ahead anyway.
    pub(crate) fn describe(&self) -> String {
        format!(
            "the {} was refused: {}. Ask the user, then ask again with `accept_loss` to go ahead \
             and lose it",
            self.transition.as_str(),
            unsaved_text(&self.failed)
        )
    }
}

/// Checkpoint `member` before `transition` and say whether it may go
/// ahead; `accept_loss` lets it go when the checkpoint failed.
///
/// # Errors
/// [`Blocked`] when the checkpoint failed with work at stake and the
/// loss wasn't accepted.
pub(crate) async fn guard(
    hub: &AgentHub,
    member: AgentId,
    transition: Transition,
    accept_loss: bool,
) -> Result<Passed, Blocked> {
    let result = checkpoint_member(hub, member, Why::Transition(transition), true).await;
    let passed = decide(result, transition, accept_loss);
    log(member, transition, &passed);
    passed
}

/// What a checkpoint's `result` means for `transition`.
pub(crate) fn decide(
    result: Option<aura_engine_cloud::hub::CheckpointResult>,
    transition: Transition,
    accept_loss: bool,
) -> Result<Passed, Blocked> {
    match result {
        None => Ok(Passed::NotChecked),
        Some(Ok(saved)) => Ok(Passed::Saved(saved)),
        // Read, and nothing on it a remote branch doesn't have.
        Some(Err(failed)) if failed.branch.is_some() && !failed.has_work() => {
            Ok(Passed::NothingToLose)
        }
        Some(Err(failed)) if accept_loss => Ok(Passed::LossAccepted(failed)),
        Some(Err(failed)) => Err(Blocked { transition, failed }),
    }
}

/// Write a blocked transition or an accepted loss to the app log (R8).
pub(crate) fn log(member: AgentId, transition: Transition, passed: &Result<Passed, Blocked>) {
    let member = member.to_hex();
    let transition = transition.as_str();
    match passed {
        Err(blocked) => log_refused(
            &member,
            transition,
            blocked.failed.head.as_deref(),
            &blocked.failed.ahead,
            blocked.failed.dirty.len(),
        ),
        Ok(Passed::LossAccepted(failed)) => tracing::warn!(
            %member, transition, head = failed.head.as_deref().unwrap_or("-"),
            ahead = ?failed.ahead, dirty = failed.dirty.len(),
            "accept_loss: a transition goes ahead with the member's work unsaved"
        ),
        Ok(_) => {}
    }
}

/// Write a transition refused for unsaved work to the app log (R8): the
/// member (hex), the transition, its branch's tip and unpushed commits.
pub(crate) fn log_refused(
    member: &str,
    transition: &str,
    head: Option<&str>,
    ahead: &[String],
    dirty: usize,
) {
    tracing::warn!(
        member,
        transition,
        head = head.unwrap_or("-"),
        ?ahead,
        dirty,
        "A transition was refused: the member's work couldn't be saved"
    );
}
