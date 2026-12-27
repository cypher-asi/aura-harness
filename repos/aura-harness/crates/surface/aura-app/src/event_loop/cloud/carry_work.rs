//! `/cloud` carries a member worktree's unshipped work to its new machine
//! as a checkpoint, which the machine restores once placed (R2, R3).

use super::*;
use crate::event_loop::checkpoints::{self, Transition};

/// A move to the cloud carries the worktree's work over as a checkpoint,
/// which the new machine restores (R2, R3).
pub(super) struct CarryWork {
    pub(super) agents: Arc<AgentHub>,
    /// The user asked again after a refusal
    pub(super) accept_loss: bool,
}

impl CarryWork {
    /// Checkpoint `agent`'s worktree before it moves.
    ///
    /// # Errors
    /// What the console says when it couldn't be saved and the move was
    /// not asked again: the move is refused until it is.
    pub(super) async fn save(self, shared: &Shared, agent: AgentId) -> Result<(), String> {
        let moved =
            checkpoints::guard(&self.agents, agent, Transition::Move, self.accept_loss).await;
        let Err(blocked) = moved else {
            return Ok(());
        };
        shared
            .confirms
            .warned(agent, move_anyway::Confirm::MoveUnsaved);
        Err(format!(
            "Not moved: {}. Its worktree here keeps it. Run `/cloud` again within 10 minutes to \
             move it anyway, without that work on the new machine.",
            checkpoints::unsaved_text(&blocked.failed)
        ))
    }
}

/// Last, after every placement script, while the move still holds its work.
pub(super) async fn restore(
    hub: &CloudHub,
    ui: &AgentUi,
    agent: AgentId,
    boot: &BootReporter,
    note: &mut String,
) {
    let root = PathBuf::from(aura_engine_cloud::machine_env::WORKSPACE_DIR);
    ui.send(UiCommand::SetSandboxRemote(root)).await;
    if let Some(warning) = checkpoints::restore::restore_reported(hub, agent, boot).await {
        note.push(' ');
        note.push_str(warning);
    }
}
