//! Where SWARM's graph puts each box, slot and wire, in canvas cells.
//! Pure: from a [`SwarmGraph`], its words measured ([`BoxText`]) and the
//! panel's width.
//!
//! The machines agents run on are layered by a breadth-first walk along
//! the edges between them: the machines nothing runs into first, then
//! the machines their agents run, and so on. Under them come the bands of
//! the merge pipeline, each a layer when it holds a box: the branches,
//! the leaves, the runner, the target. Every box is as wide as the widest
//! words of any box ask, within [`MIN_BOX_W`] and [`MAX_BOX_W`], whatever
//! the panel's width: a graph wider than the panel pans rather than cut
//! its words. A slot is a row for its code and agent, a row for its
//! state's word when it has one, then what it does wrapped to the box
//! (at most [`DETAIL_ROWS`]); a blank row parts two slots, and a box is
//! its slots in a frame. The wires run in the gaps between layers, under
//! each layer's tallest box, and down a gutter right of the boxes where
//! an edge skips layers ([`super::route`]).
//!
//! # Invariants
//!
//! - Boxes of one layer never overlap, and a later layer is wholly below
//!   an earlier one.
//! - A band of the pipeline is below every machine, and the bands keep
//!   their order.
//! - Each slot is inside its box's frame, and slots never overlap.
//! - [`GraphLayout::size`] covers every box and wire.

use super::model::{MachineKind, SwarmGraph};
use super::route::{centre, Routes};
use super::text::{wrap, BoxText, SlotText, DETAIL_ROWS, WORDS_AT};
use ratatui::layout::Rect;
use std::collections::{HashMap, VecDeque};
use unicode_width::UnicodeWidthStr;

/// The narrowest and widest a machine's box is drawn.
pub const MIN_BOX_W: u16 = 36;
pub const MAX_BOX_W: u16 = 64;
/// Columns between two boxes of a layer.
pub const GAP_X: u16 = 3;
/// Columns a title takes besides its words: `╭─ ` before, ` ─╮` after.
const TITLE_FRAME: u16 = 6;
/// Columns a slot's row takes besides its words: the border, the inset,
/// the icon column and its gap before; a blank and the border after.
const SLOT_FRAME: u16 = 1 + WORDS_AT + 2;

/// The directions a wire leaves a cell in.
pub const UP: u8 = 1;
pub const DOWN: u8 = 2;
pub const LEFT: u8 = 4;
pub const RIGHT: u8 = 8;

/// A wire from a box to one an edge of the graph joins it to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wire {
    pub from: usize,
    pub to: usize,
    /// Its corners, from the first box's bottom border to the row right
    /// above the second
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
    /// inside the box's border
    pub slots: Vec<(usize, usize, Rect)>,
    /// What each slot of [`Self::slots`] does, wrapped to its rows
    pub details: Vec<Vec<String>>,
    pub wires: Vec<Wire>,
    /// Columns and rows of the whole graph
    pub size: (u16, u16),
}

impl GraphLayout {
    /// Lay `graph` out, its words measured as `texts` (one per machine,
    /// in its order), for a panel `width` columns wide.
    #[must_use]
    pub fn new(graph: &SwarmGraph, texts: &[BoxText], width: u16) -> Self {
        let layer = layer_of(graph);
        let layers = ordered_layers(graph, &layer);
        let mut routes = Routes::plan(graph, &layer, &layers);
        let gutters = routes.gutter_width();
        let widest = layers.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let box_w = box_width(texts);
        let content_w = span(widest, box_w).max(width.saturating_sub(gutters));
        routes.set_edge(content_w);
        let mut out = Self {
            boxes: vec![Rect::default(); graph.machines.len()],
            ..Self::default()
        };
        let centres = centres(&layers, graph.machines.len(), (content_w, box_w));
        let mut y = 0u16;
        for (at, row) in layers.iter().enumerate() {
            let tall = out.place_layer(graph, (row, texts), (content_w, box_w, y));
            y = y.saturating_add(tall);
            if at + 1 < layers.len() {
                let lanes = routes.lay(at, &centres, y);
                y = y.saturating_add(if lanes == 0 { 1 } else { lanes + 2 });
            }
        }
        out.wires = routes.wires(&out.boxes);
        out.layers = layers;
        out.size = (content_w.saturating_add(gutters), y);
        out
    }

    /// Place the boxes of layer `row`, centred across `content_w`, at
    /// row `y`, each slot as tall as its words `texts` ask; returns the
    /// layer's height.
    fn place_layer(
        &mut self,
        graph: &SwarmGraph,
        (row, texts): (&[usize], &[BoxText]),
        (content_w, box_w, y): (u16, u16, u16),
    ) -> u16 {
        let mut x = left_of(row.len(), (content_w, box_w));
        let mut tall = 0;
        for &machine in row {
            let count = graph
                .machines
                .get(machine)
                .map_or(1, |m| m.slots.len().max(1));
            let words = texts.get(machine).map_or(&[][..], |text| &text.slots[..]);
            let mut top = y.saturating_add(1);
            for slot in 0..count {
                if slot > 0 {
                    top = top.saturating_add(1);
                }
                let text = words.get(slot).cloned().unwrap_or_default();
                let detail = wrap(&text.detail, words_width(box_w, &text), DETAIL_ROWS);
                let rows = 1 + u16::from(text.status > 0) + to_u16(detail.len());
                let inner = Rect::new(x + 1, top, box_w.saturating_sub(2), rows);
                self.slots.push((machine, slot, inner));
                self.details.push(detail);
                top = top.saturating_add(rows);
            }
            let height = top.saturating_add(1).saturating_sub(y);
            if let Some(rect) = self.boxes.get_mut(machine) {
                *rect = Rect::new(x, y, box_w, height);
            }
            tall = tall.max(height);
            x = x.saturating_add(box_w + GAP_X);
        }
        tall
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

/// Each box's layer. The machines agents run on are walked breadth
/// first along the edges between them, from the machines nothing runs
/// into (the first when every one is), then from each machine the walk
/// left out. The pipeline's boxes come under them, a layer for each band
/// that holds one.
fn layer_of(graph: &SwarmGraph) -> Vec<usize> {
    let count = graph.machines.len();
    let walked = |m: usize| graph.machines[m].kind.holds_agents();
    let has_parent = |m: usize| (graph.edges.iter()).any(|&(from, to)| to == m && walked(from));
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
    let depth = layer.iter().flatten().max().map_or(0, |most| most + 1);
    let raw: Vec<usize> = (0..count)
        .map(|m| match band_of(graph.machines[m].kind) {
            Some(band) => depth + band,
            None => layer[m].unwrap_or(0),
        })
        .collect();
    // A band that holds no box leaves no empty layer.
    let mut used = raw.clone();
    used.sort_unstable();
    used.dedup();
    raw.iter()
        .map(|at| used.binary_search(at).unwrap_or(0))
        .collect()
}

/// The band of the pipeline a box of `kind` is in, from the top; `None`
/// for a machine agents run on.
const fn band_of(kind: MachineKind) -> Option<usize> {
    match kind {
        MachineKind::Local | MachineKind::Cloud => None,
        MachineKind::Branch => Some(0),
        MachineKind::Leaf => Some(1),
        MachineKind::Runner | MachineKind::Queue => Some(2),
        MachineKind::Target => Some(3),
    }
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
            let agents = graph.machines[to].kind.holds_agents();
            if from == machine && agents && layer[to].is_none() {
                layer[to] = Some(next);
                queue.push_back(to);
            }
        }
    }
}

/// The boxes of each layer, the first in the graph's order, each later
/// one by where its leftmost parent is in the layer above, then the
/// graph's order. Leaves, the runner and the target keep the graph's.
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
        let kept = |machine: usize| matches!(band_of(graph.machines[machine].kind), Some(band) if band > 0);
        if !layers[at].iter().copied().any(kept) {
            layers[at].sort_by_key(|&machine| (parent_at(machine), machine));
        }
    }
    layers
}

/// The column a layer of `count` boxes starts at, centred across
/// `content_w`.
fn left_of(count: usize, (content_w, box_w): (u16, u16)) -> u16 {
    content_w.saturating_sub(span(count, box_w)) / 2
}

/// The middle column of each of `count` boxes, by its index, before any
/// has its rows: a lane is laid from the columns of the layer under it.
fn centres(layers: &[Vec<usize>], count: usize, (content_w, box_w): (u16, u16)) -> Vec<u16> {
    let mut out = vec![0; count];
    for row in layers {
        let mut x = left_of(row.len(), (content_w, box_w));
        for &machine in row {
            if let Some(middle) = out.get_mut(machine) {
                *middle = centre(Rect::new(x, 0, box_w, 0));
            }
            x = x.saturating_add(box_w + GAP_X);
        }
    }
    out
}

/// The width every box is drawn at: the widest title or slot row of any
/// box asks, within [`MIN_BOX_W`] and [`MAX_BOX_W`].
fn box_width(texts: &[BoxText]) -> u16 {
    let slot_need = |slot: &SlotText| {
        let words = slot.head.max(slot.status).max(to_u16(slot.detail.width()));
        SLOT_FRAME.saturating_add(slot.indent).saturating_add(words)
    };
    let need = (texts.iter())
        .map(|text| {
            let slots = text.slots.iter().map(slot_need).max().unwrap_or(0);
            text.title.saturating_add(TITLE_FRAME).max(slots)
        })
        .max()
        .unwrap_or(0);
    need.clamp(MIN_BOX_W, MAX_BOX_W)
}

/// Columns a slot's words have in a box `box_w` wide.
#[must_use]
pub fn words_width(box_w: u16, text: &SlotText) -> u16 {
    box_w.saturating_sub(SLOT_FRAME.saturating_add(text.indent))
}

/// Columns `count` boxes `box_w` wide take, with the gaps between them.
fn span(count: usize, box_w: u16) -> u16 {
    let count = to_u16(count);
    let gaps = count.saturating_sub(1).saturating_mul(GAP_X);
    count.saturating_mul(box_w).saturating_add(gaps)
}

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
