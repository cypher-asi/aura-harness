//! `/local` and archiving bring a cloud agent back to this machine: its
//! work is checkpointed on the remote first, then copied home.

use super::*;
use crate::event_loop::checkpoints::{self, Transition, Why};

pub(super) enum Recall {
    Move,
    Archive,
}

impl Recall {
    fn reason(&self) -> &'static str {
        match self {
            Recall::Move => "returned to local",
            Recall::Archive => "agent archived",
        }
    }
}

/// Bring `agent` back to this machine, holding its `mark` until it is.
pub(super) fn recall(
    state: &LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    recall: Recall,
    mark: MoveMark,
) {
    let reason = recall.reason();
    let shared = Arc::clone(&state.cloud.shared);
    let hub = Arc::clone(hub);
    let ui = AgentUi::new(state.commands.clone(), agent);
    let console = BootConsoleUi::new(ui.clone(), BootKind::Recall)
        .about(&state.hub)
        .cause(reason);
    let workspace = lock(&state.hub.registry).project_folder(agent);
    let agents = Arc::clone(&state.hub);
    tokio::spawn(async move {
        console.begin().await;
        // The recall copies its work home; a checkpoint first keeps it
        // on the remote too, whatever the copy comes to.
        let why = Why::Transition(Transition::Recall);
        checkpoints::checkpoint_member(&agents, agent, why, true).await;
        let (boot, events) = BootReporter::channel();
        let shown = console.pump(events);
        let result = console.within(hub.recall(agent, reason, &boot)).await;
        drop(boot);
        let _ = shown.await;
        let (ok, note) = match result {
            Ok(outcome) => {
                shared.stale.lock().insert(agent);
                shared.plans.lock().remove(&agent);
                if let Some(workspace) = workspace {
                    ui.send(UiCommand::SetSandboxRoot(workspace)).await;
                }
                let note = format!("Back on this machine: {}.", outcome.describe());
                let note = match recall {
                    Recall::Move => placement::moved(&agents, &hub, agent, Placement::Local, note),
                    Recall::Archive => note,
                };
                (true, note)
            }
            Err(err) => match move_anyway::unreachable_note(&err) {
                Some(note) => {
                    shared
                        .confirms
                        .warned(agent, move_anyway::Confirm::MoveAnyway);
                    (false, note)
                }
                None => (
                    false,
                    format!(
                        "Could not bring the agent back (it keeps running in the cloud): {err}"
                    ),
                ),
            },
        };
        console.end(ok, note).await;
        drop(mark);
    });
}
