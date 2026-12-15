//! Editing a graph on its canvas: what is selected and hovered, dragging a
//! node, drawing an edge from a node's port, panning and zooming. Each edit
//! changes the graph here at once and waits in [`Editor::take_edits`] for
//! the workflows core to save it.
//!
//! The pointer works the same on both front ends, in screen cells: a
//! press on a node selects it and starts a drag, a press on its out-pin
//! starts an edge that only a release on or near another node makes, a
//! press on an edge selects it, and a press on nothing
//! clears the selection and pans. The wheel pans (zooms with Ctrl) and
//! never selects anything; the hover only changes when the pointer moves.
//! A held node follows the pointer, snaps to the others and drags its
//! edges along live (`drag.rs`).
//! The pointer's part is in `pointer.rs`, with the reach `pick.rs` gives
//! it: a press near an in-pin with edges into it picks up the last of
//! them (or the selected one) by its end, to end it on another node. What
//! a right click offers is in `actions.rs`.

mod drag;
mod pointer;

use super::graph::{Edit, EditError, Graph, Node, NodeKind};
use super::index::{Hit, Index};
use super::snap::Guide;
use super::view::View;

/// What is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selected {
    /// Node `index`
    Node(usize),
    /// Edge `index`
    Edge(usize),
}

/// What the pointer is doing with the left button held.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    /// Moving node `index`, held `grip` canvas cells from its corner. Its
    /// corner is drawn at `pos`, fractions and all, and drops on cell
    /// `at`, where the index has it meanwhile; `guides` are the lines it
    /// snapped to. `precise` once the front end gives the pointer in
    /// fractions of a cell ([`Editor::drag_node_to`])
    Move {
        index: usize,
        grip: (f32, f32),
        pos: (f32, f32),
        at: (u16, u16),
        guides: Vec<Guide>,
        precise: bool,
    },
    /// Drawing an edge from node `from`'s out-pin, its loose end at canvas
    /// cell `to`; `target` is the node it would end on if let go, when an
    /// edge to it may be made. `rewires` is the edge picked up by its end,
    /// which this one replaces, or `None` for a new edge
    Connect {
        from: usize,
        to: (u16, u16),
        target: Option<usize>,
        rewires: Option<usize>,
    },
    /// Panning, the pointer last at screen cell `last`
    Pan { last: (u16, u16) },
}

/// A graph on its canvas, being edited.
#[derive(Debug, Clone, Default)]
pub struct Editor {
    graph: Graph,
    index: Index,
    pub view: View,
    selected: Option<Selected>,
    hover: Option<Hit>,
    gesture: Option<Gesture>,
    edits: Vec<Edit>,
    refused: Option<EditError>,
}

impl Editor {
    /// Edit `graph`.
    #[must_use]
    pub fn new(graph: Graph) -> Self {
        let index = Index::new(&graph);
        Self {
            graph,
            index,
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    #[must_use]
    pub const fn index(&self) -> &Index {
        &self.index
    }

    #[must_use]
    pub const fn selected(&self) -> Option<Selected> {
        self.selected
    }

    #[must_use]
    pub const fn hover(&self) -> Option<Hit> {
        self.hover
    }

    #[must_use]
    pub const fn gesture(&self) -> Option<&Gesture> {
        self.gesture.as_ref()
    }

    /// Why the last edit was refused, until the next one is made.
    #[must_use]
    pub const fn refused(&self) -> Option<EditError> {
        self.refused
    }

    /// The selected node, if a node is selected.
    #[must_use]
    pub fn selected_node(&self) -> Option<&Node> {
        match self.selected? {
            Selected::Node(index) => self.graph.nodes.get(index),
            Selected::Edge(_) => None,
        }
    }

    /// The edits made since last asked, oldest first.
    pub fn take_edits(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.edits)
    }

    /// Make `edit`: apply it, keep it for the core, rebuild the index.
    ///
    /// # Errors
    ///
    /// When the graph refuses it; nothing changes then.
    pub fn edit(&mut self, edit: Edit) -> Result<(), EditError> {
        let applied = self.graph.apply(&edit);
        self.refused = applied.err();
        applied?;
        self.index = Index::new(&self.graph);
        self.keep_held_in_index();
        self.edits.push(edit);
        Ok(())
    }

    /// Add `node` and select it.
    ///
    /// # Errors
    ///
    /// When its id is taken, or it is a second ignition.
    pub fn add_node(&mut self, node: Node) -> Result<(), EditError> {
        self.edit(Edit::AddNode(node))?;
        self.selected = Some(Selected::Node(self.graph.nodes.len() - 1));
        Ok(())
    }

    /// Remove what is selected: a node with its edges, or an edge.
    ///
    /// # Errors
    ///
    /// When it is the ignition, or nothing is selected.
    pub fn remove_selected(&mut self) -> Result<(), EditError> {
        let edit = match self.selected.ok_or(EditError::NotFound)? {
            Selected::Node(index) => Edit::RemoveNode(self.graph.nodes[index].id.clone()),
            Selected::Edge(index) => Edit::Disconnect(self.graph.edges[index].clone()),
        };
        self.edit(edit)?;
        self.forget_indexes();
        Ok(())
    }

    /// Forget the selection and the hover: a removal shifts the indexes
    /// they hold.
    pub(super) fn forget_indexes(&mut self) {
        self.selected = None;
        self.hover = None;
    }

    /// Set node `id`'s settings to `kind`'s, as its panel does.
    ///
    /// # Errors
    ///
    /// When there is no node `id`, or `kind` would make an agent the
    /// ignition or the ignition an agent.
    pub fn set_node(&mut self, id: &str, kind: NodeKind) -> Result<(), EditError> {
        self.edit(Edit::SetNode {
            id: id.to_string(),
            kind,
        })
    }

    /// Move the selected node by `(dx, dy)` canvas cells, as the keys do.
    pub fn nudge(&mut self, (dx, dy): (i32, i32)) {
        let Some(node) = self.selected_node() else {
            return;
        };
        let shift = |v: u16, d: i32| u16::try_from((i32::from(v) + d).max(0)).unwrap_or(v);
        let at = (shift(node.at.0, dx), shift(node.at.1, dy));
        let id = node.id.clone();
        let _ = self.edit(Edit::MoveNode { id, at });
    }

    /// Select `selected`, or nothing: for a selection the canvas makes
    /// itself, such as the ignition when its webhook secret arrives.
    pub fn select(&mut self, selected: Option<Selected>) {
        self.selected = selected.filter(|s| match *s {
            Selected::Node(i) => i < self.graph.nodes.len(),
            Selected::Edge(i) => i < self.graph.edges.len(),
        });
    }
}
