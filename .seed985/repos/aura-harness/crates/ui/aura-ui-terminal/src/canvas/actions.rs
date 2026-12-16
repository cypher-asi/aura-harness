//! What a right click on the canvas offers, as edits of the graph: add an
//! agent node where the click was, and duplicate, disconnect or remove a
//! node, or remove an edge. Each goes through [`Editor::edit`], so it
//! waits in [`Editor::take_edits`] for the core like any gesture's edit.
//!
//! The menu that offers them keeps node ids, not indexes, so these take
//! ids too.

use super::editor::{Editor, Selected};
use super::graph::{AgentStep, Edge, Edit, EditError, Graph, Node, NodeKind};
use super::view::NODE_H;

impl Graph {
    /// An id for a new node no node has: `base` as it is (`reviewer`),
    /// then `reviewer-2`, `reviewer-3`, … . A `/` or control character,
    /// which the core's ids can't hold, becomes `-`; an empty `base` is
    /// `node`.
    #[must_use]
    pub fn fresh_id(&self, base: &str) -> String {
        let clean: String = base
            .trim()
            .chars()
            .map(|c| if c == '/' || c.is_control() { '-' } else { c })
            .collect();
        let base = if clean.is_empty() { "node" } else { &clean };
        let taken = |id: &str| self.index_of(id).is_some();
        if !taken(base) {
            return base.to_string();
        }
        (2_u32..)
            .map(|n| format!("{base}-{n}"))
            .find(|id| !taken(id))
            .unwrap_or_default()
    }

    /// The edges into or out of node `id`.
    #[must_use]
    pub fn edges_of(&self, id: &str) -> Vec<Edge> {
        self.edges
            .iter()
            .filter(|edge| edge.from == id || edge.to == id)
            .cloned()
            .collect()
    }
}

impl Editor {
    /// Add an agent node of permanent agent `definition`, its top-left
    /// corner at canvas cell `at`, and select it. Returns its id.
    ///
    /// # Errors
    ///
    /// Never in practice: its id is fresh and it is no ignition.
    pub fn add_agent_at(&mut self, definition: &str, at: (u16, u16)) -> Result<String, EditError> {
        let id = self.graph().fresh_id(definition);
        self.add_node(Node {
            id: id.clone(),
            kind: NodeKind::Agent(AgentStep {
                definition: definition.to_string(),
                ..AgentStep::default()
            }),
            at,
        })?;
        Ok(id)
    }

    /// Copy agent node `id`, below and a little right of it, with a fresh
    /// id, and select the copy. Its edges are not copied. Returns the
    /// copy's id.
    ///
    /// # Errors
    ///
    /// When there is no such node, or it is the ignition.
    pub fn duplicate(&mut self, id: &str) -> Result<String, EditError> {
        let node = self.graph().node(id).ok_or(EditError::NotFound)?;
        let NodeKind::Agent(step) = &node.kind else {
            return Err(EditError::Ignition);
        };
        let copy = Node {
            id: self.graph().fresh_id(&step.definition),
            kind: node.kind.clone(),
            at: (
                node.at.0.saturating_add(2),
                node.at.1.saturating_add(NODE_H + 1),
            ),
        };
        let made = copy.id.clone();
        self.add_node(copy)?;
        Ok(made)
    }

    /// Remove every edge into or out of node `id`. Returns how many.
    ///
    /// # Errors
    ///
    /// When it has none.
    pub fn disconnect_node(&mut self, id: &str) -> Result<usize, EditError> {
        let edges = self.graph().edges_of(id);
        if edges.is_empty() {
            return Err(EditError::NotFound);
        }
        for edge in &edges {
            self.edit(Edit::Disconnect(edge.clone()))?;
        }
        if matches!(self.selected(), Some(Selected::Edge(_))) {
            self.forget_indexes();
        }
        Ok(edges.len())
    }

    /// Remove node `id` and its edges.
    ///
    /// # Errors
    ///
    /// When there is no such node, or it is the ignition.
    pub fn remove_node(&mut self, id: &str) -> Result<(), EditError> {
        self.edit(Edit::RemoveNode(id.to_string()))?;
        self.forget_indexes();
        Ok(())
    }

    /// Remove `edge`.
    ///
    /// # Errors
    ///
    /// When the graph has no such edge.
    pub fn remove_edge(&mut self, edge: &Edge) -> Result<(), EditError> {
        self.edit(Edit::Disconnect(edge.clone()))?;
        self.forget_indexes();
        Ok(())
    }
}
