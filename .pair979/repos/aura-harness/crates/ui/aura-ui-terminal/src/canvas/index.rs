//! What is where on the canvas: each node's rectangle and each edge's
//! route, bucketed so that hit-testing and finding what is on screen look
//! only at nearby buckets. A graph of thousands of nodes costs what is
//! visible, not what is there.
//!
//! The index is built from the graph; an edit that moves, adds or removes
//! a node or an edge builds it again ([`Index::new`] is linear). While a
//! node is dragged, [`Index::move_node`] moves just it and re-routes just
//! its edges, so they follow it live at the cost of what it touches.
//!
//! Tests measure that cost by the bucket entries the index reads or
//! writes (`work`, compiled into tests only), which a loaded machine does
//! not change, rather than by the clock.

use super::graph::Graph;
use super::route::{route, Route};
use super::view::CanvasRect;
use std::collections::{BTreeSet, HashMap};

/// A bucket's width, in canvas cells.
const BUCKET_W: u16 = 32;
/// A bucket's height, in canvas cells.
const BUCKET_H: u16 = 16;

#[cfg(test)]
thread_local! {
    /// The bucket entries this thread's indexes have read or written.
    static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count `entries` bucket entries read or written, for tests.
#[cfg(test)]
fn touched(entries: usize) {
    WORK.with(|work| work.set(work.get().saturating_add(entries)));
}

#[cfg(not(test))]
const fn touched(_entries: usize) {}

/// The bucket entries this thread's indexes have read or written so
/// far: what tests measure an operation's cost by.
#[cfg(test)]
pub(crate) fn work() -> usize {
    WORK.with(std::cell::Cell::get)
}

/// What a canvas cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Node `index`'s body
    Node(usize),
    /// Node `index`'s out-pin, on its right border's middle row, where
    /// edges start
    Port(usize),
    /// Node `index`'s in-pin, on its left border's middle row, where
    /// edges end
    InPort(usize),
    /// Edge `index`
    Edge(usize),
}

/// The nodes' rectangles and the edges' routes, by bucket.
#[derive(Debug, Clone, Default)]
pub struct Index {
    rects: Vec<CanvasRect>,
    routes: Vec<Route>,
    /// Whether each node has an in-pin: all but the ignition
    in_pins: Vec<bool>,
    /// Each edge's source and target node, when both are in the graph
    ends: Vec<Option<(usize, usize)>>,
    /// Each node's edges, in or out
    node_edges: Vec<Vec<usize>>,
    nodes: HashMap<(u16, u16), Vec<usize>>,
    edges: HashMap<(u16, u16), Vec<usize>>,
    bounds: CanvasRect,
}

/// The buckets `rect` covers.
fn buckets(rect: CanvasRect) -> impl Iterator<Item = (u16, u16)> {
    let (x0, x1) = (rect.x / BUCKET_W, rect.right().saturating_sub(1) / BUCKET_W);
    let (y0, y1) = (
        rect.y / BUCKET_H,
        rect.bottom().saturating_sub(1) / BUCKET_H,
    );
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

impl Index {
    /// The index of `graph`.
    #[must_use]
    pub fn new(graph: &Graph) -> Self {
        let rects: Vec<CanvasRect> = graph.nodes.iter().map(|n| CanvasRect::node(n.at)).collect();
        let mut index = Self {
            bounds: bounds(&rects),
            node_edges: vec![Vec::new(); rects.len()],
            ..Self::default()
        };
        for (i, rect) in rects.iter().enumerate() {
            for bucket in buckets(*rect) {
                touched(1);
                index.nodes.entry(bucket).or_default().push(i);
            }
        }
        // By id once, so the edges find their nodes in linear time.
        let by_id: HashMap<&str, usize> = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.as_str(), i))
            .collect();
        for edge in &graph.edges {
            let from = by_id.get(edge.from.as_str()).copied();
            let to = by_id.get(edge.to.as_str()).copied();
            index.ends.push(from.zip(to));
        }
        index.rects = rects;
        for edge in 0..index.ends.len() {
            index.routes.push(Route::default());
            index.place_edge(edge);
        }
        index.in_pins = graph.nodes.iter().map(|n| !n.is_ignition()).collect();
        index
    }

    /// Move node `node`'s rectangle to have its corner at `at`, as a drag
    /// shows it before the drop: it changes buckets, its edges are routed
    /// again and the bounds grow to hold it. It costs the node's buckets
    /// and its edges' routes, not the graph's.
    pub fn move_node(&mut self, node: usize, at: (u16, u16)) {
        let Some(&old) = self.rects.get(node) else {
            return;
        };
        let rect = CanvasRect::node(at);
        if rect == old {
            return;
        }
        for bucket in buckets(old) {
            if let Some(list) = self.nodes.get_mut(&bucket) {
                touched(list.len());
                list.retain(|&i| i != node);
            }
        }
        for bucket in buckets(rect) {
            touched(1);
            self.nodes.entry(bucket).or_default().push(node);
        }
        self.rects[node] = rect;
        self.bounds = bounds(&[self.bounds, rect]);
        let edges = self.node_edges.get(node).cloned().unwrap_or_default();
        for edge in edges {
            self.unplace_edge(edge);
            self.place_edge(edge);
        }
    }

    /// Route edge `edge` between its nodes' rectangles and bucket it;
    /// one whose nodes are missing has an empty route.
    fn place_edge(&mut self, edge: usize) {
        let Some((from, to)) = self.ends.get(edge).copied().flatten() else {
            return;
        };
        let path = route(self.rects[from], self.rects[to]);
        for bucket in path
            .cells()
            .flat_map(|cell| buckets(CanvasRect::node(cell).at_cell()))
        {
            touched(1);
            let list = self.edges.entry(bucket).or_default();
            if list.last() != Some(&edge) {
                list.push(edge);
            }
        }
        for node in [from, to] {
            let list = &mut self.node_edges[node];
            touched(list.len());
            if !list.contains(&edge) {
                list.push(edge);
            }
        }
        self.routes[edge] = path;
    }

    /// Take edge `edge` out of the buckets its route is in.
    fn unplace_edge(&mut self, edge: usize) {
        let Some(path) = self.routes.get(edge) else {
            return;
        };
        let cells: BTreeSet<(u16, u16)> = path
            .cells()
            .flat_map(|cell| buckets(CanvasRect::node(cell).at_cell()))
            .collect();
        for bucket in cells {
            if let Some(list) = self.edges.get_mut(&bucket) {
                touched(list.len());
                list.retain(|&i| i != edge);
            }
        }
    }

    /// The edges that start or end at node `node`.
    #[must_use]
    pub fn edges_of(&self, node: usize) -> &[usize] {
        self.node_edges.get(node).map_or(&[], Vec::as_slice)
    }

    /// The nodes edge `edge` runs from and to.
    #[must_use]
    pub fn ends(&self, edge: usize) -> Option<(usize, usize)> {
        self.ends.get(edge).copied().flatten()
    }

    /// Node `index`'s rectangle.
    #[must_use]
    pub fn rect(&self, index: usize) -> Option<CanvasRect> {
        self.rects.get(index).copied()
    }

    /// Whether node `index` has an in-pin: every node but the ignition,
    /// which nothing leads into.
    #[must_use]
    pub fn has_in_pin(&self, index: usize) -> bool {
        self.in_pins.get(index).copied().unwrap_or(false)
    }

    /// Edge `index`'s route.
    #[must_use]
    pub fn route(&self, index: usize) -> Option<&Route> {
        self.routes.get(index)
    }

    /// The rectangle holding every node.
    #[must_use]
    pub const fn bounds(&self) -> CanvasRect {
        self.bounds
    }

    /// The nodes that share a cell with `area`, in index order.
    #[must_use]
    pub fn nodes_in(&self, area: CanvasRect) -> Vec<usize> {
        let found: BTreeSet<usize> = buckets(area)
            .filter_map(|bucket| self.nodes.get(&bucket))
            .inspect(|list| touched(list.len()))
            .flatten()
            .copied()
            .filter(|&i| self.rects[i].overlaps(&area))
            .collect();
        found.into_iter().collect()
    }

    /// The edges whose route passes through `area`, in index order.
    #[must_use]
    pub fn edges_in(&self, area: CanvasRect) -> Vec<usize> {
        let found: BTreeSet<usize> = buckets(area)
            .filter_map(|bucket| self.edges.get(&bucket))
            .inspect(|list| touched(list.len()))
            .flatten()
            .copied()
            .filter(|&i| self.routes[i].cells().any(|cell| area.contains(cell)))
            .collect();
        found.into_iter().collect()
    }

    /// What is exactly at canvas cell `at`: a node's pins, a node, then an
    /// edge. Nodes drawn later are on top. The pointer picks with some
    /// reach instead ([`Index::pick`]).
    #[must_use]
    pub fn hit(&self, at: (u16, u16)) -> Option<Hit> {
        let cell = CanvasRect {
            x: at.0,
            y: at.1,
            width: 1,
            height: 1,
        };
        if let Some(&node) = self.nodes_in(cell).last() {
            let rect = self.rects[node];
            let middle = at.1 == rect.y + rect.height / 2;
            return Some(match (middle, at.0) {
                (true, x) if x + 1 == rect.right() => Hit::Port(node),
                (true, x) if x == rect.x => Hit::InPort(node),
                _ => Hit::Node(node),
            });
        }
        self.edges_in(cell).first().map(|&edge| Hit::Edge(edge))
    }

    /// Node `index`'s out-pin and in-pin cells.
    #[must_use]
    pub fn pins(&self, index: usize) -> Option<((u16, u16), (u16, u16))> {
        let rect = self.rect(index)?;
        let middle = rect.y + rect.height / 2;
        Some(((rect.right().saturating_sub(1), middle), (rect.x, middle)))
    }
}

/// The rectangle holding all of `rects`.
fn bounds(rects: &[CanvasRect]) -> CanvasRect {
    let Some(first) = rects.first() else {
        return CanvasRect::default();
    };
    let fold = rects.iter().fold(
        (first.x, first.y, first.right(), first.bottom()),
        |(x0, y0, x1, y1), r| {
            (
                x0.min(r.x),
                y0.min(r.y),
                x1.max(r.right()),
                y1.max(r.bottom()),
            )
        },
    );
    CanvasRect {
        x: fold.0,
        y: fold.1,
        width: fold.2 - fold.0,
        height: fold.3 - fold.1,
    }
}

impl CanvasRect {
    /// The one cell at this rectangle's top left.
    const fn at_cell(self) -> Self {
        Self {
            width: 1,
            height: 1,
            ..self
        }
    }
}
