//! Snapping a dragged node to the others, and the guides that show it.
//!
//! # Design
//!
//! - **Lines.** A card has three lines on each axis: its start (left or
//!   top), its centre and its end (right or bottom).
//! - **Pairs.** A dragged card snaps edge to edge (its start or end to
//!   another card's start or end, so it lines up with it or sits flush
//!   beside, above or below it) and centre to centre. Every card is
//!   [`NODE_W`] by [`NODE_H`] on whole cells, so each pair lands it on
//!   whole cells and a snapped drop is exactly where it was drawn. A
//!   centre to an edge would land on half a cell and is left out.
//! - **Reach.** [`SNAP_REACH`] is measured on screen, in rows, a column
//!   worth half a row as in `pick.rs`: one column across and half a row
//!   down, the same at every zoom. In canvas cells it is that over the
//!   zoom.
//! - **Choice.** Each axis snaps on its own, to the nearest line within
//!   reach; on a tie the node first in the graph wins, then the pairs in
//!   the order above, so the same drag always snaps the same way.
//! - **Candidates.** Only the other cards in view, found through the
//!   index's buckets, so a snap costs what is on screen.
//! - **Guides.** Once snapped, a [`Guide`] runs along each line the card
//!   shares with another, across it and every card on that line. When the
//!   centres line up, so do both edges of cards of one size: only the
//!   centre's guide is kept on that axis, rather than three lines.
//!
//! Nothing snaps, and no guide shows, outside the reach. Guides for equal
//! spacing are not drawn.

use super::index::Index;
use super::pick::COLUMN;
use super::route::Frame;
use super::view::{View, MIN_ZOOM, NODE_H, NODE_W};

/// How near, on screen in rows, a card's line snaps to another's.
pub const SNAP_REACH: f32 = 0.5;

/// Slack for lines that meet exactly, given in whole cells.
const SLACK: f32 = 1e-3;

/// A line a dragged card shares with others, to draw while it is held.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    /// Up and down the canvas, at a column; else across it, at a row
    pub vertical: bool,
    /// Where the line is, in canvas cells: a border's outer side or a
    /// card's centre
    pub line: f32,
    /// The canvas column (vertical) or row it runs in, for a terminal:
    /// the border's own cells, or the middle one
    pub cell: u16,
    /// Where it starts and ends along its length, in canvas cells: from
    /// the first card on it to the end of the last
    pub from: f32,
    pub to: f32,
}

/// Where a dragged card goes after snapping, and the guides it shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snap {
    /// The card's corner, in canvas cells
    pub pos: (f32, f32),
    pub guides: Vec<Guide>,
}

/// One of a card's lines on an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Start,
    Centre,
    End,
}

/// The pairs that snap, the dragged card's line first.
const PAIRS: [(Line, Line); 5] = [
    (Line::Start, Line::Start),
    (Line::Centre, Line::Centre),
    (Line::End, Line::End),
    (Line::Start, Line::End),
    (Line::End, Line::Start),
];

/// A card's extent on one axis.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: f32,
    size: f32,
}

impl Span {
    fn at(self, line: Line) -> f32 {
        self.start + self.offset(line)
    }

    /// How far `line` is from the start.
    fn offset(self, line: Line) -> f32 {
        match line {
            Line::Start => 0.0,
            Line::Centre => self.size / 2.0,
            Line::End => self.size,
        }
    }

    fn end(self) -> f32 {
        self.start + self.size
    }

    /// The cell a line is drawn in: a border's own, or the middle one.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn cell(self, line: Line) -> u16 {
        let at = match line {
            Line::Start | Line::Centre => self.at(line),
            Line::End => self.end() - 1.0,
        };
        at.floor().clamp(0.0, f32::from(u16::MAX)) as u16
    }
}

/// A card's spans: along the axis, then across it.
fn spans(frame: Frame, vertical: bool) -> (Span, Span) {
    let x = Span {
        start: frame.x,
        size: frame.width,
    };
    let y = Span {
        start: frame.y,
        size: frame.height,
    };
    if vertical {
        (x, y)
    } else {
        (y, x)
    }
}

/// Snap node `moving`, its corner at `pos`, to the other cards in
/// `view`, and the guides it then shows. The corner stays on the canvas.
#[must_use]
pub fn snap(index: &Index, view: &View, moving: usize, pos: (f32, f32)) -> Snap {
    let others: Vec<Frame> = index
        .nodes_in(view.visible())
        .into_iter()
        .filter(|&node| node != moving)
        .filter_map(|node| index.rect(node).map(Frame::from))
        .collect();
    let zoom = view.zoom.max(MIN_ZOOM);
    let card = Frame::node(pos);
    let x = nearest(
        spans(card, true).0,
        &others,
        true,
        SNAP_REACH / COLUMN / zoom,
    );
    let y = nearest(spans(card, false).0, &others, false, SNAP_REACH / zoom);
    let pos = (
        x.clamp(0.0, f32::from(u16::MAX - NODE_W)),
        y.clamp(0.0, f32::from(u16::MAX - NODE_H)),
    );
    let card = Frame::node(pos);
    let mut guides = guides_on(card, &others, true);
    guides.extend(guides_on(card, &others, false));
    Snap { pos, guides }
}

/// Where `mine` starts on the axis once its nearest line within `reach`
/// of the other cards' is on theirs; where it is when none is. A snapped
/// start is worked out from the other card's line, so it is exactly the
/// whole cell that line gives.
fn nearest(mine: Span, others: &[Frame], vertical: bool, reach: f32) -> f32 {
    let mut best: Option<(f32, f32)> = None;
    for other in others {
        let theirs = spans(*other, vertical).0;
        for (m, t) in PAIRS {
            let off = (theirs.at(t) - mine.at(m)).abs();
            let nearer = best.is_none_or(|(least, _)| off < least);
            if off <= reach + SLACK && nearer {
                best = Some((off, theirs.at(t) - mine.offset(m)));
            }
        }
    }
    best.map_or(mine.start, |(_, start)| start)
}

/// The guides of `card` on one axis: one per line it shares with others,
/// or only the centre's when the centres line up.
fn guides_on(card: Frame, others: &[Frame], vertical: bool) -> Vec<Guide> {
    let (mine, across) = spans(card, vertical);
    let shared = |line: Line| -> Vec<Span> {
        others
            .iter()
            .map(|other| spans(*other, vertical))
            .filter(|(theirs, _)| {
                PAIRS
                    .iter()
                    .any(|&(m, t)| m == line && (mine.at(m) - theirs.at(t)).abs() < SLACK)
            })
            .map(|(_, theirs_across)| theirs_across)
            .collect()
    };
    let centre = shared(Line::Centre);
    let lines: Vec<(Line, Vec<Span>)> = if centre.is_empty() {
        vec![
            (Line::Start, shared(Line::Start)),
            (Line::End, shared(Line::End)),
        ]
    } else {
        vec![(Line::Centre, centre)]
    };
    lines
        .into_iter()
        .filter(|(_, on)| !on.is_empty())
        .map(|(line, on)| Guide {
            vertical,
            line: mine.at(line),
            cell: mine.cell(line),
            from: on.iter().fold(across.start, |low, s| low.min(s.start)),
            to: on.iter().fold(across.end(), |high, s| high.max(s.end())),
        })
        .collect()
}
