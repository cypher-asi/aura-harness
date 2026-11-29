//! What starts a run.

use serde::{Deserialize, Serialize};

/// How far back a missed scheduled fire is still run when the app opens
/// again, by default: one hour.
pub const DEFAULT_CATCH_UP_MS: u64 = 60 * 60 * 1000;

/// The trigger of a workflow: its one ignition node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Ignition {
    /// A cron schedule (five fields), in `timezone` (an IANA name; the
    /// system's when `None`).
    Schedule {
        cron: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timezone: Option<String>,
        #[serde(default)]
        catch_up: CatchUp,
    },
    /// An HTTP POST to the app's webhook route for `hook_id`. Its secret
    /// is stored apart, sealed, never in the graph.
    Webhook { hook_id: String },
    /// An event of the app, optionally narrowed by `filter`.
    AppEvent {
        event: AppEventKind,
        #[serde(default)]
        filter: EventFilter,
    },
    /// Only "Run now".
    Manual,
}

/// What a schedule does about fires missed while the app was closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "policy")]
pub enum CatchUp {
    /// Missed fires are recorded as missed and not run.
    Skip,
    /// One run for all the missed fires, when the latest of them is no
    /// older than `within_ms`; older ones are recorded as missed.
    RunOnce { within_ms: u64 },
}

impl Default for CatchUp {
    fn default() -> Self {
        Self::RunOnce {
            within_ms: DEFAULT_CATCH_UP_MS,
        }
    }
}

/// The events of the app a workflow can start on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppEventKind {
    /// A post in a channel.
    ChannelPost,
    /// The merge queue merged a branch.
    MergeLanded,
    /// The merge queue could not merge a branch.
    MergeFailed,
    /// An agent's turn ended.
    TurnEnded,
    /// A plan was written.
    PlanWritten,
    /// A task finished.
    TaskFinished,
    /// A run of another workflow ended.
    WorkflowRunEnded,
}

/// Narrows an app event: every field set must match. Empty matches all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventFilter {
    /// Only events of this channel
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    /// Only events of this project
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Only events whose text contains this
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// Only runs of this workflow ([`AppEventKind::WorkflowRunEnded`])
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_id: Option<String>,
}
