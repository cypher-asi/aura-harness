//! `/local force` and `/cloud destroy`: moving an agent off a machine no
//! route reaches, and killing a stuck machine, only once the user saw
//! what that loses and asked again.
//!
//! # Invariant
//!
//! A machine is destroyed without its copy only on a second ask within
//! [`CONFIRM_WITHIN`] of the warning that named its loss: `/local force`
//! after a `/local` that couldn't reach the machine, `/cloud destroy`
//! after a first `/cloud destroy`. The agent itself (its id, record,
//! owed reports and project) is kept; `/cloud` places it again.

use super::placement::moved;
use super::*;
use crate::event_loop::checkpoints::{self, Transition, Why};
use aura_engine_cloud::fleet::MachineEnd;
use aura_engine_cloud::CloudError;
use std::collections::HashMap;
use std::time::Instant;

/// How long after its warning a move or destroy can be confirmed.
const CONFIRM_WITHIN: Duration = Duration::from_secs(10 * 60);

/// What the user was warned of, for an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Confirm {
    /// `/local` couldn't reach the machine: `/local force` moves it.
    MoveAnyway,
    /// All local machines and merge runners during an outage.
    LocalAll,
    /// `/cloud destroy` named its loss: asking again destroys it.
    Destroy,
    /// Replace machine said what it does: asking again replaces it
    /// (`user_replace`).
    Replace,
    /// `/cloud` couldn't checkpoint the worktree's work first: asking
    /// again moves it anyway (`placement::place`).
    MoveUnsaved,
}

/// The warnings shown, waiting for their second ask.
#[derive(Default)]
pub(super) struct Confirms(Mutex<HashMap<AgentId, (Confirm, Instant)>>);

impl Confirms {
    /// `agent` was warned of `what` now.
    pub(super) fn warned(&self, agent: AgentId, what: Confirm) {
        self.0.lock().insert(agent, (what, Instant::now()));
    }

    /// Take `agent`'s warning of `what`, if it is recent enough to
    /// confirm.
    pub(super) fn take(&self, agent: AgentId, what: Confirm) -> bool {
        let mut warned = self.0.lock();
        let due = warned
            .get(&agent)
            .is_some_and(|&(kind, at)| kind == what && at.elapsed() <= CONFIRM_WITHIN);
        if due {
            warned.remove(&agent);
        }
        due
    }
}

/// The note for a recall that no route got through, warning of what
/// `/local force` loses.
pub(super) fn unreachable_note(err: &CloudError) -> Option<String> {
    let CloudError::Unreachable { machine, why, lost } = err else {
        return None;
    };
    Some(format!(
        "Could not bring the agent back: machine {machine} can't be reached ({why}). It keeps \
         its place in the cloud and nothing was destroyed.\n\nMoving it anyway uses the last local copy; it cannot recover {lost} while offline. \
         The machine is retained for recovery and may still be running. Run `/local force` to continue here."
    ))
}

/// `/local force` or `/cloud destroy` for placed `agent`.
pub(super) async fn handle(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    action: HostAction,
) {
    let what = match action {
        HostAction::MoveAnyway => Confirm::MoveAnyway,
        _ => Confirm::Destroy,
    };
    if !state.cloud.shared.confirms.take(agent, what) {
        match what {
            // Nothing warned yet: try the move, which warns if it can't.
            Confirm::MoveAnyway => {
                handle_set_placement(state, &agent.to_hex(), PlacementView::Local).await;
            }
            Confirm::Destroy | Confirm::Replace | Confirm::MoveUnsaved | Confirm::LocalAll => {
                warn_destroy(state, &hub, agent).await;
            }
        }
        return;
    }
    run(state, hub, agent, what);
}

/// Move `agent` without its copy and destroy its machine, as confirmed,
/// on its console.
fn run(state: &LoopState<'_>, hub: Arc<CloudHub>, agent: AgentId, what: Confirm) {
    let mark = MoveMark::take(&state.cloud.shared, agent);
    let shared = Arc::clone(&state.cloud.shared);
    let ui = AgentUi::new(state.commands.clone(), agent);
    let kind = match what {
        Confirm::MoveAnyway => BootKind::MoveAnyway,
        Confirm::Destroy | Confirm::Replace | Confirm::MoveUnsaved | Confirm::LocalAll => {
            BootKind::Destroy
        }
    };
    let console = BootConsoleUi::new(ui.clone(), kind)
        .about(&state.hub)
        .cause("user");
    let workspace = lock(&state.hub.registry).project_folder(agent);
    let agents = Arc::clone(&state.hub);
    tokio::spawn(async move {
        console.begin().await;
        // Confirmed already; the checkpoint only keeps what it can.
        let why = Why::Transition(Transition::Destroy);
        let saved = checkpoints::checkpoint_member(&agents, agent, why, true).await;
        let (boot, events) = BootReporter::channel();
        let shown = console.pump(events);
        let destroying = Destroying {
            hub: Arc::clone(&hub),
            agent,
            ui,
            shared,
            workspace,
            end: checkpoints::machine_end(&agents, agent),
        };
        let destroy = destroy_reported(destroying, "destroyed at the user's word", &boot);
        let result = console.within(destroy).await;
        drop(boot);
        let _ = shown.await;
        let (ok, note) = match result {
            Ok(outcome) if what == Confirm::MoveAnyway => (
                true,
                moved(
                    &agents,
                    &hub,
                    agent,
                    Placement::Local,
                    done_note(what, &outcome),
                ),
            ),
            Ok(outcome) => (true, done_note(what, &outcome)),
            Err(why) => (false, why),
        };
        console
            .end(ok, format!("{note}{}", saved_note(saved.as_ref())))
            .await;
        drop(mark);
    });
}

/// What [`destroy_reported`] destroys and points back here.
pub(super) struct Destroying {
    pub(super) hub: Arc<CloudHub>,
    pub(super) agent: AgentId,
    pub(super) ui: AgentUi,
    pub(super) shared: Arc<Shared>,
    /// The agent's project folder here, its sandbox once local
    pub(super) workspace: Option<std::path::PathBuf>,
    /// Whether its machine is destroyed or kept for recovery
    pub(super) end: MachineEnd,
}

/// Destroy the agent's machine without a copy from it, for `reason`,
/// showing it on `boot`, and make the agent local: what was saved, or
/// why the machine is kept. The one destroy path, `/cloud destroy` and a
/// coordinator's `cloud_replace` alike.
pub(super) async fn destroy_reported(
    destroying: Destroying,
    reason: &str,
    boot: &BootReporter,
) -> Result<String, String> {
    let Destroying {
        hub,
        agent,
        ui,
        shared,
        workspace,
        end,
    } = destroying;
    match hub.recall_anyway(agent, reason, end, boot).await {
        Ok(outcome) => {
            shared.stale.lock().insert(agent);
            shared.plans.lock().remove(&agent);
            if let Some(workspace) = workspace {
                ui.send(UiCommand::SetSandboxRoot(workspace)).await;
            }
            Ok(outcome.describe())
        }
        Err(err) => Err(format!(
            "Could not destroy the machine (the agent keeps it): {err}"
        )),
    }
}

/// What a destroy says of the checkpoint taken before it.
fn saved_note(saved: Option<&aura_engine_cloud::hub::CheckpointResult>) -> String {
    match saved {
        Some(Ok(saved)) => format!(
            " Its work was checkpointed first, at {}.",
            saved.sha.get(..8).unwrap_or(&saved.sha)
        ),
        Some(Err(failed)) => format!(
            " Its work couldn't be checkpointed first ({}).",
            failed.kind.as_str()
        ),
        None => String::new(),
    }
}

/// What a confirmed move or destroy says once done.
fn done_note(what: Confirm, outcome: &str) -> String {
    let next = match what {
        Confirm::MoveAnyway => "It runs on this machine now.",
        Confirm::Destroy | Confirm::Replace | Confirm::MoveUnsaved | Confirm::LocalAll => {
            "It runs here until `/cloud` places it on a fresh machine."
        }
    };
    format!("Machine destroyed: {outcome}. {next}")
}

/// The first `/cloud destroy`: say what it loses, and how to confirm.
async fn warn_destroy(state: &LoopState<'_>, hub: &CloudHub, agent: AgentId) {
    let Some((machine, lost)) = hub.loss_without_copy(agent) else {
        return;
    };
    state.cloud.shared.confirms.warned(agent, Confirm::Destroy);
    system(
        state,
        agent,
        format!(
            "This destroys machine {machine} without copying from it, and loses {lost}. The \
             agent keeps its identity, records and owed reports, and `/cloud` places it on a \
             fresh machine. Run `/cloud destroy` again to confirm; `/local` first copies its \
             work home if the machine can be reached."
        ),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_is_confirmed_once_and_only_for_its_kind() {
        let confirms = Confirms::default();
        let agent = AgentId::new([3; 32]);
        assert!(!confirms.take(agent, Confirm::Destroy), "nothing warned");
        confirms.warned(agent, Confirm::MoveAnyway);
        assert!(!confirms.take(agent, Confirm::Destroy), "another kind");
        assert!(confirms.take(agent, Confirm::MoveAnyway));
        assert!(!confirms.take(agent, Confirm::MoveAnyway), "used up");
    }

    #[test]
    fn only_an_unreachable_recall_warns() {
        let err = CloudError::Unreachable {
            machine: "aura-rus202-fa59".into(),
            why: "boxd proxy returned 502".into(),
            lost: "the uncommitted work on that machine".into(),
        };
        let note = unreachable_note(&err).expect("a warning");
        assert!(
            note.contains("aura-rus202-fa59") && note.contains("`/local force`"),
            "{note}"
        );
        assert!(note.contains("nothing was destroyed"));
        let other = CloudError::NotConfigured;
        assert!(unreachable_note(&other).is_none());
    }
}
