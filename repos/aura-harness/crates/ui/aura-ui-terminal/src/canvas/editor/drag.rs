//! Moving a node with the pointer: it follows the pointer, by whole
//! cells from a terminal or by fractions of one from a front end that
//! knows the pixel (`drag_node_to`), snaps to the other cards
//! (`canvas/snap.rs`), and its edges are routed again on every move.
//!
//! # How a move stays live
//!
//! The held card's corner is kept as drawn (`pos`, fractions and all)
//! and as it would drop (`at`, `pos` rounded). Each move puts the node
//! at `at` in the index ([`Index::move_node`]), so what is on screen, what
//! is hit and the edges' routes follow it without a rebuild, and the
//! drop's rebuild routes them from the same cells. An edge of the held
//! node is drawn from `pos` ([`Editor::edge_corners`]), so in a window it
//! glides with the card and meets the route it drops on at whole cells.
//!
//! [`Index::move_node`]: crate::canvas::Index::move_node

use super::{Editor, Gesture, Selected};
use crate::canvas::graph::Edit;
use crate::canvas::route::{corners, Frame};
use crate::canvas::snap::{snap, Guide};

/// The middle of screen cell `(column, row)`, in screen cells.
pub(super) fn middle(column: u16, row: u16) -> (f32, f32) {
    (f32::from(column) + 0.5, f32::from(row) + 0.5)
}

impl Editor {
    /// Select node `index` and start moving it, held at screen position
    /// `pointer`, where it was grabbed from its corner however far off
    /// the card a near miss was.
    pub(super) fn grab(&mut self, index: usize, pointer: (f32, f32)) -> Gesture {
        self.selected = Some(Selected::Node(index));
        let at = self.graph.nodes.get(index).map_or((0, 0), |node| node.at);
        let pos = (f32::from(at.0), f32::from(at.1));
        let held = self.view.canvas_point(pointer).unwrap_or(pos);
        Gesture::Move {
            index,
            grip: (held.0 - pos.0, held.1 - pos.1),
            pos,
            at,
            guides: Vec::new(),
            precise: false,
        }
    }

    /// The pointer moved to screen position `pointer`, in screen cells
    /// that may be fractions, while it holds a node: the node follows it.
    /// The first such move only takes hold again where the pointer is, so
    /// the card does not twitch; from then on the gesture ignores the
    /// whole cells of [`Editor::drag`]. Returns whether it held a node.
    pub fn drag_node_to(&mut self, pointer: (f32, f32)) -> bool {
        let Some(at) = self.view.canvas_point(pointer) else {
            return matches!(self.gesture, Some(Gesture::Move { .. }));
        };
        let Some(Gesture::Move {
            grip, pos, precise, ..
        }) = self.gesture.as_mut()
        else {
            return false;
        };
        if !*precise {
            *precise = true;
            *grip = (at.0 - pos.0, at.1 - pos.1);
            return true;
        }
        self.move_held(at);
        true
    }

    /// Move the held node's grip to canvas position `at`: snap it, and
    /// put it in the index where it would drop.
    pub(super) fn move_held(&mut self, at: (f32, f32)) {
        let Some(&Gesture::Move { index, grip, .. }) = self.gesture.as_ref() else {
            return;
        };
        let wanted = (at.0 - grip.0, at.1 - grip.1);
        let snapped = snap(&self.index, &self.view, index, wanted);
        let drop = drop_cell(snapped.pos);
        if let Some(Gesture::Move {
            pos, at, guides, ..
        }) = self.gesture.as_mut()
        {
            *pos = snapped.pos;
            *at = drop;
            *guides = snapped.guides;
        }
        self.index.move_node(index, drop);
    }

    /// Drop node `index` at canvas cell `at`, where it was last drawn.
    pub(super) fn drop_node(&mut self, index: usize, at: (u16, u16)) {
        let Some(node) = self.graph.nodes.get(index) else {
            return;
        };
        let (id, was) = (node.id.clone(), node.at);
        if was == at || self.edit(Edit::MoveNode { id, at }).is_err() {
            // Not moved: the index goes back to where the graph has it.
            self.index.move_node(index, was);
        }
    }

    /// The guides the held node shows, snapped to others.
    #[must_use]
    pub fn guides(&self) -> &[Guide] {
        match &self.gesture {
            Some(Gesture::Move { guides, .. }) => guides,
            _ => &[],
        }
    }

    /// Edge `edge`'s corners as drawn, in canvas cells: from the held
    /// node's card where it is drawn, fractions and all, while it is
    /// dragged; else its route.
    #[must_use]
    pub fn edge_corners(&self, edge: usize) -> Option<Vec<(f32, f32)>> {
        let held = match self.gesture {
            Some(Gesture::Move { index, pos, .. }) => Some((index, pos)),
            _ => None,
        };
        let (from, to) = self.index.ends(edge)?;
        if let Some((node, pos)) = held.filter(|(node, _)| *node == from || *node == to) {
            let frame = |i: usize| -> Option<Frame> {
                if i == node {
                    Some(Frame::node(pos))
                } else {
                    self.index.rect(i).map(Frame::from)
                }
            };
            return Some(corners(frame(from)?, frame(to)?));
        }
        let route = self.index.route(edge)?;
        Some(
            route
                .points
                .iter()
                .map(|&(x, y)| (f32::from(x), f32::from(y)))
                .collect(),
        )
    }

    /// Put the held node back where it is drawn after the index was
    /// built again, as an edit mid-drag does.
    pub(super) fn keep_held_in_index(&mut self) {
        if let Some(&Gesture::Move { index, at, .. }) = self.gesture.as_ref() {
            self.index.move_node(index, at);
        }
    }
}

/// The cell a card drawn with its corner at `pos` drops on: the nearest.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn drop_cell(pos: (f32, f32)) -> (u16, u16) {
    let cell = |v: f32| v.round().clamp(0.0, f32::from(u16::MAX)) as u16;
    (cell(pos.0), cell(pos.1))
}
