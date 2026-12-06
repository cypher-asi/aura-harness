//! The wires of SWARM's graph: which edges are wired, the lane each runs
//! along in the gap under its layer, and its corners.
//!
//! An edge to the next layer goes down from its box's bottom border to a
//! lane in the gap between the two layers, along the lane, and down to
//! above the box it goes to. Boxes that go to the same boxes share a lane
//! (every leaf into the root), and lanes that keep clear of each other
//! share a row of the gap. An edge that skips layers (a branch whose
//! entry runs alone, past the leaves) leaves along a lane to a gutter
//! right of every box, runs down it, and comes back along a lane above
//! the box it goes to.
//!
//! # Invariants
//!
//! - Only an edge to a later layer is wired; one that goes up, or stays
//!   in its layer, is left to the slots.
//! - A wire runs along rows of the gaps between layers and down the
//!   gutter only: never through a box.
//! - Each box that skipping edges go to has a gutter column of its own.

use super::layout::Wire;
use super::model::SwarmGraph;
use ratatui::layout::Rect;

/// What a lane joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    /// Boxes of the layer above to boxes of the layer below
    Near,
    /// Boxes of the layer above to this gutter
    Out(usize),
    /// This gutter to the box it is for, in the layer below
    In(usize),
}

/// A row's worth of wire in the gap under a layer.
#[derive(Debug, Clone)]
struct Lane {
    /// The layer it is under
    gap: usize,
    run: Run,
    from: Vec<usize>,
    to: Vec<usize>,
    /// Its row, once its gap is laid
    y: u16,
}

/// The lanes of a graph.
#[derive(Debug, Default)]
pub(super) struct Routes {
    lanes: Vec<Lane>,
    /// The boxes skipping edges go to, each with a gutter column, in the
    /// order of their columns
    gutters: Vec<usize>,
    /// The column right of every box
    edge: u16,
}

impl Routes {
    /// The lanes of `graph`, whose box `m` is in layer `layer[m]` and
    /// whose layers are `layers`, each left to right.
    pub(super) fn plan(graph: &SwarmGraph, layer: &[usize], layers: &[Vec<usize>]) -> Self {
        let mut routes = Self::default();
        let layer_of = |machine: usize| layer.get(machine).copied().unwrap_or(0);
        for (gap, row) in layers.iter().enumerate() {
            for &from in row {
                let below = |wanted: bool| {
                    (graph.edges.iter())
                        .filter(move |&&(parent, child)| {
                            parent == from
                                && layer_of(child) > gap
                                && (layer_of(child) == gap + 1) == wanted
                        })
                        .map(|&(_, child)| child)
                };
                let near: Vec<usize> = below(true).collect();
                if !near.is_empty() {
                    routes.join_near(gap, from, near);
                }
                for to in below(false) {
                    routes.join_far(gap, from, (to, layer_of(to)));
                }
            }
        }
        routes
    }

    /// Wire `from`, in the layer over gap `gap`, to the boxes `to` of the
    /// next: along the lane of the boxes that go to the same, else one of
    /// its own.
    fn join_near(&mut self, gap: usize, from: usize, to: Vec<usize>) {
        let mut key = to.clone();
        key.sort_unstable();
        let shared = self.lanes.iter_mut().find(|lane| {
            let mut known = lane.to.clone();
            known.sort_unstable();
            lane.gap == gap && lane.run == Run::Near && known == key
        });
        match shared {
            Some(lane) => lane.from.push(from),
            None => self.push(gap, Run::Near, (vec![from], to)),
        }
    }

    /// Wire `from`, in the layer over gap `gap`, to `to` in layer
    /// `to_layer`, further down than the next: out to the gutter of `to`,
    /// and back in above it.
    fn join_far(&mut self, gap: usize, from: usize, (to, to_layer): (usize, usize)) {
        let known = self.gutters.iter().position(|&target| target == to);
        let gutter = known.unwrap_or_else(|| {
            self.gutters.push(to);
            self.gutters.len() - 1
        });
        let out =
            (self.lanes.iter_mut()).find(|lane| lane.gap == gap && lane.run == Run::Out(gutter));
        match out {
            Some(lane) => lane.from.push(from),
            None => self.push(gap, Run::Out(gutter), (vec![from], Vec::new())),
        }
        let arrives = to_layer.saturating_sub(1);
        let run = Run::In(gutter);
        if !self.lanes.iter().any(|lane| lane.run == run) {
            self.push(arrives, run, (Vec::new(), vec![to]));
        }
    }

    fn push(&mut self, gap: usize, run: Run, (from, to): (Vec<usize>, Vec<usize>)) {
        self.lanes.push(Lane {
            gap,
            run,
            from,
            to,
            y: 0,
        });
    }

    /// Columns the gutters take right of the boxes: one each, and one
    /// between them and the boxes.
    pub(super) fn gutter_width(&self) -> u16 {
        if self.gutters.is_empty() {
            0
        } else {
            to_u16(self.gutters.len()).saturating_add(1)
        }
    }

    /// The boxes end before column `edge`: the gutters start after it.
    pub(super) const fn set_edge(&mut self, edge: u16) {
        self.edge = edge;
    }

    /// The column of gutter `gutter`.
    fn gutter_x(&self, gutter: usize) -> u16 {
        self.edge.saturating_add(1 + to_u16(gutter))
    }

    /// Give the lanes of the gap under layer `gap` their rows, from the
    /// row after `top` (the first row under the layer's boxes) down:
    /// each lane the first row where it keeps a column clear of every
    /// lane already there. `centre` is each box's middle column. Returns
    /// how many rows the lanes take.
    pub(super) fn lay(&mut self, gap: usize, centre: &[u16], top: u16) -> u16 {
        let mut rows: Vec<Vec<(u16, u16)>> = Vec::new();
        for at in 0..self.lanes.len() {
            if self.lanes[at].gap != gap {
                continue;
            }
            let (left, right) = self.reach(&self.lanes[at], centre);
            let clear = |taken: &Vec<(u16, u16)>| {
                (taken.iter())
                    .all(|&(l, r)| right.saturating_add(1) < l || r.saturating_add(1) < left)
            };
            let row = rows.iter().position(clear).unwrap_or_else(|| {
                rows.push(Vec::new());
                rows.len() - 1
            });
            rows[row].push((left, right));
            self.lanes[at].y = top.saturating_add(1 + to_u16(row));
        }
        to_u16(rows.len())
    }

    /// The leftmost and rightmost columns `lane` runs through.
    fn reach(&self, lane: &Lane, centre: &[u16]) -> (u16, u16) {
        let ends = (lane.from.iter().chain(&lane.to)).filter_map(|&machine| centre.get(machine));
        let gutter = match lane.run {
            Run::Near => None,
            Run::Out(gutter) | Run::In(gutter) => Some(self.gutter_x(gutter)),
        };
        let columns = || ends.clone().copied().chain(gutter);
        (columns().min().unwrap_or(0), columns().max().unwrap_or(0))
    }

    /// Every wire with its corners, the boxes placed at `boxes`: gap by
    /// gap, lane by lane, each box above to each below.
    pub(super) fn wires(&self, boxes: &[Rect]) -> Vec<Wire> {
        let mut wires = Vec::new();
        let gaps = self
            .lanes
            .iter()
            .map(|lane| lane.gap + 1)
            .max()
            .unwrap_or(0);
        for gap in 0..gaps {
            for lane in self.lanes.iter().filter(|lane| lane.gap == gap) {
                match lane.run {
                    Run::Near => {
                        for (&from, &to) in (lane.from.iter())
                            .flat_map(|from| lane.to.iter().map(move |to| (from, to)))
                        {
                            wires.extend(wire(boxes, (from, to), &[lane.y]));
                        }
                    }
                    Run::Out(gutter) => {
                        let back = (self.lanes.iter()).find(|lane| lane.run == Run::In(gutter));
                        let (Some(back), Some(&to)) = (back, self.gutters.get(gutter)) else {
                            continue;
                        };
                        let via = [lane.y, self.gutter_x(gutter), back.y];
                        for &from in &lane.from {
                            wires.extend(wire(boxes, (from, to), &via));
                        }
                    }
                    Run::In(_) => {}
                }
            }
        }
        wires
    }
}

/// The wire from box `from`'s bottom border to above box `to`: along the
/// lane at row `via[0]`, or out along it to the gutter at column
/// `via[1]`, down, and back along the lane at row `via[2]`.
fn wire(boxes: &[Rect], (from, to): (usize, usize), via: &[u16]) -> Option<Wire> {
    let (above, below) = (boxes.get(from)?, boxes.get(to)?);
    let (px, py) = (centre(*above), above.bottom().saturating_sub(1));
    let (cx, cy) = (centre(*below), below.y.saturating_sub(1));
    let corners = match *via {
        [lane] => vec![(px, py), (px, lane), (cx, lane), (cx, cy)],
        [out, gutter, back] => vec![
            (px, py),
            (px, out),
            (gutter, out),
            (gutter, back),
            (cx, back),
            (cx, cy),
        ],
        _ => return None,
    };
    let mut points: Vec<(u16, u16)> = Vec::with_capacity(corners.len());
    for point in corners {
        if points.last() != Some(&point) {
            points.push(point);
        }
    }
    Some(Wire { from, to, points })
}

/// The column in the middle of `rect`.
pub(super) const fn centre(rect: Rect) -> u16 {
    rect.x + rect.width / 2
}

fn to_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}
