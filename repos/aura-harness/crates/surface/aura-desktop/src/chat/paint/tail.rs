//! The live tail (`HostedChat::tail`): the working line, the running
//! thought's preview and the row that opens or folds the thought
//! (`HostedChat::thought`).
//!
//! The tail is the conversation's last element: it starts a gap under
//! the conversation's last block and scrolls with it, as the grid lays
//! it out (`aura-ui-terminal/src/renderer/chat_panel/rows.rs`). Scrolled
//! up so far that the last block is below the body, the tail is too and
//! is not painted; it is never held on the body's bottom over the
//! history. Following the end, the runway keeps room for it
//! (`paint::runway_of`).
//!
//! It is painted in cells, out of the blocks' spots, so where it went and
//! its clickable rows are kept here, for the pointer: the working line,
//! which opens or folds the running tool call while one runs
//! (`HostedChat::tool`), and the thought's row.

use super::super::block::Pen;
use super::super::hits::ChatHit;
use super::super::look::Spacing;
use crate::geom::Point;
use crate::scene::Layers;
use aura_ui_terminal::view::chat::HostedChat;

/// The tail's height in pixels, a cell row per line.
#[allow(clippy::cast_precision_loss)]
pub(super) fn height(view: &HostedChat, space: Spacing) -> f32 {
    view.tail.len() as f32 * space.cell_h
}

/// Where `view`'s tail starts: a `gap` under the conversation's last
/// block when it is the last of `placed`, which end at `end`; a gap under
/// the body's `top` in a chat of no blocks. `None` while the last block
/// is not placed: it and the tail under it are off the screen.
pub(super) fn start(
    view: &HostedChat,
    (placed, end): (&[(u64, f32)], Option<f32>),
    top: f32,
    gap: f32,
) -> Option<f32> {
    let Some(last) = view.doc.blocks.last() else {
        return Some(top + gap);
    };
    let last_placed = placed.last().is_some_and(|(id, _)| *id == last.id);
    end.filter(|_| last_placed).map(|end| end + gap)
}

/// Paint `view`'s tail with `pen` into `drawn` from `start`, when it
/// starts above the body's `bottom`, and return where it went. Rows past
/// the bottom are cut with the blocks'.
pub(super) fn paint(
    pen: &mut Pen<'_>,
    view: &HostedChat,
    (start, bottom): (Option<f32>, f32),
    drawn: &mut Layers,
) -> TailPainted {
    let Some(top) = start.filter(|top| !view.tail.is_empty() && *top < bottom) else {
        return TailPainted::default();
    };
    let height = pen.mono(&view.tail, top, drawn);
    let (column, cell) = ((pen.left, pen.width), pen.space.cell_h);
    let thought = (view.thought).map(|row| (row.row, ChatHit::Thought { block: row.block }));
    let tool = (view.tool).map(|row| (row.row, ChatHit::RunningTool { block: row.block }));
    TailPainted {
        band: Some((top, top + height)),
        thought: TailSpot::of(thought, column, top, cell),
        tool: TailSpot::of(tool, column, top, cell),
    }
}

/// The tail as last painted: the band it took and its clickable rows.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct TailPainted {
    /// Its top and bottom in the window; `None` when it was not painted.
    /// Only tests read it, to see where the tail went.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) band: Option<(f32, f32)>,
    /// The row that opens or folds the running thought
    pub(super) thought: TailSpot,
    /// The working line while a tool call runs, which opens or folds it
    pub(super) tool: TailSpot,
}

impl TailPainted {
    /// What of the tail is at `at`, in the window.
    pub(super) fn hit(&self, at: Point) -> Option<ChatHit> {
        self.thought.hit(at).or_else(|| self.tool.hit(at))
    }
}

/// A clickable row of the tail as last painted: its left, top, right and
/// bottom in the window, and what a click on it asks.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct TailSpot(Option<([f32; 4], ChatHit)>);

impl TailSpot {
    /// Row `row` of a tail painted from `tail_top` in rows `cell` pixels
    /// tall across the text column from `left`, `width` pixels wide, that
    /// gives `hit`; nothing when there is no such row.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn of(
        row: Option<(usize, ChatHit)>,
        (left, width): (f32, f32),
        tail_top: f32,
        cell: f32,
    ) -> Self {
        Self(row.map(|(row, hit)| {
            let top = tail_top + row as f32 * cell;
            ([left, top, left + width, top + cell], hit)
        }))
    }

    /// What the row gives at `at`, in the window, when it is there.
    pub(super) fn hit(self, at: Point) -> Option<ChatHit> {
        let ([x0, y0, x1, y1], hit) = self.0?;
        ((x0..x1).contains(&at.x) && (y0..y1).contains(&at.y)).then_some(hit)
    }

    /// A point on the row, a cell in from its left, when it was painted.
    #[cfg(test)]
    pub(super) fn point(self) -> Option<Point> {
        let ([x0, y0, _, y1], _) = self.0?;
        Some(Point::new(x0 + 4.0, (y0 + y1) / 2.0))
    }
}
