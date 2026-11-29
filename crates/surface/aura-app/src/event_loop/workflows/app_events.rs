//! App-event ignitions: something happening in the app starts the
//! workflows waiting for it.
//!
//! # Invariants
//!
//! * Only enabled workflows whose graph validates, whose ignition is this
//!   event and whose filter matches it, start; one with a run still going
//!   doesn't start again (the event is dropped for it, logged).
//! * Nothing a workflow does starts itself: the turns of its node agents
//!   don't count as `TurnEnded`, and a workflow never starts on its own
//!   `WorkflowRunEnded`. So no workflow loops on its own work.
//! * Matching and starting run on a task of their own, off the loop.

use super::{runs, summary, Session};
use aura_core_workflows::{
    AppEventKind, EventFilter, Ignition, IgnitionFireKind, RunStatus, Workflow,
};
use tracing::{debug, warn};

/// Something that happened in the app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AppEvent {
    pub(crate) kind: AppEventKind,
    pub(crate) channel_id: Option<String>,
    pub(crate) project_id: Option<String>,
    /// What `contains` filters match against
    pub(crate) text: String,
    /// The workflow it is about, for `WorkflowRunEnded`
    pub(crate) workflow_id: Option<String>,
    /// The ignition payload of the runs it starts
    pub(crate) payload: serde_json::Value,
}

/// Start, off the loop, every workflow `event` ignites.
pub(super) fn fire(session: Session, event: AppEvent) {
    tokio::spawn(async move {
        if let Err(error) = start_matching(&session, &event).await {
            warn!(error = %format!("{error:#}"), kind = ?event.kind, "Could not start workflows on an app event");
        }
    });
}

async fn start_matching(session: &Session, event: &AppEvent) -> anyhow::Result<()> {
    let workflows = session.blocking(|store| Ok(store.list()?)).await?;
    for workflow in workflows.into_iter().filter(|w| ignites(w, event)) {
        let id = workflow.id.clone();
        let last = session
            .blocking(move |store| Ok(store.runs(&id, None, 1)?))
            .await?;
        if last
            .first()
            .is_some_and(|run| run.status == RunStatus::Running)
        {
            debug!(workflow = %workflow.id, "A run is going; the event doesn't start another");
            continue;
        }
        runs::start(
            session,
            &session.hub,
            workflow,
            IgnitionFireKind::Event,
            event.payload.clone(),
        )?;
    }
    Ok(())
}

/// Whether `event` starts `workflow`.
pub(super) fn ignites(workflow: &Workflow, event: &AppEvent) -> bool {
    let Some(Ignition::AppEvent {
        event: kind,
        filter,
    }) = summary::ignition(workflow)
    else {
        return false;
    };
    let own_run = event.kind == AppEventKind::WorkflowRunEnded
        && event.workflow_id.as_deref() == Some(workflow.id.as_str());
    workflow.enabled
        && *kind == event.kind
        && !own_run
        && matches(filter, event)
        && workflow.graph.validate().is_ok()
}

/// Whether every field `filter` sets matches `event`.
fn matches(filter: &EventFilter, event: &AppEvent) -> bool {
    let same = |want: &Option<String>, got: &Option<String>| want.is_none() || want == got;
    same(&filter.channel_id, &event.channel_id)
        && same(&filter.project_id, &event.project_id)
        && same(&filter.workflow_id, &event.workflow_id)
        && filter
            .contains
            .as_ref()
            .is_none_or(|needle| event.text.contains(needle.as_str()))
}

#[cfg(test)]
#[path = "app_events_tests.rs"]
mod tests;
