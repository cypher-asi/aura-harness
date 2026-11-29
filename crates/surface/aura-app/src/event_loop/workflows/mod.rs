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

mod app_events;
mod requests;
mod runs;
mod scheduler;
mod summary;
mod webhooks;

use super::subagents::AgentHub;
use super::LoopState;
use aura_core_workflows::WorkflowId;
use aura_store_db::workflows::WorkflowStore;
use aura_ui::events::{WorkflowRequest, WorkflowUpdate};
use aura_ui::UiCommand;
use std::sync::Arc;
use tokio::sync::mpsc;

pub(crate) use app_events::{AppEvent, EventSender};
pub(super) use requests::handle;
pub(crate) use runs::{LiveRuns, NodeReply};
#[cfg(test)]
pub(in crate::event_loop) use webhooks::{
    MAX_BODY_BYTES as MAX_HOOK_BODY, MAX_PER_MINUTE as MAX_HOOK_CALLS,
};

/// The hub's workflows: where they are stored and the runs under way.
pub(crate) struct Workflows {
    /// `None` where there is no database
    pub(crate) store: Option<WorkflowStore>,
    pub(crate) live: LiveRuns,
}

impl Workflows {
    pub(crate) fn new(store: Option<WorkflowStore>) -> Self {
        Self {
            store,
            live: LiveRuns::default(),
        }
    }
}

/// Where workflow updates go, and the store they are read from.
#[derive(Clone)]
pub(super) struct Session {
    pub(super) store: WorkflowStore,
    pub(super) commands: mpsc::Sender<UiCommand>,
    /// The permanent agents a node can be
    pub(super) definitions: Vec<String>,
    pub(super) hub: Arc<AgentHub>,
    /// Stops a cloud node's turn
    pub(super) cloud: super::cloud::canceller::CloudCanceller,
}

impl Session {
    /// The session of `state`, or `None` where there is no database.
    pub(super) fn of(state: &LoopState<'_>) -> Option<Self> {
        let store = state.hub.workflows.store.clone()?;
        let definitions = super::subagents::lock(&state.hub.definitions)
            .all()
            .iter()
            .map(|definition| definition.name.clone())
            .collect();
        Some(Self {
            store,
            commands: state.commands.clone(),
            definitions,
            hub: Arc::clone(&state.hub),
            cloud: state.cloud.canceller(),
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

/// The turn of `agent_id` ended (with `failure`, when it failed): if a
/// workflow run waits for it, hand it the agent's final reply.
pub(super) fn node_turn_ended(
    state: &LoopState<'_>,
    agent_id: aura_core_types::AgentId,
    failure: Option<&str>,
) {
    let live = &state.hub.workflows.live;
    if !live.is_node_agent(agent_id) {
        turn_ended_event(state, agent_id, failure);
    }
    if !live.waits_for(agent_id) {
        return;
    }
    let reply = match failure {
        Some(why) => Err(why.to_string()),
        None => Ok(state
            .idle
            .get(&agent_id)
            .map(|session| NodeReply::of(&session.messages))
            .unwrap_or_default()),
    };
    live.turn_ended(agent_id, reply);
}

/// Text of the newest assistant message in `messages` that says anything.
pub(super) fn last_reply(messages: &[aura_model::Message]) -> String {
    messages
        .iter()
        .rev()
        .filter(|m| m.role == aura_model::Role::Assistant)
        .map(aura_model::Message::text_content)
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

/// Start ticking the workflow schedules, once, as the loop starts. Runs
/// the app stopped in are marked failed first.
pub(super) fn start_scheduler(state: &LoopState<'_>) {
    let Some(session) = Session::of(state) else {
        return;
    };
    tokio::spawn(async move {
        if session.hub.workflows.live.sweep_due() {
            runs::interrupt_left_over(&session).await;
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        if session.hub.workflows.live.set_events(tx.clone()) {
            session.hub.factory.tasks.set_events(tx);
            app_events::listen(session.clone(), rx);
        }
        webhooks::spawn(session.clone());
        scheduler::spawn(session);
    });
}

/// The session of `state`, for tests.
#[cfg(test)]
pub(in crate::event_loop) fn test_session(state: &LoopState<'_>) -> Session {
    Session::of(state).unwrap_or_else(|| unreachable!("tests have a store"))
}

/// One scheduler tick at `now_ms`, for tests.
#[cfg(test)]
pub(in crate::event_loop) async fn test_tick(session: &Session, now_ms: u64) -> anyhow::Result<()> {
    scheduler::tick(session, now_ms).await
}

/// The webhook routes of `session`, for tests.
#[cfg(test)]
pub(in crate::event_loop) fn test_hooks(session: Session) -> axum::Router {
    webhooks::test_router(session)
}

/// Tell the workflows waiting for `TurnEnded` that `agent_id`'s turn ended.
fn turn_ended_event(
    state: &LoopState<'_>,
    agent_id: aura_core_types::AgentId,
    failure: Option<&str>,
) {
    let project_id = super::subagents::lock(&state.hub.registry)
        .find(agent_id)
        .and_then(|agent| agent.project_id.clone());
    let event = AppEvent {
        kind: aura_core_workflows::AppEventKind::TurnEnded,
        channel_id: None,
        project_id,
        text: failure.unwrap_or_default().to_string(),
        workflow_id: None,
        payload: serde_json::json!({ "agent_id": agent_id.to_hex(), "ok": failure.is_none() }),
    };
    fire_event(state, event);
}

/// Start, off the loop, the workflows `event` ignites.
pub(super) fn fire_event(state: &LoopState<'_>, event: AppEvent) {
    if let Some(session) = Session::of(state) {
        app_events::fire(session, event);
    }
}

/// A cloud turn of `agent` ended, with `failure` when it failed and the
/// conversation as it now stands: hand its final reply to the run waiting
/// for it, as [`node_turn_ended`] does for a turn here.
pub(in crate::event_loop) fn cloud_turn_ended(
    state: &LoopState<'_>,
    agent_id: aura_core_types::AgentId,
    failure: Option<&str>,
    messages: &[aura_model::Message],
) {
    let live = &state.hub.workflows.live;
    if !live.is_node_agent(agent_id) {
        turn_ended_event(state, agent_id, failure);
    }
    if live.waits_for(agent_id) {
        let reply = failure.map_or_else(|| Ok(NodeReply::of(messages)), |why| Err(why.to_string()));
        live.turn_ended(agent_id, reply);
    }
}

/// `agent` can't run its node, `why`: fail the attempt waiting for it.
pub(in crate::event_loop) fn node_failed(
    state: &LoopState<'_>,
    agent_id: aura_core_types::AgentId,
    why: &str,
) {
    let live = &state.hub.workflows.live;
    if live.waits_for(agent_id) {
        live.turn_ended(agent_id, Err(why.to_string()));
    }
}
