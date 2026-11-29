//! The session's side of the workflow API (`UiEvent::WorkflowRequest`):
//! workflows kept in the store, and every change told to the UI.
//!
//! # Invariants
//!
//! * The store is only touched on `spawn_blocking`, never on the loop.
//! * After any change to a workflow, whoever asked for it, the UI gets a
//!   fresh `SetList`, so every open list stays current without asking.
//! * New workflows start disabled, with one manual ignition; enabling or
//!   running one whose graph doesn't validate is refused with its first
//!   problem.
//! * A refused request is always answered with `ActionFailed`.

mod requests;
mod summary;

use super::LoopState;
use aura_core_workflows::WorkflowId;
use aura_store_db::workflows::WorkflowStore;
use aura_ui::events::{WorkflowRequest, WorkflowUpdate};
use aura_ui::UiCommand;
use tokio::sync::mpsc;

pub(super) use requests::handle;

/// Where workflow updates go, and the store they are read from.
#[derive(Clone)]
pub(super) struct Session {
    pub(super) store: WorkflowStore,
    pub(super) commands: mpsc::Sender<UiCommand>,
    /// The permanent agents a node can be
    pub(super) definitions: Vec<String>,
}

impl Session {
    /// The session of `state`, or `None` where there is no database.
    pub(super) fn of(state: &LoopState<'_>) -> Option<Self> {
        let store = state.hub.workflows.clone()?;
        let definitions = super::subagents::lock(&state.hub.definitions)
            .all()
            .iter()
            .map(|definition| definition.name.clone())
            .collect();
        Some(Self {
            store,
            commands: state.commands.clone(),
            definitions,
        })
    }

    pub(super) async fn send(&self, update: WorkflowUpdate) {
        let _ = self.commands.send(UiCommand::WorkflowUpdate(update)).await;
    }

    pub(super) async fn failed(&self, id: Option<WorkflowId>, message: impl Into<String>) {
        let message = message.into();
        self.send(WorkflowUpdate::ActionFailed { id, message })
            .await;
    }

    /// Run `f` on the store, off the loop.
    pub(super) async fn blocking<T: Send + 'static>(
        &self,
        f: impl FnOnce(&WorkflowStore) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || f(&store))
            .await
            .map_err(|error| anyhow::anyhow!("the workflow store task failed: {error}"))?
    }
}

/// The workflow `request` is about, if one.
pub(super) fn requested(request: &WorkflowRequest) -> Option<WorkflowId> {
    use WorkflowRequest as R;
    match request {
        R::Open(id) | R::Duplicate(id) | R::Delete(id) => Some(id.clone()),
        R::SaveGraph { id, .. }
        | R::Rename { id, .. }
        | R::SetEnabled { id, .. }
        | R::RunNow { id, .. }
        | R::History { id, .. }
        | R::RotateWebhookSecret { id } => Some(id.clone()),
        R::List | R::Create { .. } | R::CancelRun(_) | R::RunLog(_) => None,
    }
}
