//! Anchoring: where a popup, tooltip or menu goes beside what opened it,
//! flipped to the other side when it doesn't fit and shifted to stay on
//! screen.

use crate::geom::{Rect, Size};

/// The side of the anchor a popup goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    /// The other side.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// How a popup lines up with its anchor along the side it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Their left (or top) edges together
    Start,
    Center,
    /// Their right (or bottom) edges together
    End,
}

/// Where a popup wants to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub side: Side,
    pub align: Align,
    /// Room between the anchor and the popup
    pub gap: f32,
}

/// Where a popup went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// The side it ended up on
    pub side: Side,
}

/// Where a popup of `size` goes beside `anchor` in `viewport`: on the
/// side `placement` asks for when it fits there, else on the opposite
/// side when it fits better there; then shifted along both axes to stay
/// inside the viewport as far as it can.
#[must_use]
pub fn place(anchor: Rect, size: Size, viewport: Rect, placement: Placement) -> Placed {
    let wanted = beside(anchor, size, placement.side, placement);
    let side = if room(wanted, viewport) >= 0.0 {
        placement.side
    } else {
        let flipped = beside(anchor, size, placement.side.opposite(), placement);
        if room(flipped, viewport) > room(wanted, viewport) {
            placement.side.opposite()
        } else {
            placement.side
        }
    };
    let rect = shift_inside(beside(anchor, size, side, placement), viewport);
    Placed { rect, side }
}

/// The popup on `side` of `anchor`, aligned as `placement` says.
fn beside(anchor: Rect, size: Size, side: Side, placement: Placement) -> Rect {
    let along = |start: f32, anchor_len: f32, len: f32| match placement.align {
        Align::Start => start,
        Align::Center => start + (anchor_len - len) / 2.0,
        Align::End => start + anchor_len - len,
    };
    let gap = placement.gap;
    let (x, y) = match side {
        Side::Bottom => (along(anchor.x, anchor.w, size.w), anchor.bottom() + gap),
        Side::Top => (along(anchor.x, anchor.w, size.w), anchor.y - gap - size.h),
        Side::Right => (anchor.right() + gap, along(anchor.y, anchor.h, size.h)),
        Side::Left => (anchor.x - gap - size.w, along(anchor.y, anchor.h, size.h)),
    };
    Rect::new(x, y, size.w, size.h)
}

/// How much room `rect` has inside `viewport` at its tightest edge;
/// negative when it overflows.
fn room(rect: Rect, viewport: Rect) -> f32 {
    [
        rect.x - viewport.x,
        rect.y - viewport.y,
        viewport.right() - rect.right(),
        viewport.bottom() - rect.bottom(),
    ]
    .into_iter()
    .fold(f32::INFINITY, f32::min)
}

/// `rect` moved as little as keeps it inside `viewport`; one larger than
/// the viewport keeps its top-left corner in.
fn shift_inside(rect: Rect, viewport: Rect) -> Rect {
    let fit = |pos: f32, len: f32, start: f32, end: f32| pos.min(end - len).max(start);
    Rect::new(
        fit(rect.x, rect.w, viewport.x, viewport.right()),
        fit(rect.y, rect.h, viewport.y, viewport.bottom()),
        rect.w,
        rect.h,
    )
}
