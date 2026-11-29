//! A [`GraphError`] as the UI places it: on a node, an edge or the
//! workflow, next to the setting it is about.

use crate::ids::{EdgeId, NodeId};
use crate::validate::GraphError;
use serde::{Deserialize, Serialize};

/// What a problem is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "id")]
pub enum Target {
    Node(NodeId),
    Edge(EdgeId),
    Workflow,
}

/// A problem with a graph, placed for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphProblem {
    pub target: Target,
    /// The setting it is about (`instructions`, `timeout_ms`, `cron`, ...)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub message: String,
    /// The problem itself, for code that acts on it
    pub error: GraphError,
}

impl From<GraphError> for GraphProblem {
    fn from(error: GraphError) -> Self {
        let (target, field) = place(&error);
        Self {
            target,
            field: field.map(str::to_string),
            message: error.to_string(),
            error,
        }
    }
}

/// Where `error` goes, and the setting it is about.
fn place(error: &GraphError) -> (Target, Option<&'static str>) {
    use GraphError as E;
    let node = |id: &NodeId| Target::Node(id.clone());
    match error {
        E::NoIgnition | E::NoAgentNode | E::Cycle { .. } => (Target::Workflow, None),
        E::ManyIgnitions { nodes } => (nodes.last().map_or(Target::Workflow, node), None),
        E::DuplicateNode { node: id } | E::Unreachable { node: id } | E::Branching { node: id } => {
            (node(id), None)
        }
        E::DuplicateEdgeId { edge }
        | E::DanglingEdge { edge, .. }
        | E::SelfLoop { edge }
        | E::DuplicateEdge { edge }
        | E::IntoIgnition { edge } => (Target::Edge(edge.clone()), None),
        E::NoDefinition { node: id } => (node(id), Some("definition")),
        E::UnknownSlot { node: id, .. } | E::NotUpstream { node: id, .. } => {
            (node(id), Some("instructions"))
        }
        E::BadTimeout { node: id } => (node(id), Some("timeout_ms")),
        E::BadRetry { node: id } => (node(id), Some("retry")),
        E::BadCron { node: id } => (node(id), Some("cron")),
        E::BadTimezone { node: id, .. } => (node(id), Some("timezone")),
        E::NoHookId { node: id } => (node(id), Some("hook_id")),
    }
}
