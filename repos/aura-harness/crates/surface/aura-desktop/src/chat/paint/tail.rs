//! The tail's row that opens or folds the running thought
//! (`HostedChat::thought`): where it was painted, for the pointer. The
//! tail is painted in cells under the last block, out of the blocks'
//! spots, so its one clickable row is kept here.

use super::super::block::Pen;
use super::super::hits::ChatHit;
use crate::geom::Point;
use crate::scene::Layers;
use aura_ui_terminal::view::chat::HostedChat;

/// Paint `view`'s tail with `pen` from `tail_top` into `drawn`, and
/// return where its thought toggle row went.
pub(super) fn paint(
    pen: &mut Pen<'_>,
    view: &HostedChat,
    tail_top: f32,
    drawn: &mut Layers,
) -> ThoughtSpot {
    pen.mono(&view.tail, tail_top, drawn);
    ThoughtSpot::of(view, (pen.left, pen.width), tail_top, pen.space.cell_h)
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
