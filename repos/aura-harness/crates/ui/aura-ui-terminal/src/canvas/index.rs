//! What is where on the canvas: each node's rectangle and each edge's
//! route, bucketed so that hit-testing and finding what is on screen look
//! only at nearby buckets. A graph of thousands of nodes costs what is
//! visible, not what is there.
//!
//! The index is built from the graph; an edit that moves, adds or removes
//! a node or an edge builds it again ([`Index::new`] is linear).

use super::graph::Graph;
use super::route::{route, Route};
use super::view::CanvasRect;
use std::collections::{BTreeSet, HashMap};

/// A bucket's width, in canvas cells.
const BUCKET_W: u16 = 32;
/// A bucket's height, in canvas cells.
const BUCKET_H: u16 = 16;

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
            ..Self::default()
        };
        for (i, rect) in rects.iter().enumerate() {
            for bucket in buckets(*rect) {
                index.nodes.entry(bucket).or_default().push(i);
            }
        }
        for (i, edge) in graph.edges.iter().enumerate() {
            let (Some(from), Some(to)) = (graph.index_of(&edge.from), graph.index_of(&edge.to))
            else {
                index.routes.push(Route::default());
                continue;
            };
            let path = route(rects[from], rects[to]);
            for bucket in path
                .cells()
                .flat_map(|cell| buckets(CanvasRect::node(cell).at_cell()))
            {
                let list = index.edges.entry(bucket).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
            index.routes.push(path);
        }
        index.rects = rects;
        index.in_pins = graph.nodes.iter().map(|n| !n.is_ignition()).collect();
        index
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
