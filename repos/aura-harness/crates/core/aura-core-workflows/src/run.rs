//! Runs of a workflow and the structured log of their steps.

use crate::ids::{NodeId, RunId, WorkflowId, WorkflowVersion};
use serde::{Deserialize, Serialize};

/// How far along a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// A scheduled fire missed while the app was closed and not run
    Missed,
}

impl RunStatus {
    /// Whether the run has ended.
    #[must_use]
    pub const fn is_over(self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// What fired a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IgnitionFireKind {
    Schedule,
    Webhook,
    Event,
    Manual,
    /// A missed scheduled fire run when the app opened again
    CatchUp,
}

/// How far along one attempt at a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    TimedOut,
    Cancelled,
    /// Never ran: an earlier node failed or the run was cancelled
    Skipped,
    /// The app stopped while it ran
    Interrupted,
}

/// The agent doing a step, to open its chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRef {
    /// Agent id (hex)
    pub id: String,
    /// Its code, such as `REN12`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// A run, as lists show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_id: RunId,
    pub workflow_id: WorkflowId,
    pub version: WorkflowVersion,
    pub fired_by: IgnitionFireKind,
    pub status: RunStatus,
    pub started_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// One attempt at a node, in a run's log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunStep {
    pub node: NodeId,
    #[serde(default)]
    pub label: String,
    pub attempt: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at_ms: Option<u64>,
    pub status: StepStatus,
    /// The prompt it was given, cut to [`SUMMARY_BYTES`]
    #[serde(default)]
    pub input_summary: String,
    /// What it answered, cut to [`SUMMARY_BYTES`]
    #[serde(default)]
    pub output_summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub tool_calls: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// Its turn in the agent's record, first and last seq
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_seqs: Option<(u64, u64)>,
}

/// A run and every attempt at its nodes, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunLog {
    pub run: RunSummary,
    pub steps: Vec<RunStep>,
}

/// Longest input or output summary kept in a run log, in bytes.
pub const SUMMARY_BYTES: usize = 2048;

/// `text` cut to at most [`SUMMARY_BYTES`] bytes at a character boundary,
/// with `…` when cut.
#[must_use]
pub fn summary(text: &str) -> String {
    if text.len() <= SUMMARY_BYTES {
        return text.to_string();
    }
    let mut end = SUMMARY_BYTES - '…'.len_utf8();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}
