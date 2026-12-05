//! Editing a graph on its canvas: what is selected and hovered, dragging a
//! node, drawing an edge from a node's port, panning and zooming. Each edit
//! changes the graph here at once and waits in [`Editor::take_edits`] for
//! the workflows core to save it.
//!
//! The pointer works the same on both front ends, in screen cells: a
//! press on a node selects it and starts a drag, a press on its out-pin
//! starts an edge that only a release on another node's in-pin makes, a
//! press on an edge selects it, and a press on nothing
//! clears the selection and pans. The wheel pans (zooms with Ctrl) and
//! never selects anything; the hover only changes when the pointer moves.
//! What a right click offers is in `actions.rs`.

use super::graph::{Edge, Edit, EditError, Graph, Node, NodeKind};
use super::index::{Hit, Index};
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
    /// Moving node `index`, grabbed `grip` canvas cells from its corner;
    /// it is drawn at `at` until dropped there
    Move {
        index: usize,
        grip: (u16, u16),
        at: (u16, u16),
    },
    /// Drawing an edge from node `from`'s out-pin, its loose end at canvas
    /// cell `to`; `target` is the node whose in-pin it is over, when an
    /// edge to it may be made
    Connect {
        from: usize,
        to: (u16, u16),
        target: Option<usize>,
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

    /// What is under screen cell `(column, row)`.
    fn hit_at(&self, column: u16, row: u16) -> Option<Hit> {
        self.index.hit(self.view.canvas_at(column, row)?)
    }

    /// The pointer moved, no button held: it hovers what it is over.
    pub fn point(&mut self, column: u16, row: u16) {
        self.hover = self.hit_at(column, row);
    }

    /// A left press at screen cell `(column, row)`.
    /// Select `selected`, or nothing: for a selection the canvas makes
    /// itself, such as the ignition when its webhook secret arrives.
    pub fn select(&mut self, selected: Option<Selected>) {
        self.selected = selected.filter(|s| match *s {
            Selected::Node(i) => i < self.graph.nodes.len(),
            Selected::Edge(i) => i < self.graph.edges.len(),
        });
    }

    pub fn press(&mut self, column: u16, row: u16) {
        let Some(at) = self.view.canvas_at(column, row) else {
            return;
        };
        self.gesture = Some(match self.index.hit(at) {
            Some(Hit::Port(from)) => {
                self.selected = Some(Selected::Node(from));
                Gesture::Connect {
                    from,
                    to: at,
                    target: None,
                }
            }
            Some(Hit::Node(index) | Hit::InPort(index)) => {
                self.selected = Some(Selected::Node(index));
                let corner = self.graph.nodes[index].at;
                let grip = (at.0 - corner.0, at.1 - corner.1);
                Gesture::Move {
                    index,
                    grip,
                    at: corner,
                }
            }
            Some(Hit::Edge(index)) => {
                self.selected = Some(Selected::Edge(index));
                return;
            }
            None => {
                self.selected = None;
                Gesture::Pan {
                    last: (column, row),
                }
            }
        });
    }

    /// The pointer moved to screen cell `(column, row)` with the left
    /// button held.
    pub fn drag(&mut self, column: u16, row: u16) {
        let at = self.view.canvas_at(column, row);
        if let Some(&Gesture::Connect { from, .. }) = self.gesture.as_ref() {
            let found = at.and_then(|at| self.connect_target(from, at));
            if let Some(Gesture::Connect { to, target, .. }) = self.gesture.as_mut() {
                *to = at.unwrap_or(*to);
                *target = found;
            }
            return;
        }
        match self.gesture.as_mut() {
            Some(Gesture::Move {
                grip, at: ghost, ..
            }) => {
                if let Some(at) = at {
                    *ghost = (at.0.saturating_sub(grip.0), at.1.saturating_sub(grip.1));
                }
            }
            Some(Gesture::Pan { last }) => {
                let by = (
                    f32::from(last.0) - f32::from(column),
                    f32::from(last.1) - f32::from(row),
                );
                *last = (column, row);
                self.view.pan_by(by);
                self.view.clamp(self.index.bounds());
            }
            Some(Gesture::Connect { .. }) | None => {}
        }
    }

    /// The node an edge from node `from` would end on with its loose end
    /// at canvas cell `at`: one whose in-pin is there, or just right of
    /// it, when the graph takes the edge. `None` for anywhere else.
    fn connect_target(&self, from: usize, at: (u16, u16)) -> Option<usize> {
        let in_pin = |cell| match self.index.hit(cell) {
            Some(Hit::InPort(node)) => Some(node),
            _ => None,
        };
        let to = in_pin(at).or_else(|| in_pin((at.0.saturating_add(1), at.1)))?;
        let edge = Edge {
            from: self.graph.nodes.get(from)?.id.clone(),
            to: self.graph.nodes.get(to)?.id.clone(),
        };
        self.graph.check_edge(&edge).ok().map(|()| to)
    }

    /// The left button was let go: a moved node is dropped where it is
    /// drawn, an edge ends on the in-pin under the pointer. A drop
    /// anywhere else, or one the graph would refuse, does nothing.
    pub fn release(&mut self, column: u16, row: u16) {
        match self.gesture.take() {
            Some(Gesture::Move { index, at, .. }) if at != self.graph.nodes[index].at => {
                let id = self.graph.nodes[index].id.clone();
                let _ = self.edit(Edit::MoveNode { id, at });
            }
            Some(Gesture::Connect { from, .. }) => {
                let at = self.view.canvas_at(column, row);
                if let Some(to) = at.and_then(|at| self.connect_target(from, at)) {
                    let edge = Edge {
                        from: self.graph.nodes[from].id.clone(),
                        to: self.graph.nodes[to].id.clone(),
                    };
                    let _ = self.edit(Edit::Connect(edge));
                }
            }
            _ => {}
        }
        self.hover = self.hit_at(column, row);
    }

    /// A notch of the wheel over screen cell `(column, row)`, `up` or down:
    /// it pans, sideways with `sideways`, or zooms about the pointer with
    /// `zoom`, through the terminal's `levels` when given. Nothing is
    /// selected, and the hover stays on what it was on.
    pub fn wheel(
        &mut self,
        (column, row): (u16, u16),
        up: bool,
        (zoom, sideways, levels): (bool, bool, bool),
    ) {
        if zoom {
            let focus = (
                f32::from(column.saturating_sub(self.view.area.x)),
                f32::from(row.saturating_sub(self.view.area.y)),
            );
            let to = if levels {
                self.view.next_level(up)
            } else {
                self.view.zoom * if up { 1.25 } else { 0.8 }
            };
            self.view.zoom_to(to, focus);
        } else {
            let step = if up { -3.0 } else { 3.0 };
            self.view.pan_by(if sideways {
                (step * 2.0, 0.0)
            } else {
                (0.0, step)
            });
        }
        self.view.clamp(self.index.bounds());
    }
}
