//! What the pointer means on the canvas, with some reach: a pin, a node's
//! card or an edge near the pointer, and the node a wire being drawn
//! would end on. [`Index::hit`] answers for one exact canvas cell; these
//! forgive a near miss, so a pin or a wire one line wide is easy to grab
//! with a mouse.
//!
//! # Units
//!
//! Every reach is measured on screen, in rows, from the middle of the
//! pointer's screen cell, so a target is as easy to hit at every zoom. A
//! column counts as half a row (a cell is about twice as tall as wide),
//! which makes a reach about round on screen.
//!
//! # Priority
//!
//! [`Index::pick`]: the nearest pin within [`PORT_REACH`], then the card
//! under the pointer (the one drawn last when cards overlap), then the
//! nearest edge within [`EDGE_REACH`] (the one drawn last on a tie).
//! Inside its own card a pin reaches at most a quarter of the card's
//! width, so zoomed far out the card's middle still moves the node.
//!
//! [`Index::drop_target`]: the nearest in-pin within [`DROP_PORT_REACH`],
//! else the nearest card within [`DROP_NODE_REACH`] of its border. Only
//! the one nearest node is offered: whether the graph takes the edge is
//! the editor's to check, and a refused drop lights nothing rather than
//! falling through to a node the pointer was not aimed at.
//!
//! Candidates come from the index's buckets around the pointer, so a pick
//! costs what is near it, not the whole graph.

use super::index::{Hit, Index};
use super::view::{CanvasRect, View, MIN_ZOOM};

/// How far from its wire an edge is grabbed: a row above or below a
/// stretch across, two columns beside one down.
pub const EDGE_REACH: f32 = 1.0;
/// How far from a pin it is grabbed or hovered: three columns across.
pub const PORT_REACH: f32 = 1.5;
/// How far from an in-pin a wire being drawn ends on it: five columns.
pub const DROP_PORT_REACH: f32 = 2.5;
/// How far outside a node's card a wire being drawn ends on its in-pin.
pub const DROP_NODE_REACH: f32 = 1.0;

/// Rows a screen column is worth.
pub(super) const COLUMN: f32 = 0.5;
/// Slack for a reach measured exactly, such as a whole row off a wire.
const SLACK: f32 = 1e-3;

/// A point on screen, in rows from the canvas area's top left, its
/// columns already worth [`COLUMN`] rows.
#[derive(Debug, Clone, Copy)]
struct Spot {
    x: f32,
    y: f32,
}

impl Spot {
    fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A node's card on screen, in [`Spot`] units.
#[derive(Debug, Clone, Copy)]
struct Card {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Card {
    fn of(view: &View, rect: CanvasRect) -> Self {
        let top_left = spot(view, (f32::from(rect.x), f32::from(rect.y)));
        let bottom_right = spot(view, (f32::from(rect.right()), f32::from(rect.bottom())));
        Self {
            left: top_left.x,
            top: top_left.y,
            right: bottom_right.x,
            bottom: bottom_right.y,
        }
    }

    /// How far `at` is outside it; 0 inside.
    fn distance(&self, at: Spot) -> f32 {
        let dx = (self.left - at.x).max(at.x - self.right).max(0.0);
        let dy = (self.top - at.y).max(at.y - self.bottom).max(0.0);
        dx.hypot(dy)
    }

    fn contains(&self, at: Spot) -> bool {
        self.distance(at) <= 0.0
    }
}

/// Where canvas position `at` is on screen.
fn spot(view: &View, at: (f32, f32)) -> Spot {
    let (x, y) = view.screen_of(at);
    Spot { x: x * COLUMN, y }
}

/// The middle of screen cell `(column, row)`, when it is on the canvas.
fn pointer(view: &View, (column, row): (u16, u16)) -> Option<Spot> {
    view.canvas_at(column, row)?;
    let x = f32::from(column.saturating_sub(view.area.x)) + 0.5;
    let y = f32::from(row.saturating_sub(view.area.y)) + 0.5;
    Some(Spot { x: x * COLUMN, y })
}

/// The canvas cells within `reach` of `at`, and a cell more for a pin on
/// a card's outer edge.
fn around(view: &View, at: Spot, reach: f32) -> CanvasRect {
    let zoom = view.zoom.max(MIN_ZOOM);
    let (x, y) = (view.pan.0 + at.x / COLUMN / zoom, view.pan.1 + at.y / zoom);
    let (across, down) = (reach / COLUMN / zoom + 1.0, reach / zoom + 1.0);
    let (left, top) = (cell(x - across), cell(y - down));
    CanvasRect {
        x: left,
        y: top,
        width: cell(x + across).saturating_sub(left).saturating_add(1),
        height: cell(y + down).saturating_sub(top).saturating_add(1),
    }
}

/// `value` as a canvas cell, never below 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn cell(value: f32) -> u16 {
    value.floor().clamp(0.0, f32::from(u16::MAX)) as u16
}

/// A card's out-pin and in-pin, where the window draws them: on its right
/// and left borders, in the middle of its middle row.
fn pin_points(rect: CanvasRect) -> ((f32, f32), (f32, f32)) {
    let middle = f32::from(rect.y + rect.height / 2) + 0.5;
    (
        (f32::from(rect.right()), middle),
        (f32::from(rect.x), middle),
    )
}

/// How far `at` is from the stretch between `a` and `b`.
fn segment_distance(at: Spot, a: Spot, b: Spot) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.mul_add(dx, dy * dy);
    let along = if length > 0.0 {
        ((at.x - a.x).mul_add(dx, (at.y - a.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    at.distance(Spot {
        x: along.mul_add(dx, a.x),
        y: along.mul_add(dy, a.y),
    })
}

/// The nearest of `found` within `reach`; the later of two as near.
fn nearest<T>(found: impl Iterator<Item = (T, f32)>, reach: f32) -> Option<T> {
    found
        .filter(|(_, distance)| *distance <= reach + SLACK)
        .fold(
            None,
            |best: Option<(T, f32)>, (item, distance)| match best {
                Some((_, near)) if near < distance - SLACK => best,
                _ => Some((item, distance)),
            },
        )
        .map(|(item, _)| item)
}

impl Index {
    /// What a hover, press or right click at screen cell `(column, row)`
    /// is on: a pin, a card or an edge near it, by the module's priority.
    #[must_use]
    pub fn pick(&self, view: &View, at: (u16, u16)) -> Option<Hit> {
        let at = pointer(view, at)?;
        self.pin_near(view, at)
            .or_else(|| self.card_under(view, at))
            .or_else(|| self.edge_near(view, at))
    }

    /// The node a wire let go at screen cell `(column, row)` would end on:
    /// the one whose in-pin is nearest within [`DROP_PORT_REACH`], else
    /// the one whose card is nearest within [`DROP_NODE_REACH`].
    #[must_use]
    pub fn drop_target(&self, view: &View, at: (u16, u16)) -> Option<usize> {
        let at = pointer(view, at)?;
        let pins = self
            .nodes_in(around(view, at, DROP_PORT_REACH))
            .into_iter()
            .filter(|&node| self.has_in_pin(node))
            .filter_map(|node| {
                let (_, in_pin) = pin_points(self.rect(node)?);
                Some((node, spot(view, in_pin).distance(at)))
            });
        nearest(pins, DROP_PORT_REACH).or_else(|| {
            let cards = self
                .nodes_in(around(view, at, DROP_NODE_REACH))
                .into_iter()
                .filter_map(|node| Some((node, Card::of(view, self.rect(node)?).distance(at))));
            nearest(cards, DROP_NODE_REACH)
        })
    }

    /// The nearest pin within [`PORT_REACH`] of `at`.
    fn pin_near(&self, view: &View, at: Spot) -> Option<Hit> {
        let mut pins = Vec::new();
        for node in self.nodes_in(around(view, at, PORT_REACH)) {
            let Some(rect) = self.rect(node) else {
                continue;
            };
            let card = Card::of(view, rect);
            // Inside its own card a pin keeps to the card's outer quarters.
            let room = (card.right - card.left) / 4.0;
            let inside = card.contains(at);
            let (out_pin, in_pin) = pin_points(rect);
            let mut candidates = vec![(Hit::Port(node), spot(view, out_pin))];
            if self.has_in_pin(node) {
                candidates.push((Hit::InPort(node), spot(view, in_pin)));
            }
            pins.extend(
                candidates
                    .into_iter()
                    .filter(|(_, pin)| !inside || (pin.x - at.x).abs() <= room),
            );
        }
        let found = pins.into_iter().map(|(hit, pin)| (hit, pin.distance(at)));
        nearest(found, PORT_REACH)
    }

    /// The card under `at`, the one drawn last when cards overlap.
    fn card_under(&self, view: &View, at: Spot) -> Option<Hit> {
        self.nodes_in(around(view, at, 0.0))
            .into_iter()
            .rev()
            .find(|&node| {
                self.rect(node)
                    .is_some_and(|rect| Card::of(view, rect).contains(at))
            })
            .map(Hit::Node)
    }

    /// The nearest edge within [`EDGE_REACH`] of `at`, measured to its
    /// wire through the middles of its route's cells.
    fn edge_near(&self, view: &View, at: Spot) -> Option<Hit> {
        let found = self
            .edges_in(around(view, at, EDGE_REACH))
            .into_iter()
            .filter_map(|edge| {
                let points: Vec<Spot> = self
                    .route(edge)?
                    .points
                    .iter()
                    .map(|&(x, y)| spot(view, (f32::from(x) + 0.5, f32::from(y) + 0.5)))
                    .collect();
                let distance = match points.as_slice() {
                    [] => return None,
                    [only] => only.distance(at),
                    _ => points
                        .windows(2)
                        .map(|pair| segment_distance(at, pair[0], pair[1]))
                        .fold(f32::INFINITY, f32::min),
                };
                Some((Hit::Edge(edge), distance))
            });
        nearest(found, EDGE_REACH)
    }
}
