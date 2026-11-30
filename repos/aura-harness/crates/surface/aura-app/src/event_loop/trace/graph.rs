//! Live run graphs: their recorders, their terminal views and how changed
//! nodes reach the TRACE tab and the graph view.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use aura_agent_trace::graph::{GraphNode, NodeStatus};
use aura_agent_trace::{RunGraph, RunMeta, RunRecorder, RunSource};
use aura_core_types::trace::StepAction;
use aura_core_types::AgentId;
use aura_ui::events::{TraceNode, TraceNodeStatus};
use aura_ui::UiCommand;
use serde_json::Value;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, error::TrySendError};

use super::super::LoopState;
use super::lock;

pub(crate) fn status(s: NodeStatus) -> TraceNodeStatus {
    match s {
        NodeStatus::Pending => TraceNodeStatus::Pending,
        NodeStatus::Ok => TraceNodeStatus::Ok,
        NodeStatus::Warn => TraceNodeStatus::Warn,
        NodeStatus::Error => TraceNodeStatus::Error,
    }
}

pub(crate) fn enum_name<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

pub(crate) fn meta_value(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Terminal view of one graph node.
pub(crate) fn view(graph: &RunGraph, node: &GraphNode) -> TraceNode {
    TraceNode {
        id: node.id.clone(),
        kind: enum_name(&node.kind),
        parent: node.parent.clone(),
        label: node.label.clone(),
        detail: node.detail.clone(),
        status: status(node.status),
        seq: node.seq,
        meta: node
            .meta
            .iter()
            .map(|(k, v)| (k.clone(), meta_value(v)))
            .collect(),
        links: graph
            .links(&node.id)
            .into_iter()
            .filter(|e| e.from == node.id)
            .map(|e| (enum_name(&e.kind), e.to.clone()))
            .collect(),
    }
}

pub(crate) fn full_view(graph: &RunGraph) -> Vec<TraceNode> {
    graph.nodes.iter().map(|n| view(graph, n)).collect()
}

/// Recorder for `session`'s conversation, started on first use. `None`
/// when tracing is off or the bundle can't be created.
pub(crate) fn recorder(
    state: &LoopState<'_>,
    session: &super::super::agents::AgentSession,
    model: &str,
) -> Option<Arc<RunRecorder>> {
    let mut meta = RunMeta::new(model, RunSource::Tui);
    meta.workspace = session.kernel.agent_workspace().display().to_string();
    meta.mode = session.definition.clone().unwrap_or_default();
    state.hub.traces.start(session.agent_id(), meta)
}

/// Keep `graph` in step with the recorder and stream changed nodes
/// through `upsert`, the run's sender.
pub(crate) fn subscribe_graph(
    recorder: &RunRecorder,
    graph: Arc<Mutex<RunGraph>>,
    upsert: GraphSender,
) {
    let on_step = Arc::clone(&upsert);
    let step_graph = Arc::clone(&graph);
    recorder.subscribe(move |step| {
        let mut g = lock(&step_graph);
        let before = g.nodes.len();
        g.apply(step);
        let ids: Vec<String> = g
            .changed_since(before, step.seq)
            .into_iter()
            .map(|n| n.id.clone())
            .collect();
        on_step(&g, &ids);
    });
    recorder.subscribe_records(move |row| {
        let mut g = lock(&graph);
        if let Some(id) = g.apply_record(row) {
            upsert(&g, &[id]);
        }
    });
}

/// Link `child`'s run to the call that spawned it in the parent's live
/// `graph`, once its first prompt has given it a title, sending the call
/// through `upsert`, the parent run's sender.
pub(crate) fn link_to_parent(
    child: &Arc<RunRecorder>,
    graph: Arc<Mutex<RunGraph>>,
    upsert: GraphSender,
) {
    let child_rec = Arc::downgrade(child);
    let linked = AtomicBool::new(false);
    child.subscribe(move |step| {
        if !matches!(step.action, StepAction::UserPrompt { .. }) || linked.swap(true, Relaxed) {
            return;
        }
        let Some(child) = child_rec.upgrade() else {
            return;
        };
        let mut g = lock(&graph);
        let ids = g.link_child_runs(&[child.meta()]);
        upsert(&g, &ids);
    });
}

/// Sends the nodes of run `run_id`'s graph with the given ids to
/// `agent`'s TRACE tab and to the graph view, which ignores them unless
/// it shows this run.
pub(crate) type GraphSender = Arc<dyn Fn(&RunGraph, &[String]) + Send + Sync>;

pub(crate) fn graph_sender(
    run_id: String,
    agent: AgentId,
    commands: mpsc::Sender<UiCommand>,
) -> GraphSender {
    let upserts = Arc::new(Upserts {
        agent_id: agent.to_hex(),
        run_id,
        commands,
        held: Mutex::default(),
    });
    Arc::new(move |g, ids| {
        upserts.send(ids.iter().filter_map(|id| g.node(id)).map(|n| view(g, n)));
    })
}

/// A run's changed nodes on their way to the UI. A node dropped while the
/// UI's channel is full would show a step running long after it ended,
/// so the nodes wait instead, each in its last state, and go as one
/// upsert once there is room.
struct Upserts {
    agent_id: String,
    run_id: String,
    commands: mpsc::Sender<UiCommand>,
    held: Mutex<Held>,
}

/// Nodes not sent yet.
#[derive(Default)]
struct Held {
    /// In the order they first changed, so a parent comes before its
    /// children and steps keep the order they arrived in
    nodes: Vec<TraceNode>,
    /// Where each node is in `nodes`, by id
    at: HashMap<String, usize>,
    /// A task waits for room in the channel to send them
    waiting: bool,
}

impl Held {
    fn keep(&mut self, nodes: impl IntoIterator<Item = TraceNode>) {
        for node in nodes {
            match self.at.get(&node.id) {
                Some(&index) => {
                    if let Some(kept) = self.nodes.get_mut(index) {
                        *kept = node;
                    }
                }
                None => {
                    self.at.insert(node.id.clone(), self.nodes.len());
                    self.nodes.push(node);
                }
            }
        }
    }

    fn take(&mut self) -> Vec<TraceNode> {
        self.at.clear();
        std::mem::take(&mut self.nodes)
    }
}

impl Upserts {
    /// Send `nodes` with those held, or hold them all while the channel
    /// is full. Room in the channel is reserved first, so nodes are let
    /// go only as they are sent.
    fn send(self: &Arc<Self>, nodes: impl IntoIterator<Item = TraceNode>) {
        let mut held = lock(&self.held);
        held.keep(nodes);
        if held.waiting || held.nodes.is_empty() {
            return;
        }
        match self.commands.try_reserve() {
            Ok(permit) => permit.send(self.upsert(held.take())),
            Err(TrySendError::Full(())) => {
                // Without a runtime here the nodes go with the next change.
                if let Ok(runtime) = Handle::try_current() {
                    held.waiting = true;
                    runtime.spawn(Arc::clone(self).send_when_room());
                }
            }
            Err(TrySendError::Closed(())) => drop(held.take()),
        }
    }

    /// Wait for room in the channel, then send every node held. Nodes
    /// that change meanwhile join them, so none overtakes another.
    async fn send_when_room(self: Arc<Self>) {
        let permit = self.commands.reserve().await;
        let mut held = lock(&self.held);
        held.waiting = false;
        let nodes = held.take();
        if let Ok(permit) = permit {
            if !nodes.is_empty() {
                permit.send(self.upsert(nodes));
            }
        }
    }

    fn upsert(&self, nodes: Vec<TraceNode>) -> UiCommand {
        UiCommand::ForAgent {
            agent_id: self.agent_id.clone(),
            command: Box::new(UiCommand::GraphUpsert {
                run_id: self.run_id.clone(),
                nodes,
            }),
        }
    }
}
