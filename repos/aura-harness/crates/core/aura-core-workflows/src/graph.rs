//! A workflow and its graph.

use crate::ids::{EdgeId, NodeId, WorkflowId, WorkflowVersion};
use crate::ignition::Ignition;
use crate::node::AgentNode;
use serde::{Deserialize, Serialize};

/// A workflow: its graph, at a version, and whether its ignition fires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub id: WorkflowId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: WorkflowVersion,
    /// New workflows start disabled: enabling is the opt-in to runs no
    /// one starts by hand.
    #[serde(default)]
    pub enabled: bool,
    pub graph: Graph,
    /// The project its agents work in; `None` for the launch directory's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Nodes and the edges between them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
}

impl Graph {
    /// The node `id`, if there is one.
    #[must_use]
    pub fn node(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.iter().find(|node| &node.id == id)
    }
}

/// One node of a graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    #[serde(default)]
    pub label: String,
    /// Where the canvas draws it, in canvas cells; never affects a run.
    #[serde(default)]
    pub position: Position,
    pub kind: NodeKind,
}

/// Where a node sits on the canvas: its top-left corner, in canvas
/// cells (a node card is 24 cells by 5). The desktop drags between cells
/// and snaps to whole ones on drop, so saved positions are whole and not
/// negative; the type allows fractions so a drag in flight can be held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum NodeKind {
    /// What starts a run; exactly one per workflow.
    Ignition(Ignition),
    /// An instance of a permanent agent doing a step.
    Agent(AgentNode),
}

/// A directed edge: `to` runs after `from`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
}
