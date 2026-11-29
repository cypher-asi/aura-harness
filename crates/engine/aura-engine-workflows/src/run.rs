//! Walking one run of a workflow, node by node.

use crate::runner::{NodeJob, NodeOutcome, NodeRunner, RunSink};
use aura_core_workflows::{
    summary, AgentNode, GraphError, IgnitionFireKind, NodeId, NodeKind, RenderInputs, RunEvent,
    RunId, RunLog, RunStatus, StepStatus, Workflow,
};
use std::collections::BTreeMap;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// A run to make.
#[derive(Debug, Clone)]
pub struct RunRequest {
    pub workflow: Workflow,
    pub run_id: RunId,
    pub fired_by: IgnitionFireKind,
    /// What fired it: `{{ignition}}` in prompts
    pub payload: serde_json::Value,
    /// Milliseconds since the Unix epoch, now
    pub clock: fn() -> u64,
}

/// Why a run could not be made or was cut short.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// Its graph doesn't validate; nothing was recorded.
    #[error("the workflow can't run: {}", .0.first().map(ToString::to_string).unwrap_or_default())]
    Invalid(Vec<GraphError>),
    /// Its events could not be recorded; the run stopped there.
    #[error("could not record the run: {0}")]
    Sink(String),
}

/// What the run has done so far.
struct Progress<'a> {
    request: &'a RunRequest,
    sink: &'a dyn RunSink,
    events: Vec<RunEvent>,
    stored: usize,
    outputs: BTreeMap<NodeId, String>,
    previous: Option<String>,
}

impl Progress<'_> {
    async fn push(&mut self, event: RunEvent) -> Result<RunLog, RunError> {
        self.events.push(event);
        let log = self
            .sink
            .record(&self.events, self.stored)
            .await
            .map_err(RunError::Sink)?;
        self.stored = self.events.len();
        Ok(log)
    }

    async fn finish(&mut self, status: RunStatus) -> Result<RunLog, RunError> {
        let at_ms = (self.request.clock)();
        self.push(RunEvent::Finished { status, at_ms }).await
    }
}

/// Run `request` to its end through `runner`, recording it in `sink`.
/// Returns the run's final log.
///
/// # Errors
/// [`RunError::Invalid`] before anything is recorded; [`RunError::Sink`]
/// when recording fails.
pub async fn run_workflow(
    request: &RunRequest,
    runner: &dyn NodeRunner,
    sink: &dyn RunSink,
    cancel: &CancellationToken,
) -> Result<RunLog, RunError> {
    let order = request
        .workflow
        .graph
        .validate()
        .map_err(RunError::Invalid)?
        .order;
    let nodes = agent_nodes(&request.workflow, &order);
    let mut progress = Progress {
        request,
        sink,
        events: Vec::new(),
        stored: 0,
        outputs: BTreeMap::new(),
        previous: None,
    };
    let mut first = vec![RunEvent::Started {
        run_id: request.run_id.clone(),
        workflow_id: request.workflow.id.clone(),
        version: request.workflow.version,
        fired_by: request.fired_by,
        at_ms: (request.clock)(),
    }];
    first.extend(nodes.iter().map(|(id, label, _)| RunEvent::NodePending {
        node: id.clone(),
        label: label.clone(),
    }));
    progress.events = first;
    sink.record(&progress.events, 0)
        .await
        .map_err(RunError::Sink)?;
    progress.stored = progress.events.len();
    for (id, label, agent) in &nodes {
        let status = run_node(&mut progress, runner, cancel, (id, label, agent)).await?;
        match status {
            StepStatus::Succeeded => {}
            StepStatus::Cancelled => return progress.finish(RunStatus::Cancelled).await,
            _ => return progress.finish(RunStatus::Failed).await,
        }
    }
    progress.finish(RunStatus::Succeeded).await
}

/// The agent nodes of `workflow`, in `order`, with their labels.
fn agent_nodes(workflow: &Workflow, order: &[NodeId]) -> Vec<(NodeId, String, AgentNode)> {
    order
        .iter()
        .filter_map(|id| {
            let node = workflow.graph.node(id)?;
            match &node.kind {
                NodeKind::Agent(agent) => Some((id.clone(), node.label.clone(), agent.clone())),
                NodeKind::Ignition(_) => None,
            }
        })
        .collect()
}

/// Run one node, retrying it as it allows; returns how its last attempt
/// ended.
async fn run_node(
    progress: &mut Progress<'_>,
    runner: &dyn NodeRunner,
    cancel: &CancellationToken,
    (id, label, agent): (&NodeId, &String, &AgentNode),
) -> Result<StepStatus, RunError> {
    let attempts = agent.retry.max_attempts.max(1);
    let mut status = StepStatus::Failed;
    for attempt in 1..=attempts {
        if cancel.is_cancelled() {
            return Ok(StepStatus::Cancelled);
        }
        let job = job(progress, id, label, agent, attempt);
        status = attempt_node(progress, runner, cancel, &job, agent.timeout_ms).await?;
        if matches!(status, StepStatus::Succeeded | StepStatus::Cancelled) || attempt == attempts {
            break;
        }
        let backoff = Duration::from_millis(agent.retry.backoff_ms);
        tokio::select! {
            () = cancel.cancelled() => return Ok(StepStatus::Cancelled),
            () = tokio::time::sleep(backoff) => {}
        }
    }
    Ok(status)
}

/// The job of `attempt` at node `id`, its prompt rendered from what ran
/// before it.
fn job(
    progress: &Progress<'_>,
    id: &NodeId,
    label: &str,
    agent: &AgentNode,
    attempt: u8,
) -> NodeJob {
    let request = progress.request;
    let started_ms = match progress.events.first() {
        Some(RunEvent::Started { at_ms, .. }) => *at_ms,
        _ => 0,
    };
    let started = i64::try_from(started_ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| at.to_rfc3339())
        .unwrap_or_default();
    let prompt = agent.instructions.render(&RenderInputs {
        ignition: &request.payload,
        outputs: &progress.outputs,
        previous: progress.previous.as_deref(),
        run_id: request.run_id.as_str(),
        run_started_at: &started,
        workflow_name: &request.workflow.name,
    });
    NodeJob {
        run_id: request.run_id.clone(),
        workflow_id: request.workflow.id.clone(),
        workflow_name: request.workflow.name.clone(),
        node: id.clone(),
        label: label.to_string(),
        attempt,
        definition: agent.definition.clone(),
        prompt,
        placement: agent.placement,
        model: agent.model.clone(),
        project_id: request.workflow.project_id.clone(),
    }
}

/// One attempt at `job`, bounded by `timeout_ms`; records its start and
/// end and returns how it ended.
async fn attempt_node(
    progress: &mut Progress<'_>,
    runner: &dyn NodeRunner,
    cancel: &CancellationToken,
    job: &NodeJob,
    timeout_ms: u64,
) -> Result<StepStatus, RunError> {
    let clock = progress.request.clock;
    let agent = runner.start(job).await;
    let (agent, outcome) = match agent {
        Ok(agent) => {
            let started = RunEvent::node_started(
                job.node.clone(),
                job.attempt,
                agent.clone(),
                &job.prompt,
                clock(),
            );
            progress.push(started).await?;
            let outcome = bounded(runner, job, agent.as_ref(), cancel, timeout_ms).await;
            (agent, outcome)
        }
        Err(error) => {
            let started =
                RunEvent::node_started(job.node.clone(), job.attempt, None, &job.prompt, clock());
            progress.push(started).await?;
            (None, Attempt::StartFailed(error))
        }
    };
    drop(agent);
    let finished = finished_event(job, &outcome, clock());
    if let Attempt::Done(NodeOutcome {
        result: Ok(output), ..
    }) = &outcome
    {
        progress
            .outputs
            .insert(job.node.clone(), output.text.clone());
        progress.previous = Some(output.text.clone());
    }
    let status = outcome.status();
    progress.push(finished).await?;
    Ok(status)
}

/// How an attempt ended.
enum Attempt {
    Done(NodeOutcome),
    StartFailed(String),
    TimedOut(u64),
    Cancelled,
}

impl Attempt {
    fn status(&self) -> StepStatus {
        match self {
            Self::Done(NodeOutcome { result: Ok(_), .. }) => StepStatus::Succeeded,
            Self::Done(_) | Self::StartFailed(_) => StepStatus::Failed,
            Self::TimedOut(_) => StepStatus::TimedOut,
            Self::Cancelled => StepStatus::Cancelled,
        }
    }
}

/// Run `job`, stopping it at `timeout_ms` or when `cancel` fires.
async fn bounded(
    runner: &dyn NodeRunner,
    job: &NodeJob,
    agent: Option<&aura_core_workflows::AgentRef>,
    cancel: &CancellationToken,
    timeout_ms: u64,
) -> Attempt {
    let child = cancel.child_token();
    let limit = Duration::from_millis(timeout_ms);
    match tokio::time::timeout(limit, runner.run(job, agent, child.clone())).await {
        Ok(_) if cancel.is_cancelled() => Attempt::Cancelled,
        Ok(outcome) => Attempt::Done(outcome),
        Err(_elapsed) => {
            child.cancel();
            Attempt::TimedOut(timeout_ms)
        }
    }
}

fn finished_event(job: &NodeJob, attempt: &Attempt, at_ms: u64) -> RunEvent {
    let status = attempt.status();
    let (output, error, tool_calls, cost_usd, record_seqs) = match attempt {
        Attempt::Done(NodeOutcome {
            result: Ok(out), ..
        }) => (
            summary(&out.text),
            None,
            out.tool_calls,
            out.cost_usd,
            out.record_seqs,
        ),
        Attempt::Done(NodeOutcome {
            result: Err(why), ..
        })
        | Attempt::StartFailed(why) => (String::new(), Some(why.clone()), 0, None, None),
        Attempt::TimedOut(ms) => (String::new(), Some(timed_out(*ms)), 0, None, None),
        Attempt::Cancelled => (String::new(), Some("Cancelled".to_string()), 0, None, None),
    };
    RunEvent::NodeFinished {
        node: job.node.clone(),
        attempt: job.attempt,
        status,
        output_summary: output,
        error,
        tool_calls,
        cost_usd,
        record_seqs,
        at_ms,
    }
}

fn timed_out(ms: u64) -> String {
    let minutes = ms / 60_000;
    if minutes > 0 {
        format!("Timed out after {minutes} min")
    } else {
        format!("Timed out after {} s", ms / 1000)
    }
}
