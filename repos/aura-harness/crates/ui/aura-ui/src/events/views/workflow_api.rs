//! What the UI and the session say about workflows: one request type
//! each way, carried by `UiEvent::WorkflowRequest` and
//! `UiCommand::WorkflowUpdate`. The WORKFLOWS tab's interim interface in
//! `views/workflows.rs` gives way to this once runs land.
//! See `docs/workflows.md`, "The API the UI uses".

use aura_core_workflows::{
    Graph, GraphProblem, Ignition, RunId, RunLog, RunStep, RunSummary, Workflow, WorkflowId,
    WorkflowVersion,
};
use serde::{Deserialize, Serialize};

/// A request of the UI about workflows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRequest {
    /// Every workflow: answered by [`WorkflowUpdate::SetList`]
    List,
    /// One workflow to edit: [`WorkflowUpdate::SetWorkflow`]
    Open(WorkflowId),
    /// A new disabled workflow with one manual ignition:
    /// [`WorkflowUpdate::Created`], then `SetList`
    Create {
        name: String,
    },
    /// A disabled copy of a workflow's latest version: `Created`, `SetList`
    Duplicate(WorkflowId),
    /// Store `graph` if the workflow is still at `base_version`: `Saved`,
    /// or `SaveRejected` then `SetWorkflow` of the stored one
    SaveGraph {
        id: WorkflowId,
        base_version: WorkflowVersion,
        graph: Graph,
    },
    /// `None` keeps the description
    Rename {
        id: WorkflowId,
        name: String,
        description: Option<String>,
    },
    SetEnabled {
        id: WorkflowId,
        enabled: bool,
    },
    /// Its run history is kept
    Delete(WorkflowId),
    /// Start a run now, with `payload` as its ignition: `RunChanged`
    RunNow {
        id: WorkflowId,
        payload: Option<serde_json::Value>,
    },
    CancelRun(RunId),
    /// Runs started before `before` (ms), newest first: `SetHistory`
    History {
        id: WorkflowId,
        before: Option<u64>,
        limit: u16,
    },
    /// `SetRunLog`
    RunLog(RunId),
    /// A new webhook secret, shown once: `WebhookSecret`
    RotateWebhookSecret {
        id: WorkflowId,
    },
}

/// The session's word to the UI about workflows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowUpdate {
    SetList(Vec<WorkflowSummary>),
    /// After `Create` or `Duplicate`, before `SetList`
    Created {
        id: WorkflowId,
    },
    /// Any request refused, with why
    ActionFailed {
        id: Option<WorkflowId>,
        message: String,
    },
    SetWorkflow(Box<WorkflowDetail>),
    Saved {
        id: WorkflowId,
        version: WorkflowVersion,
    },
    SaveRejected {
        id: WorkflowId,
        reason: SaveRejection,
        current: WorkflowVersion,
    },
    SetHistory {
        id: WorkflowId,
        runs: Vec<RunSummary>,
    },
    /// Live, for open lists
    RunChanged(RunSummary),
    SetRunLog(RunLog),
    /// Live, for an open run log
    StepChanged {
        run_id: RunId,
        step: RunStep,
    },
    /// The webhook URL and secret, once
    WebhookSecret {
        id: WorkflowId,
        url: String,
        secret: String,
    },
}

/// Why a `SaveGraph` was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveRejection {
    /// The workflow changed since `base_version`
    Stale,
    /// No such workflow
    Missing,
}

/// A workflow, as the WORKFLOWS tab lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSummary {
    pub id: WorkflowId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub enabled: bool,
    pub ignition: IgnitionSummary,
    /// Agent nodes
    pub nodes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run: Option<RunSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_fire_at_ms: Option<u64>,
}

/// A workflow's ignition, in short.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IgnitionSummary {
    pub kind: IgnitionKind,
    /// Such as "Every day at 09:00"
    pub label: String,
}

/// Which kind of ignition a workflow has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IgnitionKind {
    Schedule,
    Webhook,
    AppEvent,
    Manual,
}

impl IgnitionKind {
    /// The kind of `ignition`.
    #[must_use]
    pub const fn of(ignition: &Ignition) -> Self {
        match ignition {
            Ignition::Schedule { .. } => Self::Schedule,
            Ignition::Webhook { .. } => Self::Webhook,
            Ignition::AppEvent { .. } => Self::AppEvent,
            Ignition::Manual => Self::Manual,
        }
    }
}

/// A workflow opened to edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowDetail {
    pub workflow: Workflow,
    /// What is wrong with its graph; empty when it can run
    #[serde(default)]
    pub problems: Vec<GraphProblem>,
    /// The permanent agents a node can be
    #[serde(default)]
    pub definitions: Vec<String>,
}
