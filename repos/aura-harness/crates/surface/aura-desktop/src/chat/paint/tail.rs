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
//! its one clickable row are kept here, for the pointer.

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
    TailPainted {
        band: Some((top, top + height)),
        thought: ThoughtSpot::of(view, (pen.left, pen.width), top, pen.space.cell_h),
    }
}

/// The tail as last painted: the band it took and its thought's row.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct TailPainted {
    /// Its top and bottom in the window; `None` when it was not painted.
    /// Only tests read it, to see where the tail went.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) band: Option<(f32, f32)>,
    /// The row that opens or folds the running thought
    pub(super) thought: ThoughtSpot,
}

/// The thought's toggle row as last painted: its left, top, right and
/// bottom in the window, and the block it opens or folds.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct ThoughtSpot(Option<([f32; 4], u64)>);

impl ThoughtSpot {
    /// The toggle row of `view`'s tail, painted from `tail_top` in rows
    /// `row` pixels tall across the text column from `left`, `width`
    /// pixels wide.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn of(
        view: &HostedChat,
        (left, width): (f32, f32),
        tail_top: f32,
        row: f32,
    ) -> Self {
        Self(view.thought.map(|thought| {
            let top = tail_top + thought.row as f32 * row;
            ([left, top, left + width, top + row], thought.block)
        }))
    }

    /// The toggle at `at`, in the window, when the row is there.
    pub(super) fn hit(self, at: Point) -> Option<ChatHit> {
        let ([x0, y0, x1, y1], block) = self.0?;
        ((x0..x1).contains(&at.x) && (y0..y1).contains(&at.y)).then_some(ChatHit::Thought { block })
    }

    /// A point on the row, a cell in from its left, when it was painted.
    #[cfg(test)]
    pub(super) fn point(self) -> Option<Point> {
        let ([x0, y0, _, y1], _) = self.0?;
        Some(Point::new(x0 + 4.0, (y0 + y1) / 2.0))
    }
}
