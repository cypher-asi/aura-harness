//! The engine against a fake runner and an in-memory sink, on paused time.

use crate::{run_workflow, NodeJob, NodeOutcome, NodeOutput, NodeRunner, RunRequest, RunSink};
use aura_core_workflows::{
    fold, AgentNode, AgentRef, Edge, EdgeId, Graph, Ignition, IgnitionFireKind, Node, NodeId,
    NodeKind, Placement, Position, Retry, RunEvent, RunId, RunLog, RunStatus, StepStatus, Template,
    Workflow, WorkflowId, WorkflowVersion,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// What the fake agent does on each attempt, in turn.
enum Act {
    Answer(&'static str),
    Fail,
    Hang,
}

struct Fake {
    acts: Mutex<VecDeque<Act>>,
    prompts: Mutex<Vec<String>>,
}

impl Fake {
    fn new(acts: impl IntoIterator<Item = Act>) -> Self {
        Self {
            acts: Mutex::new(acts.into_iter().collect()),
            prompts: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait::async_trait]
impl NodeRunner for Fake {
    async fn start(&self, job: &NodeJob) -> Result<Option<AgentRef>, String> {
        Ok(Some(AgentRef {
            id: format!("agent-{}-{}", job.node, job.attempt),
            code: None,
        }))
    }

    async fn run(
        &self,
        job: &NodeJob,
        _: Option<&AgentRef>,
        cancel: CancellationToken,
    ) -> NodeOutcome {
        self.prompts.lock().unwrap().push(job.prompt.clone());
        let act = self.acts.lock().unwrap().pop_front().unwrap_or(Act::Fail);
        let result = match act {
            Act::Answer(text) => Ok(NodeOutput {
                text: text.to_string(),
                tool_calls: 2,
                cost_usd: Some(0.1),
                record_seqs: None,
            }),
            Act::Fail => Err("model down".to_string()),
            Act::Hang => {
                cancel.cancelled().await;
                Err("stopped".to_string())
            }
        };
        NodeOutcome {
            agent: None,
            result,
        }
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<RunEvent>>);

#[async_trait::async_trait]
impl RunSink for Sink {
    async fn record(&self, events: &[RunEvent], stored: usize) -> Result<RunLog, String> {
        let mut kept = self.0.lock().unwrap();
        assert_eq!(kept.len(), stored, "events only add");
        kept.extend_from_slice(&events[stored..]);
        fold(&kept).ok_or_else(|| "no start".to_string())
    }
}

fn id(s: &str) -> NodeId {
    NodeId::new(s).unwrap()
}

fn agent(prompt: &str, retry: u8, timeout_ms: u64) -> NodeKind {
    NodeKind::Agent(AgentNode {
        definition: "rust-engineer".into(),
        instructions: Template(prompt.into()),
        placement: Placement::Local,
        model: None,
        timeout_ms,
        retry: Retry {
            max_attempts: retry,
            backoff_ms: 1000,
        },
    })
}

/// ignition -> write -> review
fn request(write: NodeKind, review: NodeKind) -> RunRequest {
    let node = |n: &str, kind| Node {
        id: id(n),
        label: n.to_uppercase(),
        position: Position::default(),
        kind,
    };
    let edge = |e: &str, a: &str, b: &str| Edge {
        id: EdgeId::new(e).unwrap(),
        from: id(a),
        to: id(b),
    };
    RunRequest {
        workflow: Workflow {
            id: WorkflowId::new("wf").unwrap(),
            name: "Flow".into(),
            description: String::new(),
            version: WorkflowVersion(3),
            enabled: true,
            graph: Graph {
                nodes: vec![
                    node("go", NodeKind::Ignition(Ignition::Manual)),
                    node("write", write),
                    node("review", review),
                ],
                edges: vec![edge("e1", "go", "write"), edge("e2", "write", "review")],
            },
            project_id: None,
            created_at_ms: 0,
            updated_at_ms: 0,
        },
        run_id: RunId::new("r1").unwrap(),
        fired_by: IgnitionFireKind::Manual,
        payload: serde_json::json!({ "topic": "parser" }),
        clock: || 42,
    }
}

fn steps(log: &RunLog) -> Vec<(&str, u8, StepStatus)> {
    log.steps
        .iter()
        .map(|s| (s.node.as_str(), s.attempt, s.status))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn outputs_feed_the_next_node_and_the_run_succeeds() {
    let runner = Fake::new([Act::Answer("draft one"), Act::Answer("looks good")]);
    let sink = Sink::default();
    let req = request(
        agent("Write about {{ignition.topic}}", 1, 60_000),
        agent(
            "Review: {{previous.output}} / {{nodes.write.output}}",
            1,
            60_000,
        ),
    );
    let log = run_workflow(&req, &runner, &sink, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(log.run.status, RunStatus::Succeeded);
    assert_eq!(
        steps(&log),
        [
            ("write", 1, StepStatus::Succeeded),
            ("review", 1, StepStatus::Succeeded)
        ]
    );
    let prompts = runner.prompts.lock().unwrap().clone();
    assert_eq!(
        prompts,
        ["Write about parser", "Review: draft one / draft one"]
    );
    assert_eq!(log.steps[0].agent.as_ref().unwrap().id, "agent-write-1");
    assert_eq!(
        fold(&sink.0.lock().unwrap()).unwrap(),
        log,
        "the sink replays to the same log"
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_node_is_retried_then_fails_the_run_and_skips_the_rest() {
    let runner = Fake::new([Act::Fail, Act::Fail]);
    let sink = Sink::default();
    let req = request(agent("w", 2, 60_000), agent("r", 1, 60_000));
    let log = run_workflow(&req, &runner, &sink, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(log.run.status, RunStatus::Failed);
    assert_eq!(
        steps(&log),
        [
            ("write", 1, StepStatus::Failed),
            ("review", 0, StepStatus::Skipped),
            ("write", 2, StepStatus::Failed)
        ]
    );
    assert_eq!(log.steps[0].error.as_deref(), Some("model down"));
}

#[tokio::test(start_paused = true)]
async fn a_node_that_hangs_times_out() {
    let runner = Fake::new([Act::Hang]);
    let sink = Sink::default();
    let req = request(agent("w", 1, 5 * 60_000), agent("r", 1, 60_000));
    let log = run_workflow(&req, &runner, &sink, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(steps(&log)[0], ("write", 1, StepStatus::TimedOut));
    assert_eq!(log.steps[0].error.as_deref(), Some("Timed out after 5 min"));
    assert_eq!(log.run.status, RunStatus::Failed);
}

#[tokio::test(start_paused = true)]
async fn cancelling_stops_the_running_node_and_ends_the_run_cancelled() {
    let runner = Fake::new([Act::Hang]);
    let sink = Sink::default();
    let req = request(agent("w", 3, 60 * 60_000), agent("r", 1, 60_000));
    let cancel = CancellationToken::new();
    let stopper = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        stopper.cancel();
    });
    let log = run_workflow(&req, &runner, &sink, &cancel).await.unwrap();
    assert_eq!(log.run.status, RunStatus::Cancelled);
    assert_eq!(
        steps(&log),
        [
            ("write", 1, StepStatus::Cancelled),
            ("review", 0, StepStatus::Skipped)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_graph_that_doesnt_validate_records_nothing() {
    let runner = Fake::new([]);
    let sink = Sink::default();
    let mut req = request(agent("w", 1, 60_000), agent("r", 1, 60_000));
    req.workflow.graph.edges.clear();
    let ran = run_workflow(&req, &runner, &sink, &CancellationToken::new()).await;
    assert!(matches!(ran, Err(crate::RunError::Invalid(_))));
    assert!(sink.0.lock().unwrap().is_empty());
}
