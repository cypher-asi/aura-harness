//! The chat riding on a drawer under it while the drawer opens or
//! closes.
//!
//! The App lays the chat out at the drawer's new size the moment it is
//! clicked, so the chat's body is already as tall as it will be once the
//! fold is over. The drawer's top border, the row under the body, is
//! moved by the fold from where it was painted to where it is now
//! ([`crate::paint::Fold`]). While it moves, the chat's bottom edge is
//! that border as drawn this frame ([`BodyEdge`]): the chat is cut there,
//! and shown down to it when it is lower than the body's cells.
//!
//! The conversation moves as far as it moved between the frame before
//! the click and its place now, its travel: the top of the last block
//! both frames show, then and now. It is drawn that far back from its
//! place, less and less with the fold, so it starts exactly where it was
//! and ends where it rests. A chat at its end moves as far as the border
//! does, so its newest message keeps right above the drawer the whole
//! way; one held at the top, or shorter than the body, does not move at
//! all. The travel is measured once a fold, on its first frame, so a
//! frame laid out twice keeps it.

use super::super::look::Spacing;
use super::super::rims::Rims;
use super::super::scroll::{place, Scroll};
use super::ChatCanvas;
use aura_ui::design::FoldMotion;
use aura_ui_terminal::view::chat::{ChatBlock, HostedChat};
use std::sync::Arc;

/// Where the row under the chat's body is drawn this frame, while a fold
/// moves it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyEdge {
    /// The fold moving it
    pub motion: FoldMotion,
    /// Pixels lower than its row it is drawn, higher when negative
    pub by: i32,
    /// How much of the way back to where it was the fold still is: 1 as
    /// the click lands, 0 once it is over
    pub ahead: f32,
}

/// The fold the chat rides on, and how far the chat travels with it.
pub(super) type Travel = Option<(FoldMotion, f32)>;

/// Blocks on screen with the top of each, in order.
type Placed = Vec<(u64, f32)>;

/// The least of the way still ahead a fold's first frame divides the
/// chat's travel by: under it the chat was painted all but where it rests.
const MIN_AHEAD: f32 = 0.01;

/// Where the blocks of `canvas` are placed, between `top` and
/// `bottom`, and the edge the chat rides on, which never goes over the
/// top.
pub(super) fn window(
    (top, bottom): (f32, f32),
    canvas: &ChatCanvas<'_>,
) -> (Scroll, Option<BodyEdge>) {
    let scroll = Scroll {
        top,
        bottom,
        slide: canvas.slide,
        above: 0.0,
        below: 0.0,
    };
    #[allow(clippy::cast_possible_truncation)]
    let edge = (canvas.edge).map(|edge| BodyEdge {
        by: edge.by.max((top - bottom) as i32),
        ..edge
    });
    (scroll, edge)
}

/// The blocks of `view` as drawn this frame, and how many pixels lower
/// than the body's bottom the chat ends. Without an `edge` they are
/// placed as always. With one, they are drawn back toward where `shown`,
/// the last frame, had them, as far as `travel` and the fold say, and
/// placed as far over the top and under the bottom as that shows.
pub(super) fn place_riding(
    (view, space, scroll): (&HostedChat, Spacing, Scroll),
    edge: Option<BodyEdge>,
    (travel, shown): (&mut Travel, &[(u64, f32)]),
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> (Placed, i32) {
    let mut placed = place(view, space, scroll, height_of);
    let Some(edge) = edge else {
        *travel = None;
        return (placed, 0);
    };
    let moved = travel_of(travel, shown, edge, (&placed, view.following));
    #[allow(clippy::cast_possible_truncation)]
    let shift = (moved * edge.ahead).round() as i32;
    let (above, below) = (shift.max(0), (edge.by - shift).max(0));
    if above > 0 || below > 0 {
        #[allow(clippy::cast_precision_loss)]
        let reach = Scroll {
            above: above as f32,
            below: below as f32,
            ..scroll
        };
        placed = place(view, space, reach, height_of);
    }
    #[allow(clippy::cast_precision_loss)]
    for (_, top) in &mut placed {
        *top += shift as f32;
    }
    (placed, edge.by)
}

/// How far the chat travels with the fold of `edge`: kept in `travel`
/// once measured. The top of the last block of `placed` that `shown`
/// has too, then less now; with none, a chat `following` its end goes
/// as far as the border and any other stays.
fn travel_of(
    travel: &mut Travel,
    shown: &[(u64, f32)],
    edge: BodyEdge,
    (placed, following): (&[(u64, f32)], bool),
) -> f32 {
    if let Some((motion, moved)) = *travel {
        if motion == edge.motion {
            return moved;
        }
    }
    let was = |id: u64| shown.iter().find(|(shown, _)| *shown == id);
    let measured = (placed.iter().rev()).find_map(|(id, top)| Some(was(*id)?.1 - top));
    // The chat is drawn `moved * ahead` back from its place, and where it
    // was painted is that far back on this fold's first frame: a fold
    // turned back part way starts with only part of the way still ahead.
    let measured = measured.map(|moved| {
        if edge.ahead > MIN_AHEAD {
            moved / edge.ahead
        } else {
            moved
        }
    });
    #[allow(clippy::cast_precision_loss)]
    let moved = measured.unwrap_or(if following && edge.ahead > 0.0 {
        edge.by as f32 / edge.ahead
    } else {
        0.0
    });
    *travel = Some((edge.motion, moved));
    moved
}

/// The pixels the chat may paint in, `[left, top, right, bottom]`: the
/// body's `cells` nothing covers and the border rows open to it,
/// `rims`, with its bottom edge `by` pixels lower than the body's,
/// `body` its `[left, top, right, bottom]` pixels. The cells and the row
/// above are cut at the edge, and the strips of the row below go with
/// it; a lower edge opens the body's columns down to it. Nothing is open
/// under `floor`, as low again: the margin over the bottom stays blank.
pub(super) fn open_area(
    cells: impl Iterator<Item = [i32; 4]>,
    rims: &Rims,
    body: [i32; 4],
    (by, floor): (i32, i32),
) -> Vec<[i32; 4]> {
    let [left, _, right, bottom] = body;
    let cut = bottom + by;
    let (over, under) = rims
        .strips
        .split_at(rims.first_below.min(rims.strips.len()));
    let mut open: Vec<[i32; 4]> = cells
        .chain(over.iter().copied())
        .filter_map(|[x0, y0, x1, y1]| (y0 < y1.min(cut)).then_some([x0, y0, x1, y1.min(cut)]))
        .collect();
    if by > 0 {
        open.push([left, bottom, right, cut]);
    }
    open.extend(
        under
            .iter()
            .map(|&[x0, y0, x1, y1]| [x0, y0 + by, x1, y1 + by]),
    );
    let floor = floor + by;
    open.into_iter()
        .filter_map(|[x0, y0, x1, y1]| (y0 < y1.min(floor)).then_some([x0, y0, x1, y1.min(floor)]))
        .collect()
}

#[cfg(test)]
mod tests;
