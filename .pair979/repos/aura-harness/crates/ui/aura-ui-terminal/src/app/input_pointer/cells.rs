//! The pointer on the input's text as the terminal draws it: which
//! character a cell is before, from the rows the renderer drew there
//! last frame, and the presses, drags and releases that select by it.
//! While a front end draws the text itself it maps the pointer instead
//! and calls the App's pointer methods directly.

use super::InputDragPoint;
use crate::app::App;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::time::Instant;
use unicode_width::UnicodeWidthChar;

/// The rows of the input's text the terminal drew last frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InputCells {
    /// The column the text starts at
    pub(crate) x: u16,
    /// The screen row of the first row shown
    pub(crate) y: u16,
    /// Each row shown: the character of what is typed it starts at, and
    /// its text as drawn (a dot a character when masked), its line break
    /// left out
    pub(crate) rows: Vec<(usize, String)>,
}

impl InputCells {
    /// Where a pointer on screen cell `column`, `row` is: above or below
    /// the rows, or before a character of them. A cell on a character
    /// is before it; the second cell of a wide one after it; a cell past
    /// a row's end, the row's end.
    pub(crate) fn point_at(&self, column: u16, row: u16) -> Option<InputDragPoint> {
        if self.rows.is_empty() {
            return None;
        }
        let Some(index) = row.checked_sub(self.y) else {
            return Some(InputDragPoint::Above);
        };
        let Some((start, text)) = self.rows.get(usize::from(index)) else {
            return Some(InputDragPoint::Below);
        };
        let col = usize::from(column.saturating_sub(self.x));
        let mut used = 0;
        for (i, c) in text.chars().enumerate() {
            let width = c.width().unwrap_or(0);
            if col < used + width {
                let after = usize::from(col > used);
                return Some(InputDragPoint::Char(start + i + after));
            }
            used += width;
        }
        Some(InputDragPoint::Char(start + text.chars().count()))
    }
}

impl App {
    /// Record the rows of the input's text the terminal drew this frame,
    /// or that it drew none (or left them to the front end).
    pub(crate) fn set_input_cells(&mut self, cells: Option<InputCells>) {
        self.input.cells = cells;
    }

    /// A left press on the input's text as the terminal drew it: counted
    /// with the presses before it, Shift extending. Returns whether it
    /// was on the text.
    pub(in crate::app) fn press_input_cells(&mut self, mouse: MouseEvent) -> bool {
        let point = (self.input.cells.as_ref()).and_then(|c| c.point_at(mouse.column, mouse.row));
        let Some(InputDragPoint::Char(chars)) = point else {
            return false;
        };
        let at = (f32::from(mouse.column), f32::from(mouse.row));
        let clicks = self.input.clicks.press(Instant::now(), at, 0.0);
        let extend = mouse.modifiers.contains(KeyModifiers::SHIFT);
        self.press_input_char(chars, clicks, extend);
        true
    }

    /// A drag or release of the left button while a press on the input's
    /// text is held. Returns whether it took the event (a release ends
    /// the drag and goes on); a front end that
    /// draws the text drags it itself, so its drags are only swallowed.
    pub(in crate::app) fn input_drag_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !self.input_dragging() {
            return false;
        }
        match mouse.kind {
            MouseEventKind::Drag(MouseButton::Left) => {
                let point = (self.input.cells.as_ref())
                    .filter(|_| self.hosted_input().is_none())
                    .and_then(|cells| cells.point_at(mouse.column, mouse.row));
                if let Some(point) = point {
                    self.drag_input_to(point);
                }
                true
            }
            // The release goes on to settle the hover.
            MouseEventKind::Up(MouseButton::Left) => {
                self.release_input_drag();
                false
            }
            _ => false,
        }
    }
}
