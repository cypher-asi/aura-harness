//! The workflows the WORKFLOWS app lists: each one's state, what starts
//! it, when it runs next and how its last run went, as the session's
//! [`WorkflowSummary`] says (see [`WorkflowView::of`]).

use super::workflow_api::{IgnitionKind, WorkflowSummary};
use aura_core_workflows::RunStatus;
use serde::{Deserialize, Serialize};

/// What starts a workflow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowIgnition {
    /// A schedule (`every 1h`, a cron line)
    #[default]
    Schedule,
    /// A call to its webhook
    Webhook,
    /// An event in aura or a connected service (`push to main`)
    Event,
    /// Only started by hand
    Manual,
}

impl WorkflowIgnition {
    /// Its name as the list shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Webhook => "webhook",
            Self::Event => "event",
            Self::Manual => "manual",
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRunStatus {
    /// Every step finished
    #[default]
    Ok,
    /// A step failed
    Failed,
    /// It was stopped
    Cancelled,
    /// It was due while the app was closed, and did not run
    Missed,
}

impl WorkflowRunStatus {
    /// Its name as the list shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Missed => "missed",
        }
    }
}

/// A run that ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRun {
    pub status: WorkflowRunStatus,
    /// When it ended, in ms since the Unix epoch
    pub at_ms: u64,
}

/// One workflow as the list shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowView {
    /// Stable id
    pub id: String,
    pub name: String,
    /// Whether its ignition starts it
    pub enabled: bool,
    /// Whether a run is under way
    #[serde(default)]
    pub running: bool,
    pub ignition: WorkflowIgnition,
    /// The ignition in a few words (`every 1h`, `push to main`); may be
    /// empty
    #[serde(default)]
    pub ignition_label: String,
    /// When it runs next, in ms since the Unix epoch; `None` when nothing
    /// is scheduled (a webhook, an event, or disabled)
    #[serde(default)]
    pub next_run_ms: Option<u64>,
    /// Its last run, if it has run
    #[serde(default)]
    pub last_run: Option<WorkflowRun>,
    /// How many steps it has
    #[serde(default)]
    pub nodes: usize,
}

impl WorkflowView {
    /// `summary`, as the list shows it: a run under way makes it running,
    /// and only a run that ended is its last run.
    #[must_use]
    pub fn of(summary: &WorkflowSummary) -> Self {
        let last = summary.last_run.as_ref();
        let running = last.is_some_and(|run| run.status == RunStatus::Running);
        let ended = last.and_then(|run| {
            let status = match run.status {
                RunStatus::Running => return None,
                RunStatus::Succeeded => WorkflowRunStatus::Ok,
                RunStatus::Failed => WorkflowRunStatus::Failed,
                RunStatus::Cancelled => WorkflowRunStatus::Cancelled,
                RunStatus::Missed => WorkflowRunStatus::Missed,
            };
            let at_ms = run.ended_at_ms.unwrap_or(run.started_at_ms);
            Some(WorkflowRun { status, at_ms })
        });
        Self {
            id: summary.id.as_str().to_string(),
            name: summary.name.clone(),
            enabled: summary.enabled,
            running,
            ignition: match summary.ignition.kind {
                IgnitionKind::Schedule => WorkflowIgnition::Schedule,
                IgnitionKind::Webhook => WorkflowIgnition::Webhook,
                IgnitionKind::AppEvent => WorkflowIgnition::Event,
                IgnitionKind::Manual => WorkflowIgnition::Manual,
            },
            ignition_label: summary.ignition.label.clone(),
            next_run_ms: summary.next_fire_at_ms,
            last_run: ended,
            nodes: summary.nodes,
        }
    }
}
