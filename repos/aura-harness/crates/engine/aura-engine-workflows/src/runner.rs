//! What the engine needs from the app: something to run a node's agent,
//! and somewhere to record what happens.

use aura_core_workflows::{AgentRef, NodeId, Placement, RunEvent, RunId, RunLog, WorkflowId};
use tokio_util::sync::CancellationToken;

/// One attempt at an agent node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeJob {
    pub run_id: RunId,
    pub workflow_id: WorkflowId,
    pub workflow_name: String,
    pub node: NodeId,
    pub label: String,
    pub attempt: u8,
    /// The permanent agent to start an instance of
    pub definition: String,
    /// The rendered prompt
    pub prompt: String,
    pub placement: Placement,
    pub model: Option<String>,
    /// The project its agent works in
    pub project_id: Option<String>,
}

/// What a node's agent answered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NodeOutput {
    /// Its final reply: the next nodes' `{{previous.output}}`
    pub text: String,
    pub tool_calls: u32,
    pub cost_usd: Option<f64>,
    /// Its turn in the agent's record
    pub record_seqs: Option<(u64, u64)>,
}

/// How an attempt at a node went.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeOutcome {
    /// The agent that did it, once one was started
    pub agent: Option<AgentRef>,
    /// Its output, or why there is none
    pub result: Result<NodeOutput, String>,
}

/// Runs a node's agent.
#[async_trait::async_trait]
pub trait NodeRunner: Send + Sync {
    /// The agent that will do `job`, once started; called before
    /// [`Self::run`] so the log can link to it while it works.
    async fn start(&self, job: &NodeJob) -> Result<Option<AgentRef>, String>;

    /// Run `job` to its end. When `cancel` fires, stop the agent and
    /// return; the engine also stops waiting at the node's timeout and
    /// then cancels `cancel` itself.
    async fn run(
        &self,
        job: &NodeJob,
        agent: Option<&AgentRef>,
        cancel: CancellationToken,
    ) -> NodeOutcome;
}

/// Where a run's events go.
#[async_trait::async_trait]
pub trait RunSink: Send + Sync {
    /// Record the run's events past the first `stored` (all of them so
    /// far are `events`) and return the log they fold to.
    ///
    /// # Errors
    /// Why they could not be recorded; the run stops.
    async fn record(&self, events: &[RunEvent], stored: usize) -> Result<RunLog, String>;
}
