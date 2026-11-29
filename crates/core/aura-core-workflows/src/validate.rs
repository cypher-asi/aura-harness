//! Checking a graph before it runs: every problem at once, each naming
//! the node or edge it is about, so the canvas can mark them all.
//!
//! The roster of permanent agents and cron's full grammar are the app's
//! to check; here a definition must be non-empty and a cron five fields.

use crate::graph::{Graph, NodeKind};
use crate::ids::{EdgeId, NodeId};
use crate::ignition::Ignition;
use crate::node::{AgentNode, MAX_ATTEMPTS, MAX_TIMEOUT_MS};
use crate::template::Slot;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A problem with a graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case", tag = "problem")]
pub enum GraphError {
    #[error("the workflow has no ignition")]
    NoIgnition,
    #[error("the workflow has more than one ignition")]
    ManyIgnitions { nodes: Vec<NodeId> },
    #[error("the workflow has no agent node")]
    NoAgentNode,
    #[error("two nodes are called {node}")]
    DuplicateNode { node: NodeId },
    #[error("two edges are called {edge}")]
    DuplicateEdgeId { edge: EdgeId },
    #[error("edge {edge} names {missing}, which is no node")]
    DanglingEdge { edge: EdgeId, missing: NodeId },
    #[error("edge {edge} joins a node to itself")]
    SelfLoop { edge: EdgeId },
    #[error("edge {edge} repeats another edge")]
    DuplicateEdge { edge: EdgeId },
    #[error("edge {edge} leads into the ignition")]
    IntoIgnition { edge: EdgeId },
    #[error("the nodes form a loop")]
    Cycle { nodes: Vec<NodeId> },
    #[error("{node} can't be reached from the ignition")]
    Unreachable { node: NodeId },
    #[error("{node} branches; workflows are sequences for now")]
    Branching { node: NodeId },
    #[error("{node} has no permanent agent")]
    NoDefinition { node: NodeId },
    #[error("{node}'s prompt has {{{{{slot}}}}}, which names nothing")]
    UnknownSlot { node: NodeId, slot: String },
    #[error("{node}'s prompt uses the output of {upstream}, which doesn't run before it")]
    NotUpstream { node: NodeId, upstream: NodeId },
    #[error("{node}'s timeout must be between 1 s and 6 h")]
    BadTimeout { node: NodeId },
    #[error("{node} may make 1 to 5 attempts")]
    BadRetry { node: NodeId },
    #[error("{node}'s schedule is not a five-field cron")]
    BadCron { node: NodeId },
    /// A time zone that is not `local`, `UTC` or an IANA name.
    #[error(
        "{node}'s time zone {zone:?} is unknown: use an IANA name such as Europe/Paris, or UTC"
    )]
    BadTimezone { node: NodeId, zone: String },
    #[error("{node}'s webhook has no id")]
    NoHookId { node: NodeId },
}

/// A graph that passed [`Graph::validate`], and the order its nodes run
/// in: the ignition first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidGraph {
    pub order: Vec<NodeId>,
}

impl Graph {
    /// Check the graph: exactly one ignition with nothing into it, an
    /// agent node, edges between existing nodes and no loops, every node
    /// reached from the ignition, a sequence (v1), and every node's
    /// settings in range.
    ///
    /// # Errors
    /// Every problem found.
    pub fn validate(&self) -> Result<ValidGraph, Vec<GraphError>> {
        let mut problems = self.node_problems();
        let edges = self.edge_problems(&mut problems);
        let order = match order(self, &edges) {
            Ok(order) => order,
            Err(cycle) => {
                problems.push(GraphError::Cycle { nodes: cycle });
                Vec::new()
            }
        };
        if !order.is_empty() {
            self.reach_problems(&edges, &mut problems);
            self.slot_problems(&order, &mut problems);
        }
        if problems.is_empty() {
            Ok(ValidGraph { order })
        } else {
            Err(problems)
        }
    }

    /// Problems of the nodes on their own: ids, ignitions, settings.
    fn node_problems(&self) -> Vec<GraphError> {
        let mut problems = Vec::new();
        let mut seen = BTreeSet::new();
        for node in &self.nodes {
            if !seen.insert(&node.id) {
                problems.push(GraphError::DuplicateNode {
                    node: node.id.clone(),
                });
            }
            match &node.kind {
                NodeKind::Ignition(ignition) => {
                    ignition_problems(&node.id, ignition, &mut problems);
                }
                NodeKind::Agent(agent) => agent_problems(&node.id, agent, &mut problems),
            }
        }
        let ignitions = self.ignitions();
        match ignitions.len() {
            0 => problems.push(GraphError::NoIgnition),
            1 => {}
            _ => problems.push(GraphError::ManyIgnitions { nodes: ignitions }),
        }
        if !self
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::Agent(_)))
        {
            problems.push(GraphError::NoAgentNode);
        }
        problems
    }

    fn ignitions(&self) -> Vec<NodeId> {
        self.nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Ignition(_)))
            .map(|n| n.id.clone())
            .collect()
    }

    /// Problems of the edges, returning the sound ones as (from, to).
    fn edge_problems(&self, problems: &mut Vec<GraphError>) -> Vec<(NodeId, NodeId)> {
        let ids: BTreeSet<&NodeId> = self.nodes.iter().map(|n| &n.id).collect();
        let ignitions = self.ignitions();
        let mut edge_ids = BTreeSet::new();
        let mut sound: Vec<(NodeId, NodeId)> = Vec::new();
        for edge in &self.edges {
            let id = || edge.id.clone();
            if !edge_ids.insert(&edge.id) {
                problems.push(GraphError::DuplicateEdgeId { edge: id() });
            }
            let missing = [&edge.from, &edge.to]
                .into_iter()
                .find(|n| !ids.contains(n));
            if let Some(missing) = missing {
                problems.push(GraphError::DanglingEdge {
                    edge: id(),
                    missing: missing.clone(),
                });
            } else if edge.from == edge.to {
                problems.push(GraphError::SelfLoop { edge: id() });
            } else if ignitions.contains(&edge.to) {
                problems.push(GraphError::IntoIgnition { edge: id() });
            } else if sound.contains(&(edge.from.clone(), edge.to.clone())) {
                problems.push(GraphError::DuplicateEdge { edge: id() });
            } else {
                sound.push((edge.from.clone(), edge.to.clone()));
            }
        }
        branching(&sound, problems);
        sound
    }

    /// Nodes the ignition doesn't reach.
    fn reach_problems(&self, edges: &[(NodeId, NodeId)], problems: &mut Vec<GraphError>) {
        let Some(start) = self.ignitions().into_iter().next() else {
            return;
        };
        let mut reached = BTreeSet::from([start]);
        let mut frontier: Vec<NodeId> = reached.iter().cloned().collect();
        while let Some(at) = frontier.pop() {
            for (_, to) in edges.iter().filter(|(from, _)| *from == at) {
                if reached.insert(to.clone()) {
                    frontier.push(to.clone());
                }
            }
        }
        for node in self.nodes.iter().filter(|n| !reached.contains(&n.id)) {
            problems.push(GraphError::Unreachable {
                node: node.id.clone(),
            });
        }
    }

    /// Template slots that name nothing, or a node that doesn't run before.
    fn slot_problems(&self, order: &[NodeId], problems: &mut Vec<GraphError>) {
        for (at, id) in order.iter().enumerate() {
            let Some(NodeKind::Agent(agent)) = self.node(id).map(|n| &n.kind) else {
                continue;
            };
            match agent.instructions.slots() {
                Err(slot) => problems.push(GraphError::UnknownSlot {
                    node: id.clone(),
                    slot,
                }),
                Ok(slots) => {
                    for slot in slots {
                        if let Slot::NodeOutput(upstream) = slot {
                            if !order[..at].contains(&upstream) {
                                problems.push(GraphError::NotUpstream {
                                    node: id.clone(),
                                    upstream,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

fn ignition_problems(node: &NodeId, ignition: &Ignition, problems: &mut Vec<GraphError>) {
    match ignition {
        Ignition::Schedule { cron, timezone, .. } => {
            if !is_cron(cron) {
                problems.push(GraphError::BadCron { node: node.clone() });
            }
            if let Some(zone) = timezone.as_deref().filter(|zone| !is_timezone(zone)) {
                problems.push(GraphError::BadTimezone {
                    node: node.clone(),
                    zone: zone.to_string(),
                });
            }
        }
        Ignition::Webhook { hook_id } if hook_id.trim().is_empty() => {
            problems.push(GraphError::NoHookId { node: node.clone() });
        }
        _ => {}
    }
}

/// Whether `cron` is a five-field cron the scheduler can read.
fn is_cron(cron: &str) -> bool {
    use std::str::FromStr;
    cron.split_whitespace().count() == 5
        && cron::Schedule::from_str(&format!("0 {}", cron.trim())).is_ok()
}

/// Whether `zone` names a time zone a schedule can run in: the system's
/// (`local`, or blank), `UTC`, or an IANA name.
#[must_use]
pub fn is_timezone(zone: &str) -> bool {
    let zone = zone.trim();
    zone.is_empty()
        || zone == "local"
        || zone.eq_ignore_ascii_case("utc")
        || zone.parse::<chrono_tz::Tz>().is_ok()
}

fn agent_problems(node: &NodeId, agent: &AgentNode, problems: &mut Vec<GraphError>) {
    if agent.definition.trim().is_empty() {
        problems.push(GraphError::NoDefinition { node: node.clone() });
    }
    if !(1000..=MAX_TIMEOUT_MS).contains(&agent.timeout_ms) {
        problems.push(GraphError::BadTimeout { node: node.clone() });
    }
    if !(1..=MAX_ATTEMPTS).contains(&agent.retry.max_attempts) {
        problems.push(GraphError::BadRetry { node: node.clone() });
    }
}

/// Nodes with more than one edge out or in: v1 runs sequences only.
fn branching(edges: &[(NodeId, NodeId)], problems: &mut Vec<GraphError>) {
    let mut outs: BTreeMap<&NodeId, usize> = BTreeMap::new();
    let mut ins: BTreeMap<&NodeId, usize> = BTreeMap::new();
    for (from, to) in edges {
        *outs.entry(from).or_default() += 1;
        *ins.entry(to).or_default() += 1;
    }
    let many: BTreeSet<&NodeId> = outs
        .into_iter()
        .chain(ins)
        .filter(|(_, count)| *count > 1)
        .map(|(node, _)| node)
        .collect();
    for node in many {
        problems.push(GraphError::Branching { node: node.clone() });
    }
}

/// The nodes in an order where every edge goes forward, the graph's
/// node order breaking ties; `Err` with the nodes left in a loop.
fn order(graph: &Graph, edges: &[(NodeId, NodeId)]) -> Result<Vec<NodeId>, Vec<NodeId>> {
    let mut waiting: BTreeMap<&NodeId, usize> = graph.nodes.iter().map(|n| (&n.id, 0)).collect();
    for (_, to) in edges {
        if let Some(count) = waiting.get_mut(to) {
            *count += 1;
        }
    }
    let mut out = Vec::with_capacity(graph.nodes.len());
    let mut ready: Vec<&NodeId> = graph
        .nodes
        .iter()
        .map(|n| &n.id)
        .filter(|id| waiting.get(id) == Some(&0))
        .collect();
    while let Some(at) = (!ready.is_empty()).then(|| ready.remove(0)) {
        out.push(at.clone());
        for (_, to) in edges.iter().filter(|(from, _)| from == at) {
            if let Some(count) = waiting.get_mut(to) {
                *count -= 1;
                if *count == 0 {
                    ready.push(to);
                }
            }
        }
    }
    if out.len() == waiting.len() {
        Ok(out)
    } else {
        Err(waiting
            .into_iter()
            .filter(|(id, _)| !out.contains(id))
            .map(|(id, _)| id.clone())
            .collect())
    }
}

#[cfg(test)]
#[path = "validate_tests.rs"]
mod tests;
