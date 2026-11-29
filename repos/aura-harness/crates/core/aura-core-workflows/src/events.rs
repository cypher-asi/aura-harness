//! What happens in a run, as the events it is stored as, and the fold
//! that turns them back into its log.
//!
//! # Invariants
//!
//! * A run's state is `fold(events)`: loading a run replays its events,
//!   and the same events always give the same [`RunLog`].
//! * Events only add: a step is never removed, a later event for the same
//!   node and attempt only fills it in.

use crate::ids::{NodeId, RunId, WorkflowId, WorkflowVersion};
use crate::run::{
    summary, AgentRef, IgnitionFireKind, RunLog, RunStatus, RunStep, RunSummary, StepStatus,
};
use serde::{Deserialize, Serialize};

/// One thing that happened in a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "event")]
pub enum RunEvent {
    /// The run started; always its first event.
    Started {
        run_id: RunId,
        workflow_id: WorkflowId,
        version: WorkflowVersion,
        fired_by: IgnitionFireKind,
        at_ms: u64,
    },
    /// A node is waiting its turn.
    NodePending { node: NodeId, label: String },
    /// An attempt at a node started, with the agent doing it.
    NodeStarted {
        node: NodeId,
        attempt: u8,
        agent: Option<AgentRef>,
        /// The rendered prompt, cut to `SUMMARY_BYTES`
        input_summary: String,
        at_ms: u64,
    },
    /// An attempt at a node ended.
    NodeFinished {
        node: NodeId,
        attempt: u8,
        status: StepStatus,
        /// The output, cut to `SUMMARY_BYTES`
        output_summary: String,
        error: Option<String>,
        tool_calls: u32,
        cost_usd: Option<f64>,
        record_seqs: Option<(u64, u64)>,
        at_ms: u64,
    },
    /// The run ended; always its last event.
    Finished { status: RunStatus, at_ms: u64 },
}

impl RunEvent {
    /// `NodeStarted` with `input` cut to a summary.
    #[must_use]
    pub fn node_started(
        node: NodeId,
        attempt: u8,
        agent: Option<AgentRef>,
        input: &str,
        at_ms: u64,
    ) -> Self {
        Self::NodeStarted {
            node,
            attempt,
            agent,
            input_summary: summary(input),
            at_ms,
        }
    }
}

/// The log of the run `events` describe, or `None` when they don't start
/// with [`RunEvent::Started`].
#[must_use]
pub fn fold(events: &[RunEvent]) -> Option<RunLog> {
    let (first, rest) = events.split_first()?;
    let RunEvent::Started {
        run_id,
        workflow_id,
        version,
        fired_by,
        at_ms,
    } = first
    else {
        return None;
    };
    let mut log = RunLog {
        run: RunSummary {
            run_id: run_id.clone(),
            workflow_id: workflow_id.clone(),
            version: *version,
            fired_by: *fired_by,
            status: RunStatus::Running,
            started_at_ms: *at_ms,
            ended_at_ms: None,
            cost_usd: None,
        },
        steps: Vec::new(),
    };
    for event in rest {
        apply(&mut log, event);
    }
    Some(log)
}

/// `event` applied to `log`.
fn apply(log: &mut RunLog, event: &RunEvent) {
    match event {
        RunEvent::Started { .. } => {}
        RunEvent::NodePending { node, label } => log.steps.push(pending(node, label)),
        RunEvent::NodeStarted {
            node,
            attempt,
            agent,
            input_summary,
            at_ms,
        } => {
            let step = attempt_step(log, node, *attempt);
            step.agent.clone_from(agent);
            step.input_summary.clone_from(input_summary);
            step.started_at_ms = Some(*at_ms);
            step.status = StepStatus::Running;
        }
        RunEvent::NodeFinished { .. } => finish_step(log, event),
        RunEvent::Finished { status, at_ms } => finish_run(log, *status, *at_ms),
    }
}

fn pending(node: &NodeId, label: &str) -> RunStep {
    RunStep {
        node: node.clone(),
        label: label.to_string(),
        attempt: 0,
        agent: None,
        started_at_ms: None,
        ended_at_ms: None,
        status: StepStatus::Pending,
        input_summary: String::new(),
        output_summary: String::new(),
        error: None,
        tool_calls: 0,
        cost_usd: None,
        record_seqs: None,
    }
}

/// The step of `node`'s `attempt`: its pending row on a first attempt, a
/// new row (with the node's label) on a retry.
fn attempt_step<'a>(log: &'a mut RunLog, node: &NodeId, attempt: u8) -> &'a mut RunStep {
    let found = log
        .steps
        .iter()
        .rposition(|s| &s.node == node && (s.attempt == attempt || s.attempt == 0));
    let at = if let Some(at) = found {
        at
    } else {
        let label = log
            .steps
            .iter()
            .find(|s| &s.node == node)
            .map(|s| s.label.clone())
            .unwrap_or_default();
        log.steps.push(pending(node, &label));
        log.steps.len() - 1
    };
    let step = &mut log.steps[at];
    step.attempt = attempt;
    step
}

fn finish_step(log: &mut RunLog, event: &RunEvent) {
    let RunEvent::NodeFinished {
        node,
        attempt,
        status,
        output_summary,
        error,
        tool_calls,
        cost_usd,
        record_seqs,
        at_ms,
    } = event
    else {
        return;
    };
    let step = attempt_step(log, node, *attempt);
    step.status = *status;
    step.output_summary.clone_from(output_summary);
    step.error.clone_from(error);
    step.tool_calls = *tool_calls;
    step.cost_usd = *cost_usd;
    step.record_seqs = *record_seqs;
    step.ended_at_ms = Some(*at_ms);
}

/// Mark the run over: steps still waiting are skipped, and its cost is
/// what its steps cost.
fn finish_run(log: &mut RunLog, status: RunStatus, at_ms: u64) {
    log.run.status = status;
    log.run.ended_at_ms = Some(at_ms);
    for step in &mut log.steps {
        if step.status == StepStatus::Pending {
            step.status = StepStatus::Skipped;
        }
    }
    let costs: Vec<f64> = log.steps.iter().filter_map(|s| s.cost_usd).collect();
    log.run.cost_usd = (!costs.is_empty()).then(|| costs.iter().sum());
}
