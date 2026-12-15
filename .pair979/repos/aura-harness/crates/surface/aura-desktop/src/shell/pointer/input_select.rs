//! Selecting the text of the input box the window draws, as a desktop
//! text field does: a press puts the cursor there, a drag selects, Shift
//! with a press selects from the cursor, two presses in a row take a
//! word and three the line (the whole field when it is one line), and a
//! drag after them grows by words or lines. A drag held above or below
//! the box scrolls it a row each tick, which the App steps.
//!
//! The rules are the App's (`App::press_input_char` and the methods
//! after it), shared with the terminal; the window only says which
//! character the pointer is before, from the text it set, and counts
//! the presses in pixels. A selection here and one in the chat never
//! stand together.

use super::super::Shell;
use crate::geom::Point;
use aura_ui_terminal::ClickCounter;
use std::time::Instant;

/// How far apart, in pixels on a plain display, two presses still count
/// as one more in a row.
const CLICK_SLOP: f32 = 4.0;

/// The input's text being selected by the pointer.
#[derive(Default)]
pub struct InputSelect {
    /// Presses on the text in a row
    clicks: ClickCounter,
    /// The left button went down on the text and is still down
    pressed: bool,
}

impl Shell {
    /// A left press at `in_grid` on the input's text the window draws,
    /// at `now`: the cursor goes there, or a word or line is selected,
    /// and a drag starts. The UI still hears the press.
    pub(super) fn press_input_text(&mut self, in_grid: Point, now: Instant) {
        if self.on_overlay(in_grid).is_some() {
            return;
        }
        let at = self.chat_point(in_grid);
        let Some(chars) = self.painter.chat().input().char_at(at) else {
            return;
        };
        let slop = CLICK_SLOP * self.scale;
        let clicks = (self.pointer.input_select.clicks).press(now, (at.x, at.y), slop);
        let extend = self.modifiers.shift_key();
        // Ctrl+C copies what was selected last.
        self.clear_chat_selection();
        let tui = &mut self.tabs.front_mut().tui;
        tui.press_input_char(chars, clicks, extend);
        self.pointer.input_select.pressed = true;
        self.dirty = true;
    }

    /// Whether the left button is down from a press on the input's text.
    pub(super) fn input_pressed(&self) -> bool {
        self.pointer.input_select.pressed
    }

    /// The pointer dragged to `in_grid` with the button down from a
    /// press on the input's text.
    pub(super) fn drag_input_selection(&mut self, in_grid: Point) {
        let at = self.chat_point(in_grid);
        let Some(point) = self.painter.chat().input().drag_point(at) else {
            return;
        };
        self.tabs.front_mut().tui.drag_input_to(point);
        self.dirty = true;
    }

    /// The left button came up: the selection stays, no longer dragged.
    pub(super) fn release_input_selection(&mut self) {
        if std::mem::take(&mut self.pointer.input_select.pressed) {
            self.dirty |= self.tabs.front_mut().tui.release_input_drag();
        }
    }
}
