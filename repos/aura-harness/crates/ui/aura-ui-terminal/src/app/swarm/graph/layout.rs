//! Where SWARM's graph puts each machine, slot and wire, in canvas cells.
//! Pure: from a [`SwarmGraph`] and the panel's width.
//!
//! Machines are layered by a breadth-first walk along the edges: the
//! machines nothing runs into first, with the runner's after them, then
//! the machines their agents run, and so on. Every box is as wide as the
//! widest layer lets it be in the panel, within [`MIN_BOX_W`] and
//! [`MAX_BOX_W`]; a box is two rows of frame and [`SLOT_ROWS`] a slot.
//! Under a layer, each machine whose agents run agents a layer down gets
//! a lane of its own, and its wires go down from its bottom border to the
//! lane, along it, and down to above each child's box.
//!
//! # Invariants
//!
//! - Boxes of one layer never overlap, and a later layer is wholly below
//!   an earlier one.
//! - Only edges from a layer to the next are wired; the others are left
//!   to the slots, which name a parent on another machine.
//! - [`GraphLayout::size`] covers every box and wire.

use super::model::{MachineKind, SwarmGraph};
use ratatui::layout::Rect;
use std::collections::{HashMap, VecDeque};

/// The narrowest and widest a machine's box is drawn.
pub const MIN_BOX_W: u16 = 24;
pub const MAX_BOX_W: u16 = 40;
/// Columns between two boxes of a layer.
pub const GAP_X: u16 = 3;
/// Rows a slot takes: what it is, then what it does.
pub const SLOT_ROWS: u16 = 2;

/// The directions a wire leaves a cell in.
pub const UP: u8 = 1;
pub const DOWN: u8 = 2;
pub const LEFT: u8 = 4;
pub const RIGHT: u8 = 8;

/// A wire from a machine's box to the box of a machine its agents run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wire {
    pub from: usize,
    pub to: usize,
    /// Its corners, from the parent's bottom border to the row right
    /// above the child's box
    pub points: Vec<(u16, u16)>,
}

/// The graph laid out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphLayout {
    /// The machines of each layer, left to right
    pub layers: Vec<Vec<usize>>,
    /// Each machine's box, by its index
    pub boxes: Vec<Rect>,
    /// Each slot's rows: its machine, its index there, and where it is
    pub slots: Vec<(usize, usize, Rect)>,
    pub wires: Vec<Wire>,
    /// Columns and rows of the whole graph
    pub size: (u16, u16),
}

impl GraphLayout {
    /// Lay `graph` out for a panel `width` columns wide.
    #[must_use]
    pub fn new(graph: &SwarmGraph, width: u16) -> Self {
        let layer = layer_of(graph);
        let layers = ordered_layers(graph, &layer);
        let widest = layers.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let box_w = box_width(widest, width);
        let widest_w = span(widest, box_w);
        let content_w = widest_w.max(width);
        let mut out = Self {
            boxes: vec![Rect::default(); graph.machines.len()],
            ..Self::default()
        };
        let mut y = 0u16;
        for (at, row) in layers.iter().enumerate() {
            let tall = out.place_layer(graph, row, (content_w, box_w, y));
            let lanes = lanes_under(graph, &layer, row, at);
            let gap = if lanes.is_empty() {
                1
            } else {
                to_u16(lanes.len()).saturating_add(2)
            };
            for (lane, (from, to)) in lanes.iter().enumerate() {
                let lane_y = y.saturating_add(tall).saturating_add(1 + to_u16(lane));
                for &child in to {
                    // The lane's row, until the boxes are all placed.
                    let points = vec![(0, lane_y)];
                    out.wires.push(Wire {
                        from: *from,
                        to: child,
                        points,
                    });
                }
            }
            y = y.saturating_add(tall);
            if at + 1 < layers.len() {
                y = y.saturating_add(gap);
            }
        }
        out.layers = layers;
        out.route_wires();
        out.size = (content_w, y);
        out
    }

    /// Place the boxes of layer `row`, centred across `content_w`, at
    /// row `y`; returns the layer's height.
    fn place_layer(
        &mut self,
        graph: &SwarmGraph,
        row: &[usize],
        (content_w, box_w, y): (u16, u16, u16),
    ) -> u16 {
        let mut x = content_w.saturating_sub(span(row.len(), box_w)) / 2;
        let mut tall = 0;
        for &machine in row {
            let slots = graph
                .machines
                .get(machine)
                .map_or(1, |m| m.slots.len().max(1));
            let height = 2u16.saturating_add(SLOT_ROWS.saturating_mul(to_u16(slots)));
            let rect = Rect::new(x, y, box_w, height);
            if let Some(slot) = self.boxes.get_mut(machine) {
                *slot = rect;
            }
            for slot in 0..slots {
                let top = y.saturating_add(1 + SLOT_ROWS * to_u16(slot));
                let inner = Rect::new(x + 1, top, box_w.saturating_sub(2), SLOT_ROWS);
                self.slots.push((machine, slot, inner));
            }
            tall = tall.max(height);
            x = x.saturating_add(box_w + GAP_X);
        }
        tall
    }

    /// Give every wire its corners, now that every box is placed.
    fn route_wires(&mut self) {
        for wire in &mut self.wires {
            let (Some(from), Some(to)) = (self.boxes.get(wire.from), self.boxes.get(wire.to))
            else {
                continue;
            };
            let lane = wire.points.first().map_or(0, |&(_, y)| y);
            let (px, py) = (centre(*from), from.bottom().saturating_sub(1));
            let (cx, cy) = (centre(*to), to.y.saturating_sub(1));
            let mut points: Vec<(u16, u16)> = Vec::with_capacity(4);
            for point in [(px, py), (px, lane), (cx, lane), (cx, cy)] {
                if points.last() != Some(&point) {
                    points.push(point);
                }
            }
            wire.points = points;
        }
    }

    /// Every cell a wire runs through, with the directions it leaves it
    /// in: where wires meet, a cell holds each of theirs.
    #[must_use]
    pub fn wire_cells(&self) -> HashMap<(u16, u16), u8> {
        let mut cells = HashMap::new();
        for wire in &self.wires {
            for pair in wire.points.windows(2) {
                if let [from, to] = pair {
                    mark_segment(&mut cells, *from, *to);
                }
            }
        }
        cells
    }
}

/// The light box character joining the directions in `bits`.
#[must_use]
pub const fn junction(bits: u8) -> char {
    const UD: u8 = UP | DOWN;
    const LR: u8 = LEFT | RIGHT;
    match bits {
        UP | DOWN | UD => '│',
        LEFT | RIGHT | LR => '─',
        b if b == UP | RIGHT => '└',
        b if b == UP | LEFT => '┘',
        b if b == DOWN | RIGHT => '┌',
        b if b == DOWN | LEFT => '┐',
        b if b == UD | RIGHT => '├',
        b if b == UD | LEFT => '┤',
        b if b == LR | DOWN => '┬',
        b if b == LR | UP => '┴',
        b if b == UD | LR => '┼',
        _ => ' ',
    }
}

/// Add the cells from `from` to `to`, one straight run, to `cells`.
fn mark_segment(cells: &mut HashMap<(u16, u16), u8>, from: (u16, u16), to: (u16, u16)) {
    let mut add = |at: (u16, u16), bits: u8| *cells.entry(at).or_insert(0) |= bits;
    if from.0 == to.0 {
        let (top, bottom) = (from.1.min(to.1), from.1.max(to.1));
        for y in top..=bottom {
            let up = if y > top { UP } else { 0 };
            let down = if y < bottom { DOWN } else { 0 };
            add((from.0, y), up | down);
        }
    } else if from.1 == to.1 {
        let (left, right) = (from.0.min(to.0), from.0.max(to.0));
        for x in left..=right {
            let l = if x > left { LEFT } else { 0 };
            let r = if x < right { RIGHT } else { 0 };
            add((x, from.1), l | r);
        }
    }
}

/// Each machine's layer: a breadth-first walk from the machines nothing
/// runs into (the first when every one is), then from each machine the
/// walk left out. The runner's machine is in the first.
fn layer_of(graph: &SwarmGraph) -> Vec<usize> {
    let count = graph.machines.len();
    let walked = |m: usize| graph.machines[m].kind != MachineKind::Runner;
    let has_parent = |m: usize| graph.edges.iter().any(|&(_, to)| to == m);
    let mut layer: Vec<Option<usize>> = vec![None; count];
    let mut starts: Vec<usize> = (0..count)
        .filter(|&m| walked(m) && !has_parent(m))
        .collect();
    if starts.is_empty() {
        starts.extend((0..count).find(|&m| walked(m)));
    }
    walk(graph, &starts, &mut layer);
    for machine in 0..count {
        if walked(machine) && layer[machine].is_none() {
            walk(graph, &[machine], &mut layer);
        }
    }
    layer.into_iter().map(|l| l.unwrap_or(0)).collect()
}

/// Walk the edges breadth first from `starts`, at layer 0, giving each
/// machine not yet layered the layer after the one that reached it.
fn walk(graph: &SwarmGraph, starts: &[usize], layer: &mut [Option<usize>]) {
    let mut queue = VecDeque::new();
    for &start in starts {
        if layer[start].is_none() {
            layer[start] = Some(0);
            queue.push_back(start);
        }
    }
    while let Some(machine) = queue.pop_front() {
        let next = layer[machine].unwrap_or(0) + 1;
        for &(from, to) in &graph.edges {
            if from == machine && layer[to].is_none() {
                layer[to] = Some(next);
                queue.push_back(to);
            }
        }
    }
}

/// The machines of each layer, the first in the graph's order, each later
/// one by where its leftmost parent is in the layer above, then the
/// graph's order.
fn ordered_layers(graph: &SwarmGraph, layer: &[usize]) -> Vec<Vec<usize>> {
    let depth = layer.iter().copied().max().map_or(0, |most| most + 1);
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); depth];
    for (machine, &at) in layer.iter().enumerate() {
        layers[at].push(machine);
    }
    for at in 1..layers.len() {
        let above = layers[at - 1].clone();
        let parent_at = |machine: usize| {
            (graph.edges.iter())
                .filter(|&&(_, to)| to == machine)
                .filter_map(|&(from, _)| above.iter().position(|&m| m == from))
                .min()
                .unwrap_or(usize::MAX)
        };
        layers[at].sort_by_key(|&machine| (parent_at(machine), machine));
    }
    layers
}

/// The machines of layer `row` (layer `at`) with wires to the next layer,
/// left to right, each with the machines they go to.
fn lanes_under(
    graph: &SwarmGraph,
    layer: &[usize],
    row: &[usize],
    at: usize,
) -> Vec<(usize, Vec<usize>)> {
    row.iter()
        .filter_map(|&from| {
            let to: Vec<usize> = (graph.edges.iter())
                .filter(|&&(parent, child)| parent == from && layer.get(child) == Some(&(at + 1)))
                .map(|&(_, child)| child)
                .collect();
            (!to.is_empty()).then_some((from, to))
        })
        .collect()
}

/// The box width that fits `widest` boxes in `width` columns.
fn box_width(widest: usize, width: u16) -> u16 {
    let count = to_u16(widest.max(1));
    let room = width.saturating_sub(GAP_X.saturating_mul(count - 1));
    (room / count).clamp(MIN_BOX_W, MAX_BOX_W)
}

/// Columns `count` boxes `box_w` wide take, with the gaps between them.
fn span(count: usize, box_w: u16) -> u16 {
    let count = to_u16(count);
    let gaps = count.saturating_sub(1).saturating_mul(GAP_X);
    count.saturating_mul(box_w).saturating_add(gaps)
}

/// The column in the middle of `rect`.
const fn centre(rect: Rect) -> u16 {
    rect.x + rect.width / 2
}

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
