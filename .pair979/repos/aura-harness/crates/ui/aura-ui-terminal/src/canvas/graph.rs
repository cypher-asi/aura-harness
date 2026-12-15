//! A workflow's graph as the canvas edits it: its nodes, the edges between
//! them, and the rules an edit must keep.
//!
//! This is the editor's own model. The workflows core keeps the workflow;
//! an adapter fills a [`Graph`] from it and turns each [`Edit`] back into
//! a call of its API, which validates and saves it.
//!
//! # Invariants
//!
//! - A graph has exactly one [`NodeKind::Ignition`], and it can't be
//!   removed.
//! - Edges are directed. An edge into the ignition, a self-edge, a second
//!   edge between the same two nodes and an edge that closes a cycle are
//!   all refused.
//! - Removing a node removes its edges.

/// What starts a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    /// On a cron schedule
    Schedule { cron: String },
    /// When a webhook at `path` is called
    Webhook { path: String },
    /// On each event of a stream
    Event { stream: String },
    /// Only when started by hand
    Manual,
}

impl Trigger {
    /// The trigger's kind, as its node names it.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Schedule { .. } => "schedule",
            Self::Webhook { .. } => "webhook",
            Self::Event { .. } => "event",
            Self::Manual => "manual",
        }
    }

    /// Its setting: the schedule, the path or the stream.
    #[must_use]
    pub fn setting(&self) -> &str {
        match self {
            Self::Schedule { cron } => cron,
            Self::Webhook { path } => path,
            Self::Event { stream } => stream,
            Self::Manual => "run now",
        }
    }
}

/// Where an agent node runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// On a cloud machine of its own
    #[default]
    Cloud,
    /// On this computer
    Local,
}

/// An agent node's settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentStep {
    /// The permanent agent it is an instance of (`rust-engineer`)
    pub definition: String,
    pub placement: Placement,
    /// What it is asked to do
    pub prompt: String,
    /// What it is given: the outputs of the nodes before it, by default
    pub inputs: String,
    pub model: Option<String>,
    pub timeout_s: Option<u32>,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    /// What starts the workflow
    Ignition(Trigger),
    /// An instance of a permanent agent
    Agent(AgentStep),
}

/// A node, at canvas cell `at`, its top-left corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub at: (u16, u16),
}

impl Node {
    /// Whether it is the ignition.
    #[must_use]
    pub const fn is_ignition(&self) -> bool {
        matches!(self.kind, NodeKind::Ignition(_))
    }
}

/// A directed edge from node `from` to node `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
}

/// Why an edit was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// A node or edge it names is not in the graph
    NotFound,
    /// The ignition can't be removed, and a graph has only one
    Ignition,
    /// An edge from a node to itself
    SelfEdge,
    /// The node or the edge is there already
    Duplicate,
    /// Nothing leads into the ignition
    IntoIgnition,
    /// The edge would close a loop
    Cycle,
}

/// An edit the canvas made, for the core to validate and save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    AddNode(Node),
    RemoveNode(String),
    MoveNode {
        id: String,
        at: (u16, u16),
    },
    Connect(Edge),
    Disconnect(Edge),
    /// Node `id`'s settings become `kind`'s, from its panel: an agent stays
    /// an agent and the ignition the ignition
    SetNode {
        id: String,
        kind: NodeKind,
    },
}

/// A workflow's nodes and edges.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    /// A graph of only its ignition, near the canvas's top left.
    #[must_use]
    pub fn new(trigger: Trigger) -> Self {
        Self {
            nodes: vec![Node {
                id: "ignition".to_string(),
                kind: NodeKind::Ignition(trigger),
                at: (2, 2),
            }],
            edges: Vec::new(),
        }
    }

    /// Node `id`'s index.
    #[must_use]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    /// Node `id`.
    #[must_use]
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// Apply `edit`, or say why it can't be.
    ///
    /// # Errors
    ///
    /// When the edit would break one of the graph's invariants.
    pub fn apply(&mut self, edit: &Edit) -> Result<(), EditError> {
        match edit {
            Edit::AddNode(node) => self.add(node.clone()),
            Edit::RemoveNode(id) => self.remove(id),
            Edit::MoveNode { id, at } => {
                let index = self.index_of(id).ok_or(EditError::NotFound)?;
                self.nodes[index].at = *at;
                Ok(())
            }
            Edit::Connect(edge) => {
                self.check_edge(edge)?;
                self.edges.push(edge.clone());
                Ok(())
            }
            Edit::SetNode { id, kind } => {
                let index = self.index_of(id).ok_or(EditError::NotFound)?;
                let node = &mut self.nodes[index];
                if node.is_ignition() != matches!(kind, NodeKind::Ignition(_)) {
                    return Err(EditError::Ignition);
                }
                node.kind = kind.clone();
                Ok(())
            }
            Edit::Disconnect(edge) => {
                let before = self.edges.len();
                self.edges.retain(|e| e != edge);
                if self.edges.len() < before {
                    Ok(())
                } else {
                    Err(EditError::NotFound)
                }
            }
        }
    }

    fn add(&mut self, node: Node) -> Result<(), EditError> {
        if node.is_ignition() && self.nodes.iter().any(Node::is_ignition) {
            return Err(EditError::Ignition);
        }
        if self.index_of(&node.id).is_some() {
            return Err(EditError::Duplicate);
        }
        self.nodes.push(node);
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), EditError> {
        let index = self.index_of(id).ok_or(EditError::NotFound)?;
        if self.nodes[index].is_ignition() {
            return Err(EditError::Ignition);
        }
        self.nodes.remove(index);
        self.edges.retain(|edge| edge.from != id && edge.to != id);
        Ok(())
    }

    /// Whether `edge` may be added.
    ///
    /// # Errors
    ///
    /// When it names a node not in the graph, joins a node to itself,
    /// repeats an edge, leads into the ignition or closes a loop.
    pub fn check_edge(&self, edge: &Edge) -> Result<(), EditError> {
        let to = self.node(&edge.to).ok_or(EditError::NotFound)?;
        self.node(&edge.from).ok_or(EditError::NotFound)?;
        if edge.from == edge.to {
            return Err(EditError::SelfEdge);
        }
        if to.is_ignition() {
            return Err(EditError::IntoIgnition);
        }
        if self.edges.contains(edge) {
            return Err(EditError::Duplicate);
        }
        if self.reaches(&edge.to, &edge.from) {
            return Err(EditError::Cycle);
        }
        Ok(())
    }

    /// Whether a path of edges leads from `from` to `to`.
    fn reaches(&self, from: &str, to: &str) -> bool {
        let mut stack = vec![from];
        let mut seen = std::collections::HashSet::new();
        while let Some(at) = stack.pop() {
            if at == to {
                return true;
            }
            if seen.insert(at) {
                let next = self.edges.iter().filter(|e| e.from == at);
                stack.extend(next.map(|e| e.to.as_str()));
            }
        }
        false
    }

    /// The nodes in run order: each after every node with an edge into it,
    /// ties by where they sit, left to right.
    #[must_use]
    pub fn run_order(&self) -> Vec<usize> {
        let mut placed: Vec<usize> = Vec::with_capacity(self.nodes.len());
        let mut left: Vec<usize> = (0..self.nodes.len()).collect();
        left.sort_by_key(|&i| self.nodes[i].at);
        while !left.is_empty() {
            let ready = left.iter().position(|&i| {
                let id = &self.nodes[i].id;
                self.edges
                    .iter()
                    .filter(|e| &e.to == id)
                    .all(|e| placed.iter().any(|&p| self.nodes[p].id == e.from))
            });
            // A loop can't be built here, but a graph from outside might
            // hold one: its nodes come in place order.
            placed.push(left.remove(ready.unwrap_or(0)));
        }
        placed
    }
}
