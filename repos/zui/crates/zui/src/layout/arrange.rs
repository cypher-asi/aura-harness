//! Arranging, top down: each node's rectangle, then its children's in
//! its inside.

use super::measure::{gap_count, in_flow, outer};
use super::{LaidOut, Styled};
use crate::component::{CrossAlign, Direction, Justify, Sizing};
use crate::geom::{Rect, Size};

/// `styled`, measured, laid out at `rect`.
pub(super) fn arrange(styled: Styled<'_>, rect: Rect) -> LaidOut<'_> {
    // A revealed node lays its children out at its full height, then
    // cuts them to what shows.
    let content = if styled.node.animated.reveal.is_some() {
        Rect {
            h: rect.h.max(styled.hug.h),
            ..rect
        }
    } else {
        rect
    };
    let inner = content.inset(styled.style.padding);
    let rects = match styled.node.direction {
        Direction::Row => flow(&styled, inner, true),
        Direction::Column => flow(&styled, inner, false),
        Direction::Stack => in_flow(&styled)
            .map(|c| stacked(&styled, c, inner))
            .collect(),
    };
    // The children in the flow take its rectangles in turn; a placed one
    // goes where it is placed, from the box's corner.
    let mut flowed = rects.into_iter();
    let children = styled
        .children
        .into_iter()
        .map(|child| {
            let at = match child.node.placed {
                Some(placed) => placed.translate(rect.origin()),
                None => flowed.next().unwrap_or_default(),
            };
            arrange(child, at)
        })
        .collect();
    LaidOut {
        node: styled.node,
        style: styled.style,
        rect,
        children,
    }
}

/// `(along, across)` of `size` for a row (`true`) or a column.
fn axes(size: Size, row: bool) -> (f32, f32) {
    if row {
        (size.w, size.h)
    } else {
        (size.h, size.w)
    }
}

/// The child's sizings and fixed sizes `(along, across)`.
fn sizings(child: &Styled<'_>, row: bool) -> ((Sizing, bool), (Sizing, bool)) {
    let width = (child.node.width, child.style.width.is_some());
    let height = (child.node.height, child.style.height.is_some());
    if row {
        (width, height)
    } else {
        (height, width)
    }
}

/// How long a child is along the axis before `Fill` shares: its hug, or
/// its share of the inside; `None` for a `Fill` child.
fn fixed_along(child: &Styled<'_>, inner_along: f32, row: bool) -> Option<f32> {
    let ((sizing, fixed), _) = sizings(child, row);
    let hug = axes(outer(child), row).0;
    let hug = if row {
        within(child, hug, inner_along)
    } else {
        hug
    };
    match sizing {
        _ if fixed => Some(hug),
        Sizing::Hug => Some(hug),
        Sizing::Share(f) => Some(inner_along * f.clamp(0.0, 1.0)),
        Sizing::Fill(_) => None,
    }
}

/// How long a child is across the axis, and where it starts across.
fn across(child: &Styled<'_>, align: CrossAlign, inner: (f32, f32), row: bool) -> (f32, f32) {
    let (_, (sizing, fixed)) = sizings(child, row);
    let (start, len) = inner;
    let hug = axes(outer(child), row).1;
    let hug = if row { hug } else { within(child, hug, len) };
    let size = match sizing {
        _ if fixed => hug,
        Sizing::Fill(_) => len,
        Sizing::Share(f) => len * f.clamp(0.0, 1.0),
        Sizing::Hug if align == CrossAlign::Stretch => len,
        Sizing::Hug => hug,
    };
    let at = match align {
        CrossAlign::Start | CrossAlign::Stretch => start,
        CrossAlign::Center => start + (len - size) / 2.0,
        CrossAlign::End => start + len - size,
    };
    (at, size)
}

/// A child's hug width `hug` in a parent with `room` across: what its
/// minimum width adds is given up where the parent lacks the room, down
/// to its content's width.
fn within(child: &Styled<'_>, hug: f32, room: f32) -> f32 {
    match child.style.min_width {
        Some(_) => hug.min(room).max(child.natural_w),
        None => hug,
    }
}

/// The lengths along the axis of `styled`'s children: fixed ones as
/// they are, `Fill` ones sharing what is left by weight.
fn lengths_along(styled: &Styled<'_>, inner_along: f32, row: bool) -> Vec<f32> {
    let fixed: Vec<Option<f32>> = in_flow(styled)
        .map(|c| fixed_along(c, inner_along, row))
        .collect();
    let gaps = styled.style.gap * gap_count(fixed.len());
    let used: f32 = fixed.iter().flatten().sum();
    let free = (inner_along - used - gaps).max(0.0);
    let weight = |c: &Styled<'_>| match sizings(c, row).0 .0 {
        Sizing::Fill(w) => f32::from(w.max(1)),
        _ => 0.0,
    };
    let total: f32 = in_flow(styled).map(weight).sum();
    in_flow(styled)
        .zip(fixed)
        .map(|(c, len)| len.unwrap_or_else(|| free * weight(c) / total.max(1.0)))
        .collect()
}

/// The rectangles of a row's (`row`) or column's children in `inner`.
fn flow(styled: &Styled<'_>, inner: Rect, row: bool) -> Vec<Rect> {
    let (start_along, start_across) = if row {
        (inner.x, inner.y)
    } else {
        (inner.y, inner.x)
    };
    let (along, across_len) = axes(inner.size(), row);
    let lengths = lengths_along(styled, along, row);
    let gap = styled.style.gap;
    let used: f32 = lengths.iter().sum::<f32>() + gap * gap_count(lengths.len());
    let left = (along - used).max(0.0);
    let (mut at, spread) = match styled.node.justify {
        Justify::Start => (start_along, 0.0),
        Justify::Center => (start_along + left / 2.0, 0.0),
        Justify::End => (start_along + left, 0.0),
        Justify::SpaceBetween if lengths.len() > 1 => {
            (start_along, left / gap_count(lengths.len()))
        }
        Justify::SpaceBetween => (start_along, 0.0),
    };
    let mut rects = Vec::with_capacity(lengths.len());
    for (child, len) in in_flow(styled).zip(lengths) {
        let (cross_at, cross_len) =
            across(child, styled.node.align, (start_across, across_len), row);
        rects.push(if row {
            Rect::new(at, cross_at, len, cross_len)
        } else {
            Rect::new(cross_at, at, cross_len, len)
        });
        at += len + gap + spread;
    }
    rects
}

/// The rectangle of a stack's child: over the whole inside along any
/// axis it fills, else placed by the stack's justify (across) and align
/// (down).
fn stacked(stack: &Styled<'_>, child: &Styled<'_>, inner: Rect) -> Rect {
    let align_x = match stack.node.justify {
        Justify::Start | Justify::SpaceBetween => CrossAlign::Start,
        Justify::Center => CrossAlign::Center,
        Justify::End => CrossAlign::End,
    };
    // A column's "across" is the x axis, a row's the y axis.
    let (x, w) = across(child, align_x, (inner.x, inner.w), false);
    let (y, h) = across(child, stack.node.align, (inner.y, inner.h), true);
    Rect::new(x, y, w, h)
}
