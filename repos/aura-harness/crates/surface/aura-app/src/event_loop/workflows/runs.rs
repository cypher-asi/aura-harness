//! Running workflows: the app's `NodeRunner` (each agent node a new
//! instance of its permanent agent, given the node's prompt as a turn
//! through its kernel) and `RunSink` (the store, then the UI).
//!
//! # Invariants
//!
//! * A node's agent is a real agent: registered, given its prompt as a
//!   harness notice, so policy, approvals, records and traces apply. Its
//!   first prompt carries the run's provenance.
//! * A node set to run in the cloud is refused, never run here instead,
//!   until cloud placement for workflow nodes is wired.
//! * Waiting for a node's turn is bounded by the engine's node timeout; a
//!   cancelled or timed-out node has its agent's turn stopped.

use super::Session;
use crate::event_loop::notices::Notice;
use crate::event_loop::subagents::{lock, AgentHub};
use aura_core_types::AgentId;
use aura_core_workflows::{
    AgentRef, IgnitionFireKind, Placement, RunEvent, RunId, RunLog, StepStatus, Workflow,
};
use aura_engine_workflows::{
    run_workflow, NodeJob, NodeOutcome, NodeOutput, NodeRunner, RunRequest, RunSink,
};
use aura_ui::events::WorkflowUpdate;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// Longest node output kept for the next nodes' prompts, in bytes.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// Runs under way and the node turns they wait for.
#[derive(Default)]
pub(crate) struct LiveRuns {
    /// Each run under way, to cancel it
    runs: Mutex<HashMap<RunId, CancellationToken>>,
    /// Each node agent whose turn a run waits for
    waits: Mutex<HashMap<AgentId, oneshot::Sender<Result<NodeReply, String>>>>,
    /// Whether runs left over from the last time the app ran were marked
    swept: std::sync::atomic::AtomicBool,
    /// Every agent a run started for a node, so their turns don't ignite
    /// `TurnEnded` workflows
    node_agents: Mutex<std::collections::HashSet<AgentId>>,
    /// Where app events go to start workflows, once the loop runs
    events: std::sync::OnceLock<super::app_events::EventSender>,
    /// The port webhooks listen on, once they do; 0 before
    hook_port: std::sync::atomic::AtomicU16,
}

impl LiveRuns {
    /// Stop run `run_id`; whether it was under way.
    pub(super) fn cancel(&self, run_id: &RunId) -> bool {
        lock(&self.runs)
            .get(run_id)
            .map(CancellationToken::cancel)
            .is_some()
    }

    /// The turn of `agent` ended with `reply`: give it to the run waiting.
    pub(crate) fn turn_ended(&self, agent: AgentId, reply: Result<NodeReply, String>) {
        if let Some(waiting) = lock(&self.waits).remove(&agent) {
            let _ = waiting.send(reply);
        }
    }

    pub(in crate::event_loop) fn set_hook_port(&self, port: u16) {
        self.hook_port
            .store(port, std::sync::atomic::Ordering::Release);
    }

    pub(super) fn hook_port(&self) -> Option<u16> {
        Some(self.hook_port.load(std::sync::atomic::Ordering::Acquire)).filter(|&p| p != 0)
    }

    /// Whether the left-over runs are still to be marked; true once.
    pub(super) fn sweep_due(&self) -> bool {
        !self.swept.swap(true, std::sync::atomic::Ordering::AcqRel)
    }

    /// Whether a run waits for `agent`'s turn.
    /// Hand `event` to the workflows it ignites, from anywhere; dropped
    /// before the loop runs.
    pub(crate) fn send_event(&self, event: super::app_events::AppEvent) {
        if let Some(events) = self.events.get() {
            let _ = events.send(event);
        }
    }

    pub(super) fn set_events(&self, events: super::app_events::EventSender) -> bool {
        self.events.set(events).is_ok()
    }

    /// Whether a workflow run started `agent` for one of its nodes.
    pub(crate) fn is_node_agent(&self, agent: AgentId) -> bool {
        lock(&self.node_agents).contains(&agent)
    }

    pub(crate) fn waits_for(&self, agent: AgentId) -> bool {
        lock(&self.waits).contains_key(&agent)
    }
}

/// Start a run of `workflow` on its own task. Returns its id.
pub(super) fn start(
    session: &Session,
    hub: &Arc<AgentHub>,
    workflow: Workflow,
    fired_by: IgnitionFireKind,
    payload: serde_json::Value,
) -> anyhow::Result<RunId> {
    let run_id = RunId::new(format!("run-{}", uuid::Uuid::new_v4().simple()))?;
    let cancel = CancellationToken::new();
    lock(&hub.workflows.live.runs).insert(run_id.clone(), cancel.clone());
    let request = RunRequest {
        workflow,
        run_id: run_id.clone(),
        fired_by,
        payload,
        clock: aura_core_types::time::now_ms,
    };
    let runner = HubRunner {
        hub: Arc::clone(hub),
        cloud: session.cloud.clone(),
    };
    let sink = StoreSink {
        session: session.clone(),
    };
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        match run_workflow(&request, &runner, &sink, &cancel).await {
            Ok(log) => info!(run = %log.run.run_id, status = ?log.run.status, "Workflow run ended"),
            Err(error) => {
                warn!(run = %request.run_id, %error, "Workflow run stopped");
                sink.session
                    .failed(Some(request.workflow.id.clone()), error.to_string())
                    .await;
            }
        }
        lock(&hub.workflows.live.runs).remove(&request.run_id);
        let _ = super::requests::send_list(&sink.session).await;
    });
    Ok(run_id)
}

/// Records a run's events in the store and tells the UI.
struct StoreSink {
    session: Session,
}

#[async_trait::async_trait]
impl RunSink for StoreSink {
    async fn record(&self, events: &[RunEvent], stored: usize) -> Result<RunLog, String> {
        let all = events.to_vec();
        let log = self
            .session
            .blocking(move |store| Ok(store.record(&all, stored)?))
            .await
            .map_err(|error| format!("{error:#}"))?;
        self.session
            .send(WorkflowUpdate::RunChanged(log.run.clone()))
            .await;
        if let Some(step) = changed_step(&log, &events[stored..]) {
            let run_id = log.run.run_id.clone();
            self.session
                .send(WorkflowUpdate::StepChanged { run_id, step })
                .await;
        }
        if stored == 0 {
            let _ = super::requests::send_list(&self.session).await;
        }
        if log.run.status.is_over() && events.len() > stored {
            super::app_events::fire(self.session.clone(), run_ended_event(&log));
        }
        Ok(log)
    }
}

/// The step the newest of `new` events changed, if one.
fn changed_step(log: &RunLog, new: &[RunEvent]) -> Option<aura_core_workflows::RunStep> {
    let (node, attempt) = new.iter().rev().find_map(|event| match event {
        RunEvent::NodeStarted { node, attempt, .. }
        | RunEvent::NodeFinished { node, attempt, .. } => Some((node, *attempt)),
        _ => None,
    })?;
    log.steps
        .iter()
        .rev()
        .find(|s| &s.node == node && s.attempt == attempt)
        .cloned()
}

/// What a node's agent answered at the end of its turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NodeReply {
    /// Its final reply
    pub(crate) text: String,
    /// Tools it called on the way
    pub(crate) tool_calls: u32,
}

impl NodeReply {
    /// The reply ending `messages`, the node agent's whole conversation.
    pub(crate) fn of(messages: &[aura_model::Message]) -> Self {
        let tool_calls = messages
            .iter()
            .flat_map(|m| &m.content)
            .filter(|block| block.is_tool_use())
            .count();
        Self {
            text: super::last_reply(messages),
            tool_calls: u32::try_from(tool_calls).unwrap_or(u32::MAX),
        }
    }
}

/// Runs each node as a new agent of the hub.
struct HubRunner {
    hub: Arc<AgentHub>,
    cloud: crate::event_loop::cloud::canceller::CloudCanceller,
}

impl HubRunner {
    /// The output of `agent`'s step that ended with `reply`: with what it
    /// cost and where its turn is in its record, read off the loop.
    async fn output(&self, agent: AgentId, reply: NodeReply) -> NodeOutput {
        let hub = Arc::clone(&self.hub);
        let (cost_usd, record_seqs) =
            tokio::task::spawn_blocking(move || hub.record_cost_and_span(agent))
                .await
                .unwrap_or_default();
        NodeOutput {
            text: cut(reply.text),
            tool_calls: reply.tool_calls,
            cost_usd,
            record_seqs,
        }
    }
}

#[async_trait::async_trait]
impl NodeRunner for HubRunner {
    async fn start(&self, job: &NodeJob) -> Result<Option<AgentRef>, String> {
        let hub = Arc::clone(&self.hub);
        let (definition, title, project) = (
            job.definition.clone(),
            format!("{} › {}", job.workflow_name, job.label),
            job.project_id.clone(),
        );
        let cloud = job.placement == Placement::Cloud;
        let spawned_by = aura_store_db::SpawnedBy::Workflow {
            workflow_id: job.workflow_id.clone(),
            run_id: job.run_id.clone(),
            node_id: job.node.clone(),
        };
        let agent = tokio::task::spawn_blocking(move || {
            let mut registry = lock(&hub.registry);
            let agent = registry
                .create_spawned_instance(&definition, project.as_deref(), &title, spawned_by)
                .map_err(|error| format!("Could not start a {definition}: {error}"))?;
            let agent_id = agent.agent_id();
            drop(registry);
            // A cloud node starts on a machine of its own before its turn,
            // as a member of a cloud channel does, and never runs here.
            if cloud {
                lock(&hub.cloud_starts).insert(agent_id);
                lock(&hub.cloud_members).insert(agent_id);
            }
            Ok::<_, String>(AgentRef {
                id: agent_id.to_hex(),
                code: agent.code.clone(),
            })
        })
        .await
        .map_err(|error| format!("Could not start the node's agent: {error}"))??;
        self.hub.send_agent_list().await;
        Ok(Some(agent))
    }

    async fn run(
        &self,
        job: &NodeJob,
        agent: Option<&AgentRef>,
        cancel: CancellationToken,
    ) -> NodeOutcome {
        let failed = |why: String| NodeOutcome {
            agent: agent.cloned(),
            result: Err(why),
        };
        let Some(agent_id) = agent.and_then(|a| AgentId::from_hex(&a.id).ok()) else {
            return failed("The node has no agent".to_string());
        };
        let (tx, rx) = oneshot::channel();
        lock(&self.hub.workflows.live.waits).insert(agent_id, tx);
        lock(&self.hub.workflows.live.node_agents).insert(agent_id);
        let notice = Notice {
            to: agent_id,
            shown: format!("Workflow {}: {}", job.workflow_name, job.label),
            prompt: job.prompt.clone(),
            inbox: None,
            topic: None,
            urgent: false,
        };
        if self.hub.notices.send(notice).is_err() {
            lock(&self.hub.workflows.live.waits).remove(&agent_id);
            return failed("The app is closing".to_string());
        }
        let reply = tokio::select! {
            reply = rx => reply.unwrap_or_else(|_| Err("The agent's turn was dropped".to_string())),
            () = cancel.cancelled() => {
                lock(&self.hub.workflows.live.waits).remove(&agent_id);
                // Here or on its machine; a cloud start not begun yet won't be.
                lock(&self.hub.cloud_starts).remove(&agent_id);
                if !self.cloud.cancel(agent_id) {
                    self.hub.cancel(agent_id);
                }
                Err("Stopped".to_string())
            }
        };
        let result = match reply {
            Ok(reply) => Ok(self.output(agent_id, reply).await),
            Err(why) => Err(why),
        };
        NodeOutcome {
            agent: agent.cloned(),
            result,
        }
    }
}

/// `text` cut to [`MAX_OUTPUT_BYTES`] at a character boundary.
fn cut(mut text: String) -> String {
    if text.len() > MAX_OUTPUT_BYTES {
        let mut end = MAX_OUTPUT_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// Mark runs left running when the app last stopped as failed, their
/// running steps interrupted. Logged, never fatal.
pub(super) async fn interrupt_left_over(session: &Session) {
    let marked = session
        .blocking(|store| {
            let mut marked = 0;
            for run in store.running()? {
                let mut events = store.events(&run.run_id)?;
                let stored = events.len();
                for step in store
                    .run_log(&run.run_id)?
                    .map(|l| l.steps)
                    .unwrap_or_default()
                {
                    if step.status == StepStatus::Running {
                        events.push(interrupted(&step));
                    }
                }
                let at_ms = aura_core_types::time::now_ms();
                events.push(RunEvent::Finished {
                    status: aura_core_workflows::RunStatus::Failed,
                    at_ms,
                });
                store.record(&events, stored)?;
                marked += 1;
            }
            Ok(marked)
        })
        .await;
    match marked {
        Ok(0) => {}
        Ok(marked) => info!(marked, "Marked workflow runs the app stopped in as failed"),
        Err(error) => {
            warn!(error = %format!("{error:#}"), "Could not mark interrupted workflow runs");
        }
    }
}

fn interrupted(step: &aura_core_workflows::RunStep) -> RunEvent {
    RunEvent::NodeFinished {
        node: step.node.clone(),
        attempt: step.attempt,
        status: StepStatus::Interrupted,
        output_summary: String::new(),
        error: Some("The app stopped while it ran".to_string()),
        tool_calls: 0,
        cost_usd: None,
        record_seqs: None,
        at_ms: aura_core_types::time::now_ms(),
    }
}

/// The `WorkflowRunEnded` event of the run `log` ends.
fn run_ended_event(log: &RunLog) -> super::app_events::AppEvent {
    let run = &log.run;
    super::app_events::AppEvent {
        kind: aura_core_workflows::AppEventKind::WorkflowRunEnded,
        channel_id: None,
        project_id: None,
        text: format!("{:?}", run.status).to_lowercase(),
        workflow_id: Some(run.workflow_id.to_string()),
        payload: serde_json::json!({
            "workflow_id": run.workflow_id,
            "run_id": run.run_id,
            "status": run.status,
            "output": log.steps.last().map(|s| s.output_summary.clone()).unwrap_or_default(),
        }),
    }
}
