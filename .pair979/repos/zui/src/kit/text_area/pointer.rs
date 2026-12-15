//! The pointer: a press places the caret (or clicks a widget), a drag
//! selects, the wheel scrolls. Rows and columns come from the bounds:
//! `rows` rows high, `columns` columns wide.

use super::layout;
use super::{TextAreaMessage, TextAreaProps, TextAreaState};
use crate::event::Button;
use crate::geom::{Point, Rect};
use crate::Event;

/// Handle a pointer or wheel `event`; `Some` when it was the area's.
pub(super) fn handle(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    event: &Event,
    bounds: Rect,
) -> Option<Option<TextAreaMessage>> {
    match event {
        Event::PointerDown {
            at,
            button: Button::Primary,
        } if bounds.contains(*at) => Some(Some(press(props, state, *at, bounds))),
        Event::PointerMove(at) if state.dragging => {
            let (row, column) = cell(props, state, *at, bounds);
            let head = state.offset_at(props, row, column);
            let anchor = state.anchor.unwrap_or(state.caret);
            state.set_selection(anchor, head);
            Some(Some(TextAreaMessage::Moved))
        }
        Event::PointerUp { .. } | Event::PointerLeave if state.dragging => {
            state.dragging = false;
            Some(None)
        }
        Event::Wheel { at, delta } if bounds.contains(*at) => {
            let rows = state.rows(props).len();
            let by = row_height(props, bounds);
            let step = (delta.y / by).round();
            // Whole rows of a wheel step, small enough for an isize.
            #[allow(clippy::cast_possible_truncation)]
            let step = step as isize;
            state.scroll = state
                .scroll
                .saturating_add_signed(step)
                .min(rows.saturating_sub(props.rows.max(1)));
            Some(None)
        }
        _ => None,
    }
}

fn press(
    props: &TextAreaProps,
    state: &mut TextAreaState,
    at: Point,
    bounds: Rect,
) -> TextAreaMessage {
    let (row, column) = cell(props, state, at, bounds);
    let rows = state.rows(props);
    if let Some(shown) = rows.get(row) {
        if let Some(id) = layout::widget_at(&state.buffer, props, shown, column) {
            return TextAreaMessage::WidgetClicked(id);
        }
    }
    let offset = state.offset_at(props, row, column);
    state.set_selection(offset, offset);
    state.dragging = true;
    TextAreaMessage::Moved
}

fn row_height(props: &TextAreaProps, bounds: Rect) -> f32 {
    let rows = u16::try_from(props.rows.max(1)).unwrap_or(u16::MAX);
    (bounds.h / f32::from(rows)).max(f32::EPSILON)
}

/// The visual row (from the text's top) and column under `at`.
fn cell(props: &TextAreaProps, state: &TextAreaState, at: Point, bounds: Rect) -> (usize, usize) {
    let row = whole((at.y - bounds.y) / row_height(props, bounds));
    let column = if props.columns > 0 {
        let columns = u16::try_from(props.columns).unwrap_or(u16::MAX);
        whole((at.x - bounds.x) / (bounds.w / f32::from(columns)).max(f32::EPSILON))
    } else {
        whole(at.x - bounds.x)
    };
    (state.scroll + row, column)
}

/// `value` as a whole count, 0 below 0.
fn whole(value: f32) -> usize {
    let floored = value.floor().clamp(0.0, f32::from(u16::MAX));
    // In 0..=u16::MAX after the clamp.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let whole = floored as usize;
    whole
}
