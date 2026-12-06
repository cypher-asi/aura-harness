//! The pointer on the canvas, in screen cells: hovering, pressing,
//! dragging and letting go, and the wheel. What it is on comes from
//! [`Index::pick`] and where a wire ends from [`Index::drop_target`], both
//! with a reach that is the same on screen at every zoom.
//!
//! [`Index::pick`]: crate::canvas::Index::pick
//! [`Index::drop_target`]: crate::canvas::Index::drop_target

use super::{Editor, Gesture, Selected};
use crate::canvas::graph::{Edge, Edit};
use crate::canvas::index::Hit;

impl Editor {
    /// What a hover, press or right click at screen cell `(column, row)`
    /// is on, near misses included.
    #[must_use]
    pub fn pick_at(&self, column: u16, row: u16) -> Option<Hit> {
        self.index.pick(&self.view, (column, row))
    }

    /// The pointer moved, no button held: it hovers what it is over.
    pub fn point(&mut self, column: u16, row: u16) {
        self.hover = self.pick_at(column, row);
    }

    /// The edge a press would take, while nothing is held: the one under
    /// the pointer, or the one a press on the hovered in-pin picks up by
    /// its end.
    #[must_use]
    pub fn hovered_edge(&self) -> Option<usize> {
        if self.gesture.is_some() {
            return None;
        }
        match self.hover? {
            Hit::Edge(edge) => Some(edge),
            Hit::InPort(node) => self.edge_into(node),
            Hit::Node(_) | Hit::Port(_) => None,
        }
    }

    /// The edge a press on node `node`'s in-pin picks up: the selected
    /// edge when it ends there, else the last edge into it.
    fn edge_into(&self, node: usize) -> Option<usize> {
        let id = &self.graph.nodes.get(node)?.id;
        let ends_here = |edge: usize| self.graph.edges.get(edge).is_some_and(|e| &e.to == id);
        match self.selected {
            Some(Selected::Edge(edge)) if ends_here(edge) => Some(edge),
            _ => self.graph.edges.iter().rposition(|e| &e.to == id),
        }
    }

    /// A left press at screen cell `(column, row)`.
    pub fn press(&mut self, column: u16, row: u16) {
        let Some(at) = self.view.canvas_at(column, row) else {
            return;
        };
        let gesture = match self.pick_at(column, row) {
            Some(Hit::Port(from)) => {
                self.selected = Some(Selected::Node(from));
                Gesture::Connect {
                    from,
                    to: at,
                    target: None,
                    rewires: None,
                }
            }
            Some(Hit::InPort(node)) => {
                let picked = self.edge_into(node);
                match picked.and_then(|edge| self.pick_up(edge, node, at)) {
                    Some(gesture) => gesture,
                    None => self.grab(node, at),
                }
            }
            Some(Hit::Node(index)) => self.grab(index, at),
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
        };
        self.gesture = Some(gesture);
    }

    /// Select node `index` and start moving it, held at canvas cell `at`.
    fn grab(&mut self, index: usize, at: (u16, u16)) -> Gesture {
        self.selected = Some(Selected::Node(index));
        let corner = self.graph.nodes.get(index).map_or(at, |node| node.at);
        // A near miss may be just outside the card: held at its edge.
        let grip = (at.0.saturating_sub(corner.0), at.1.saturating_sub(corner.1));
        Gesture::Move {
            index,
            grip,
            at: corner,
        }
    }

    /// Select edge `edge`, which ends on node `node`, and pick it up by
    /// that end, held at canvas cell `at`.
    fn pick_up(&mut self, edge: usize, node: usize, at: (u16, u16)) -> Option<Gesture> {
        let from = self.graph.index_of(&self.graph.edges.get(edge)?.from)?;
        self.selected = Some(Selected::Edge(edge));
        Some(Gesture::Connect {
            from,
            to: at,
            target: Some(node),
            rewires: Some(edge),
        })
    }

    /// The pointer moved to screen cell `(column, row)` with the left
    /// button held.
    pub fn drag(&mut self, column: u16, row: u16) {
        let at = self.view.canvas_at(column, row);
        if let Some(&Gesture::Connect { from, rewires, .. }) = self.gesture.as_ref() {
            let found = self.connect_target(from, rewires, (column, row));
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

    /// The node a wire from node `from` would end on, let go at screen
    /// cell `pointer`: the one [`crate::canvas::Index::drop_target`]
    /// offers, when the graph takes the edge, or when it is where the edge
    /// being re-ended (`rewires`) already ends. `None` for anywhere else.
    fn connect_target(
        &self,
        from: usize,
        rewires: Option<usize>,
        pointer: (u16, u16),
    ) -> Option<usize> {
        let to = self.index.drop_target(&self.view, pointer)?;
        let to_id = &self.graph.nodes.get(to)?.id;
        let old = rewires.and_then(|edge| self.graph.edges.get(edge));
        if old.is_some_and(|edge| &edge.to == to_id) {
            return Some(to);
        }
        let edge = Edge {
            from: self.graph.nodes.get(from)?.id.clone(),
            to: to_id.clone(),
        };
        self.graph.check_edge(&edge).ok().map(|()| to)
    }

    /// The left button was let go: a moved node is dropped where it is
    /// drawn, a wire ends on the node it was let go on or near. A drop
    /// anywhere else, or one the graph would refuse, does nothing.
    pub fn release(&mut self, column: u16, row: u16) {
        match self.gesture.take() {
            Some(Gesture::Move { index, at, .. }) => {
                if let Some(node) = self.graph.nodes.get(index).filter(|n| n.at != at) {
                    let id = node.id.clone();
                    let _ = self.edit(Edit::MoveNode { id, at });
                }
            }
            Some(Gesture::Connect { from, rewires, .. }) => {
                self.connect(from, rewires, (column, row));
            }
            Some(Gesture::Pan { .. }) | None => {}
        }
        self.hover = self.pick_at(column, row);
    }

    /// End a wire from node `from` let go at screen cell `pointer`: a new
    /// edge, or edge `rewires` moved to end there and selected.
    fn connect(&mut self, from: usize, rewires: Option<usize>, pointer: (u16, u16)) {
        let Some(to) = self.connect_target(from, rewires, pointer) else {
            return;
        };
        let (Some(from), Some(to)) = (self.graph.nodes.get(from), self.graph.nodes.get(to)) else {
            return;
        };
        let edge = Edge {
            from: from.id.clone(),
            to: to.id.clone(),
        };
        let Some(old) = rewires.and_then(|e| self.graph.edges.get(e)).cloned() else {
            let _ = self.edit(Edit::Connect(edge));
            return;
        };
        if old == edge || self.edit(Edit::Disconnect(old.clone())).is_err() {
            return;
        }
        if self.edit(Edit::Connect(edge)).is_err() {
            // Checked above, so not expected: put the old edge back.
            let _ = self.edit(Edit::Connect(old));
        }
        self.selected = self.graph.edges.len().checked_sub(1).map(Selected::Edge);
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
