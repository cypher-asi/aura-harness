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

/// Where events are sent to start workflows from off the loop.
pub(crate) type EventSender = tokio::sync::mpsc::UnboundedSender<AppEvent>;

/// Take events from `rx` and start what each ignites, for as long as the
/// app runs; set up once, as the loop starts.
pub(super) fn listen(session: Session, mut rx: tokio::sync::mpsc::UnboundedReceiver<AppEvent>) {
    tokio::spawn(async move {
        while let Some(mut event) = rx.recv().await {
            if event.project_id.is_none() {
                event.project_id = project_of_agent(&session, &event.payload);
            }
            fire(session.clone(), event);
        }
    });
}

/// The project of the agent `payload` names (`agent_id`), if any.
fn project_of_agent(session: &Session, payload: &serde_json::Value) -> Option<String> {
    let agent = payload
        .get("agent_id")
        .and_then(serde_json::Value::as_str)
        .and_then(|hex| aura_core_types::AgentId::from_hex(hex).ok())?;
    crate::event_loop::subagents::lock(&session.hub.registry)
        .find(agent)
        .and_then(|found| found.project_id.clone())
}

impl AppEvent {
    /// `MergeLanded` or `MergeFailed`, for the merge queue's `entry`, which ended.
    pub(crate) fn merge(entry: &aura_exec_merge_queue::MergeEntry) -> Self {
        let kind = if entry.status == aura_exec_merge_queue::MergeStatus::Merged {
            AppEventKind::MergeLanded
        } else {
            AppEventKind::MergeFailed
        };
        Self {
            kind,
            channel_id: entry.origin.channel.clone(),
            project_id: None,
            text: format!(
                "{} {}",
                entry.branch,
                entry.detail.as_deref().unwrap_or_default()
            ),
            workflow_id: None,
            payload: serde_json::json!({
                "branch": entry.branch,
                "head": entry.head,
                "merged": entry.merged,
                "agent_id": entry.origin.agent,
                "detail": entry.detail,
            }),
        }
    }

    /// `TaskFinished`, for `task`.
    pub(crate) fn task_finished(task: &aura_ui::events::TaskView) -> Self {
        Self {
            kind: AppEventKind::TaskFinished,
            channel_id: None,
            project_id: None,
            text: format!(
                "{} {}",
                task.title,
                task.summary.as_deref().unwrap_or_default()
            ),
            workflow_id: None,
            payload: serde_json::json!({
                "task_id": task.id,
                "title": task.title,
                "agent_id": task.agent_id,
                "ok": crate::event_loop::tasks::ended_well(task.state),
                "summary": task.summary,
            }),
        }
    }

    /// `PlanWritten`, for the plan at `plan` that `agent` wrote.
    pub(crate) fn plan_written(agent: aura_core_types::AgentId, plan: &str) -> Self {
        Self {
            kind: AppEventKind::PlanWritten,
            channel_id: None,
            project_id: None,
            text: plan.to_string(),
            workflow_id: None,
            payload: serde_json::json!({ "agent_id": agent.to_hex(), "plan": plan }),
        }
    }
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
