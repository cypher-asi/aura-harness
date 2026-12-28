//! `/local` and archiving bring a cloud agent back to this machine: its
//! work is checkpointed on the remote first, then copied home.
//!
//! # Invariant
//!
//! A failed managed copy never authorizes ending the machine: a slot
//! cannot be renamed for recovery. Unmanaged archives retain their usual
//! recovery window. Explicit force and destroy remain separate actions.

use super::*;
use crate::event_loop::checkpoints::{self, unsaved, Transition, Why};
use aura_engine_cloud::hub::CheckpointResult;
use aura_engine_cloud::CloudError;

pub(super) enum Recall {
    Move,
    Archive,
    Managed {
        generation: i64,
        now: u64,
        signed_in: bool,
    },
}

impl Recall {
    fn reason(&self) -> &'static str {
        match self {
            Recall::Move => "returned to local",
            Recall::Archive | Recall::Managed { .. } => "agent archived",
        }
    }
}

/// Why an archived agent's machine ends without its copy.
const NOT_COPIED: &str = "agent archived; its machine couldn't be copied home";

/// Bring `agent` back to this machine, holding its `mark` until it is.
pub(super) fn recall(
    state: &LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    recall: Recall,
    mut mark: MoveMark,
) {
    let returning = matches!(recall, Recall::Move).then(|| owners::current(state));
    let ui = AgentUi::new(state.commands.clone(), agent);
    let console = BootConsoleUi::new(ui.clone(), BootKind::Recall)
        .about(&state.hub)
        .cause(recall.reason());
    let recalling = Recalling {
        hub: Arc::clone(hub),
        agents: Arc::clone(&state.hub),
        shared: Arc::clone(&state.cloud.shared),
        ui,
        agent,
        workspace: lock(&state.hub.registry).project_folder(agent),
        recall,
    };
    tokio::spawn(async move {
        // The registry or recovery marker may have changed since scheduling.
        if !recalling.allowed() {
            return;
        }
        if let Recall::Managed {
            generation,
            now,
            signed_in,
        } = recalling.recall
        {
            recalling.reserve_managed(generation, now, signed_in).await;
            drop(mark);
            return;
        }
        let agents = Arc::clone(&recalling.agents);
        let came = console
            .report(async |boot| {
                let why = Why::Transition(Transition::Recall);
                let saved =
                    checkpoints::checkpoint_member(&recalling.agents, agent, why, true).await;
                recalling.run(saved.as_ref(), &boot).await
            })
            .await;
        mark.returned = returning.filter(|_| came.ok);
        // A console that never showed leaves a loss for the chat to say.
        if !console.end(came.ok, came.note.clone()).await && came.warn_chat {
            unsaved::say(&agents, agent, &came.note).await;
        }
        drop(mark);
    });
}

/// How a recall came out.
struct Came {
    /// Whether the agent runs here now
    ok: bool,
    /// What its console says
    note: String,
    /// Whether to surface work at risk if the console was hidden
    warn_chat: bool,
}

/// One agent's recall, off the event loop.
struct Recalling {
    hub: Arc<CloudHub>,
    agents: Arc<AgentHub>,
    shared: Arc<Shared>,
    ui: AgentUi,
    agent: AgentId,
    /// The agent's project folder here, its sandbox once local
    workspace: Option<std::path::PathBuf>,
    recall: Recall,
}

impl Recalling {
    fn allowed(&self) -> bool {
        match self.recall {
            Recall::Move => true,
            Recall::Archive => archives::generation(&self.agents, self.agent).is_some(),
            Recall::Managed { generation, .. } => {
                archives::generation(&self.agents, self.agent) == Some(generation)
            }
        }
    }

    async fn reserve_managed(self, generation: i64, now: u64, signed_in: bool) {
        let hub = Arc::clone(&self.hub);
        let agent = self.agent;
        let reservation = tokio::task::spawn_blocking(move || {
            hub.reserve_archive(agent, generation, now, signed_in)
        })
        .await;
        match reservation {
            Ok(Ok(Some(attempt))) => self.managed(attempt).await,
            Ok(Ok(None)) => {}
            Ok(Err(err)) => tracing::warn!(%agent,%err,"could not persist managed archive"),
            Err(err) => tracing::warn!(%agent,%err,"archive reservation interrupted"),
        }
    }

    async fn managed(self, mut attempt: aura_engine_cloud::hub::ArchiveAttempt) {
        let generation = attempt.generation();
        let current = || {
            archives::generation(&self.agents, self.agent) == Some(generation)
                && !self.shared.running.lock().contains_key(&self.agent)
                && self
                    .shared
                    .hub
                    .lock()
                    .as_ref()
                    .is_some_and(|hub| Arc::ptr_eq(hub, &self.hub))
        };
        if !current() {
            return;
        }
        let result = async {
            self.hub.pin_archive(&mut attempt).await?;
            if current() && attempt.first() {
                let why = Why::Transition(Transition::Recall);
                checkpoints::checkpoint_member(&self.agents, self.agent, why, true).await;
            }
            self.hub
                .recall_archive(&attempt, current, &BootReporter::none())
                .await
        }
        .await;
        match result {
            Ok(outcome) => {
                self.home(&outcome.describe()).await;
            }
            Err(err) => {
                let hub = Arc::clone(&self.hub);
                let first = attempt.first();
                let agent = self.agent;
                if current() && (first || matches!(err, CloudError::FreshSignInRequired(_))) {
                    let came = self.retain_managed(&err).await;
                    unsaved::say(&self.agents, agent, &came.note).await;
                }
                let recorded = tokio::task::spawn_blocking(move || {
                    hub.archive_failed(&attempt, &err, aura_core_types::time::now_ms())
                })
                .await;
                match recorded {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => tracing::warn!(%agent,%err,"archive retry state not saved"),
                    Err(err) => tracing::warn!(%agent,%err,"archive retry state interrupted"),
                }
            }
        }
    }

    /// Copy the agent home; `saved` is how the checkpoint before it went.
    async fn run(self, saved: Option<&CheckpointResult>, boot: &BootReporter) -> Came {
        let cancelled = || Came {
            ok: false,
            note: "Archive recall cancelled. The machine is still placed.".into(),
            warn_chat: false,
        };
        if !self.allowed() {
            return cancelled();
        }
        let reason = self.recall.reason();
        let err = match self.hub.recall(self.agent, reason, boot).await {
            Ok(outcome) => return self.home(&outcome.describe()).await,
            Err(err) => err,
        };
        match self.recall {
            Recall::Move => self.stays(&err),
            Recall::Managed { .. } => self.retain_managed(&err).await,
            Recall::Archive if self.allowed() => self.end_without_copy(&err, saved, boot).await,
            Recall::Archive => cancelled(),
        }
    }

    /// The agent is back, its work copied as `outcome` says.
    async fn home(self, outcome: &str) -> Came {
        self.shared.stale.lock().insert(self.agent);
        self.shared.plans.lock().remove(&self.agent);
        if let Some(workspace) = self.workspace {
            self.ui.send(UiCommand::SetSandboxRoot(workspace)).await;
        }
        let note = format!("Back on this machine: {outcome}.");
        let note = match self.recall {
            Recall::Move => {
                placement::moved(&self.agents, &self.hub, self.agent, Placement::Local, note)
            }
            Recall::Archive | Recall::Managed { .. } => note,
        };
        Came {
            ok: true,
            note,
            warn_chat: false,
        }
    }

    /// `/local` failed with `err`: the agent stays in the cloud, and the
    /// user is told how to move it anyway when no route reaches it.
    fn stays(&self, err: &CloudError) -> Came {
        let note = match move_anyway::unreachable_note(err) {
            Some(note) => {
                self.shared
                    .confirms
                    .warned(self.agent, move_anyway::Confirm::MoveAnyway);
                note
            }
            None => {
                format!(
                    "Could not bring the agent back (its placement remains in the cloud): {err}"
                )
            }
        };
        Came {
            ok: false,
            note,
            warn_chat: false,
        }
    }

    /// Even a successful checkpoint need not include every task branch.
    async fn retain_managed(&self, err: &CloudError) -> Came {
        let machine = self
            .hub
            .loss_without_copy(self.agent)
            .map_or_else(|| "(unknown)".to_owned(), |(name, _)| name);
        let note = format!(
            "Archived, but recovery of managed machine {machine} is incomplete: {err}. \
             The cloud placement was retained for recovery. Temporary failures retry automatically. Sign in again if requested."
        );
        unsaved::tell_coordinator(&self.agents, self.agent, &note).await;
        Came {
            ok: false,
            note,
            warn_chat: true,
        }
    }

    /// The archived agent's copy home failed with `err`: end its machine
    /// without it, and say what that lost unless `saved` put its work on
    /// the remote.
    async fn end_without_copy(
        self,
        err: &CloudError,
        saved: Option<&CheckpointResult>,
        boot: &BootReporter,
    ) -> Came {
        let (agents, hub, agent) = (Arc::clone(&self.agents), Arc::clone(&self.hub), self.agent);
        let Some((machine, lost)) = hub.loss_without_copy(agent) else {
            // Let go of meanwhile: there is no machine left to end.
            return self.home("its machine was gone already").await;
        };
        // Saved, or read and holding nothing a remote branch lacks.
        let covered = match saved {
            Some(Ok(_)) => true,
            Some(Err(failed)) => failed.branch.is_some() && !failed.has_work(),
            None => false,
        };
        let destroying = move_anyway::Destroying {
            hub: Arc::clone(&hub),
            agent,
            ui: self.ui,
            shared: self.shared,
            workspace: self.workspace,
            end: checkpoints::machine_end(&agents, agent),
        };
        let ended = move_anyway::destroy_reported(destroying, NOT_COPIED, boot).await;
        let fate = match &ended {
            Ok(_) if covered => "Its work is on the remote already".to_string(),
            Ok(_) => fate_of(&hub, agent, &machine, &lost).await,
            Err(why) => format!("{why}. It is still there, holding {lost}"),
        };
        let salvaged = ended.as_deref().unwrap_or("nothing was copied");
        let note = format!(
            "Archived, but machine {machine} couldn't be copied home ({err}): {salvaged}. {fate}."
        );
        let lost = !covered;
        if lost {
            tracing::warn!(
                member = %agent.to_hex(), transition = "archive", %machine, ended = ended.is_ok(),
                "An archived member's machine was not copied home and no checkpoint covers its work"
            );
            unsaved::tell_coordinator(&agents, agent, &note).await;
        }
        Came {
            ok: ended.is_ok(),
            note,
            warn_chat: lost,
        }
    }
}

/// What became of `machine`, ended without its copy while holding
/// `lost`: kept for recovery, or gone.
async fn fate_of(hub: &CloudHub, agent: AgentId, machine: &str, lost: &str) -> String {
    match hub.kept_machines(agent).await {
        Ok(kept) => match kept.into_iter().find(|kept| kept.was == machine) {
            Some(kept) => format!(
                "The machine is kept, hibernated, as {} for the recovery window: `recover_work` \
                 can save its work",
                kept.name
            ),
            None => format!("The machine is gone, and with it {lost}"),
        },
        Err(err) => format!(
            "Whether the machine was kept for recovery couldn't be read ({err}); if it wasn't, \
             this is lost: {lost}"
        ),
    }
}
