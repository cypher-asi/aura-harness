//! The workflows the WORKFLOWS app lists: each one's state, what starts
//! it, when it runs next and how its last run went.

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
}

impl WorkflowIgnition {
    /// Its name as the list shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Webhook => "webhook",
            Self::Event => "event",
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
}

impl WorkflowRunStatus {
    /// Its name as the list shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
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

/// What the user asked of a workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum WorkflowAction {
    /// Send the list again
    Refresh,
    /// Make a workflow called `name` (the id is ignored)
    Create { name: String },
    /// Call it `name`
    Rename { name: String },
    /// Make a copy of it
    Duplicate,
    /// Delete it, after the user confirmed
    Delete,
    /// Turn its ignition on or off
    SetEnabled { enabled: bool },
    /// Start a run now
    RunNow,
}
