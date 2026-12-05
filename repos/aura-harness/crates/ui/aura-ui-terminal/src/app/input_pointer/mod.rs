//! Selecting the input's text with the pointer, for both front ends: the
//! terminal maps a press to a character by the cells it drew (`cells`),
//! the desktop by the text it set, and both hand the App only which
//! character and how many presses in a row.
//!
//! - One press puts the cursor there; a drag selects from it by
//!   character. Shift with a press selects from the cursor, or grows the
//!   selection, to there.
//! - Two presses select the word there and three the line (the whole
//!   field when it has one); a drag after them grows by words or lines
//!   and never drops the first one (`line_select::units`).
//! - A drag held above or below the box steps the cursor a row each
//!   tick, scrolling the box with it, until the button comes up.
//! - While the pointer selects, the box keeps showing the rows it showed
//!   and scrolls only as far as keeps the cursor in view, so the text
//!   never moves under a drag inside it.
//!
//! The press and its drag are the shared `LineDrag` the single-line
//! fields use too (`line_field`). A drag ends once the text's length
//! differs from its press, or on any key.

pub(crate) mod cells;

use super::line_edit::atoms::nearest_edge;
use super::line_select::drag::{LineDrag, LineParts};
use super::panel_areas::InputView;
use super::App;
use crate::input_wrap::{row_starts, wrapped_cursor};

/// Where a drag that selects the input's text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputDragPoint {
    /// Over the text, before this character of what is typed
    Char(usize),
    /// Above the text shown, which scrolls it up
    Above,
    /// Below the text shown, which scrolls it down
    Below,
}

/// The byte where character `chars` of `text` starts, or its end.
fn byte_of_char(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(at, _)| at)
}

impl App {
    /// A press before character `chars` of the input's text, the
    /// `clicks`-th in a row; with `extend` (Shift held) one press selects
    /// from the cursor or the selection's other end to there. Starts a
    /// drag that lasts until [`Self::release_input_drag`].
    pub fn press_input_char(&mut self, chars: usize, clicks: u8, extend: bool) {
        self.clear_selection();
        let shown = self.shown_input_top();
        let atoms = self.input_token_atoms();
        let input = &mut self.input;
        let byte = nearest_edge(byte_of_char(&input.text, chars), &atoms);
        let line = LineParts {
            text: &mut input.text,
            cursor: &mut input.cursor_pos,
            selection: &mut input.selection,
        };
        input.drag = Some(LineDrag::press(&line, byte, (clicks, extend), &atoms));
        self.extend_input_drag(byte);
        self.keep_input_view_on_cursor(shown);
    }

    /// The pointer dragged to `to` with the button still down from a
    /// press on the input's text.
    pub fn drag_input_to(&mut self, to: InputDragPoint) {
        let Some(drag) = self.input.drag.as_mut() else {
            return;
        };
        match to {
            InputDragPoint::Char(chars) => {
                drag.past = None;
                let shown = self.shown_input_top();
                let byte = byte_of_char(&self.input.text, chars);
                self.extend_input_drag(byte);
                self.keep_input_view_on_cursor(shown);
            }
            InputDragPoint::Above => drag.past = Some(true),
            InputDragPoint::Below => drag.past = Some(false),
        }
    }

    /// The button came up: the selection stays, no longer dragged.
    /// Returns whether a drag of the input's text ended.
    pub fn release_input_drag(&mut self) -> bool {
        self.input.drag.take().is_some()
    }

    /// Whether a press on the input's text is being dragged.
    #[must_use]
    pub fn input_dragging(&self) -> bool {
        self.input.drag.is_some()
    }

    /// Whether a drag is held past the input's text with more of it that
    /// way, so the box scrolls under it as time passes.
    pub(crate) fn input_drag_scrolling(&self) -> bool {
        let input = &self.input;
        match input.drag.as_ref().and_then(|drag| drag.past) {
            Some(true) => input.cursor_pos > 0,
            Some(false) => input.cursor_pos < input.text.len(),
            None => false,
        }
    }

    /// One step of a drag held past the text: the cursor a row up or
    /// down, the selection with it and the box following.
    pub(crate) fn step_input_drag(&mut self) {
        if !self.input_drag_scrolling() {
            return;
        }
        let up = self.input.drag.as_ref().and_then(|drag| drag.past) == Some(true);
        let shown = self.shown_input_top();
        if !self.move_cursor_line(up) {
            self.input.cursor_pos = if up { 0 } else { self.input.text.len() };
        }
        self.extend_input_drag(self.input.cursor_pos);
        self.keep_input_view_on_cursor(shown);
    }

    /// Select from the drag's anchor to byte `to`, by its unit; a drag
    /// whose text changed since its press ends instead.
    fn extend_input_drag(&mut self, to: usize) {
        let atoms = self.input_token_atoms();
        let input = &mut self.input;
        let Some(drag) = input.drag.take() else {
            return;
        };
        let mut line = LineParts {
            text: &mut input.text,
            cursor: &mut input.cursor_pos,
            selection: &mut input.selection,
        };
        if drag.extend_to(&mut line, to, &atoms) {
            input.drag = Some(drag);
        }
        self.ticks.redraw = true;
    }

    /// The text row on the box's first row: where the wheel or the
    /// pointer left it, else as last drawn.
    fn shown_input_top(&self) -> Option<usize> {
        self.input_scroll_top()
            .or_else(|| self.areas.input_rows.map(|rows| rows.top))
    }

    /// Keep the box on the rows it showed from `top`, scrolled only as
    /// far as brings the cursor's row into view.
    fn keep_input_view_on_cursor(&mut self, top: Option<usize>) {
        let (Some(rows), Some(width), Some(top)) =
            (self.areas.input_rows, self.areas.input_wrap, top)
        else {
            return;
        };
        if rows.total <= rows.visible || rows.visible == 0 {
            return;
        }
        let text = &self.input.text;
        let cursor = self.input.cursor_pos.min(text.len());
        let offset = text[..cursor].chars().count();
        let (row, _) = wrapped_cursor(text, &row_starts(text, width), offset, width);
        let top = if row < top {
            row
        } else if row >= top + rows.visible {
            row + 1 - rows.visible
        } else {
            top
        };
        self.input.input_view = Some(InputView {
            top: top.min(rows.max_top()),
            input: text.clone(),
            cursor,
        });
    }
}
