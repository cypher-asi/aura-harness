//! The workflows core's types (`aura_core_workflows`) as the canvas holds
//! them, and back.
//!
//! The canvas keeps only what it draws and edits. Going back, a node the
//! core already had keeps everything the canvas doesn't hold (its label,
//! its retry, its catch-up policy, the ignition's filter) and takes its
//! new position; a node the canvas added is built from what it holds. An
//! edge the core already had keeps its id; a new one gets one no other
//! edge has.
//!
//! # Units
//!
//! A core [`Position`] is in canvas cells, from the node's top-left
//! corner, the same on the terminal and the desktop window.

use super::graph::{AgentStep, Edge, Graph, Node, NodeKind, Placement, Trigger};
use super::run::{Run, RunStatus, RunStep};
use aura_core_workflows as core;
use aura_core_workflows::{
    AgentNode, EdgeId, IdError, Ignition, NodeId, Position, RunSummary, StepStatus, Template,
};

/// The canvas's graph of the core's `graph`.
#[must_use]
pub fn graph_of(graph: &core::Graph) -> Graph {
    let mut nodes = graph.nodes.iter().map(node_of);
    let mut out = Graph {
        nodes: Vec::with_capacity(graph.nodes.len()),
        edges: Vec::new(),
    };
    out.nodes.extend(&mut nodes);
    out.edges = graph
        .edges
        .iter()
        .map(|edge| Edge {
            from: edge.from.as_str().to_string(),
            to: edge.to.as_str().to_string(),
        })
        .collect();
    out
}

fn node_of(node: &core::Node) -> Node {
    let kind = match &node.kind {
        core::NodeKind::Ignition(ignition) => NodeKind::Ignition(trigger_of(ignition)),
        core::NodeKind::Agent(agent) => NodeKind::Agent(AgentStep {
            definition: agent.definition.clone(),
            placement: match agent.placement {
                core::Placement::Cloud => Placement::Cloud,
                core::Placement::Local => Placement::Local,
            },
            prompt: agent.instructions.0.clone(),
            inputs: String::new(),
            model: agent.model.clone(),
            timeout_s: u32::try_from(agent.timeout_ms / 1000).ok(),
        }),
    };
    Node {
        id: node.id.as_str().to_string(),
        kind,
        at: (cell(node.position.x), cell(node.position.y)),
    }
}

fn trigger_of(ignition: &Ignition) -> Trigger {
    match ignition {
        Ignition::Schedule { cron, .. } => Trigger::Schedule { cron: cron.clone() },
        Ignition::Webhook { hook_id } => Trigger::Webhook {
            path: hook_id.clone(),
        },
        Ignition::AppEvent { event, .. } => Trigger::Event {
            stream: serde_json::to_value(event)
                .ok()
                .and_then(|value| value.as_str().map(str::to_string))
                .unwrap_or_default(),
        },
        Ignition::Manual => Trigger::Manual,
    }
}

/// A core position as a canvas cell: rounded, never below 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn cell(value: f32) -> u16 {
    value.round().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// The core's graph of the canvas's `graph`, `base` the core graph it was
/// opened from.
///
/// # Errors
///
/// When a node the canvas added has an id the core refuses.
pub fn core_graph(graph: &Graph, base: &core::Graph) -> Result<core::Graph, IdError> {
    let nodes = graph
        .nodes
        .iter()
        .map(|node| core_node(node, base))
        .collect::<Result<Vec<_>, _>>()?;
    let mut taken: Vec<String> = base
        .edges
        .iter()
        .map(|e| e.id.as_str().to_string())
        .collect();
    let mut edges = Vec::with_capacity(graph.edges.len());
    for edge in &graph.edges {
        let kept = base
            .edges
            .iter()
            .find(|e| e.from.as_str() == edge.from && e.to.as_str() == edge.to);
        let id = match kept {
            Some(kept) => kept.id.clone(),
            None => {
                let id = fresh_edge_id(&taken);
                taken.push(id.clone());
                EdgeId::new(id)?
            }
        };
        edges.push(core::Edge {
            id,
            from: NodeId::new(edge.from.clone())?,
            to: NodeId::new(edge.to.clone())?,
        });
    }
    Ok(core::Graph { nodes, edges })
}

fn core_node(node: &Node, base: &core::Graph) -> Result<core::Node, IdError> {
    let position = Position {
        x: f32::from(node.at.0),
        y: f32::from(node.at.1),
    };
    if let Some(kept) = base.nodes.iter().find(|n| n.id.as_str() == node.id) {
        return Ok(core::Node {
            position,
            kind: settled_kind(&kept.kind, &node.kind),
            ..kept.clone()
        });
    }
    let kind = match &node.kind {
        NodeKind::Ignition(trigger) => core::NodeKind::Ignition(ignition_of(trigger)),
        NodeKind::Agent(step) => core::NodeKind::Agent(AgentNode {
            definition: step.definition.clone(),
            instructions: Template(step.prompt.clone()),
            placement: match step.placement {
                Placement::Cloud => core::Placement::Cloud,
                Placement::Local => core::Placement::Local,
            },
            model: step.model.clone(),
            timeout_ms: step
                .timeout_s
                .map_or(core::DEFAULT_TIMEOUT_MS, |s| u64::from(s) * 1000),
            retry: core::Retry::default(),
        }),
    };
    let label = match &node.kind {
        NodeKind::Agent(step) => step.definition.clone(),
        NodeKind::Ignition(trigger) => trigger.label().to_string(),
    };
    Ok(core::Node {
        id: NodeId::new(node.id.clone())?,
        label,
        position,
        kind,
    })
}

/// `kept`, the core's node, with the settings the canvas's `edited` node
/// changed from what `kept` shows on the canvas: an agent's definition,
/// instructions, placement, model and timeout, and a schedule's cron.
/// What the canvas does not show (retries, a schedule's time zone, a
/// webhook's id) stays as stored, and so does what the canvas shows
/// unchanged, so a round trip loses nothing.
fn settled_kind(kept: &core::NodeKind, edited: &NodeKind) -> core::NodeKind {
    let mut kind = kept.clone();
    match (&mut kind, edited) {
        (core::NodeKind::Agent(agent), NodeKind::Agent(step)) => {
            agent.definition.clone_from(&step.definition);
            agent.instructions = Template(step.prompt.clone());
            agent.placement = match step.placement {
                Placement::Cloud => core::Placement::Cloud,
                Placement::Local => core::Placement::Local,
            };
            agent.model.clone_from(&step.model);
            let shown = u32::try_from(agent.timeout_ms / 1000).ok();
            if let Some(seconds) = step.timeout_s.filter(|&s| Some(s) != shown) {
                agent.timeout_ms = u64::from(seconds) * 1000;
            }
        }
        (
            core::NodeKind::Ignition(Ignition::Schedule { cron, .. }),
            NodeKind::Ignition(Trigger::Schedule { cron: edited }),
        ) => cron.clone_from(edited),
        _ => {}
    }
    kind
}

fn ignition_of(trigger: &Trigger) -> Ignition {
    match trigger {
        Trigger::Schedule { cron } => Ignition::Schedule {
            cron: cron.clone(),
            timezone: None,
            catch_up: core::CatchUp::default(),
        },
        Trigger::Webhook { path } => Ignition::Webhook {
            hook_id: path.clone(),
        },
        Trigger::Event { .. } | Trigger::Manual => Ignition::Manual,
    }
}

/// `e1`, `e2`, … : the first not among `taken`.
fn fresh_edge_id(taken: &[String]) -> String {
    (1..)
        .map(|n| format!("e{n}"))
        .find(|id| !taken.contains(id))
        .unwrap_or_default()
}

/// The canvas's run of the core's `summary`, with no steps yet.
#[must_use]
pub fn run_of(summary: &RunSummary) -> Run {
    let status = match summary.status {
        core::RunStatus::Running => RunStatus::Running,
        core::RunStatus::Succeeded => RunStatus::Ok,
        core::RunStatus::Failed => RunStatus::Failed,
        core::RunStatus::Cancelled | core::RunStatus::Missed => RunStatus::Cancelled,
    };
    let ignition = match summary.fired_by {
        core::IgnitionFireKind::Schedule => "schedule",
        core::IgnitionFireKind::Webhook => "webhook",
        core::IgnitionFireKind::Event => "event",
        core::IgnitionFireKind::Manual => "run now",
        core::IgnitionFireKind::CatchUp => "catch-up",
    };
    Run {
        id: summary.run_id.as_str().to_string(),
        ignition: ignition.to_string(),
        status,
        started_ms: summary.started_at_ms,
        ended_ms: summary.ended_at_ms,
        steps: Vec::new(),
    }
}

/// The canvas's step of the core's `step`.
#[must_use]
pub fn step_of(step: &core::RunStep) -> RunStep {
    let status = match step.status {
        StepStatus::Pending => RunStatus::Pending,
        StepStatus::Running => RunStatus::Running,
        StepStatus::Succeeded => RunStatus::Ok,
        StepStatus::Failed | StepStatus::TimedOut | StepStatus::Interrupted => RunStatus::Failed,
        StepStatus::Cancelled | StepStatus::Skipped => RunStatus::Cancelled,
    };
    let agent = step.agent.as_ref();
    let outputs = match &step.error {
        Some(error) => format!("error: {error}"),
        None => step.output_summary.clone(),
    };
    RunStep {
        node: step.node.as_str().to_string(),
        agent_code: agent
            .and_then(|a| a.code.clone())
            .unwrap_or_else(|| step.label.clone()),
        agent_id: agent.map(|a| a.id.clone()).unwrap_or_default(),
        status,
        started_ms: step.started_at_ms.unwrap_or(0),
        ended_ms: step.ended_at_ms,
        inputs: step.input_summary.clone(),
        outputs,
    }
}
