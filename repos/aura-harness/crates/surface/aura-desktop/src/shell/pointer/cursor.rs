//! Which cursor the pointer shows.
//!
//! Over text that can be selected the pointer is the text-select cursor,
//! the I-beam (`CursorIcon::Text`): the chat the window draws, the
//! input's text, a field's text, and what the terminal UI lets a drag
//! select in its panels (`App::over_selectable_text`). Once a drag
//! selects text it stays the I-beam for the whole drag, wherever the
//! pointer goes, over a link, the tab bar or another panel, and goes
//! back to what is under the pointer when the button comes up. What a
//! click acts on (a link, a tab, a button, an image's token) shows the
//! hand (`CursorIcon::Pointer`), even inside text.
//!
//! The I-beam rather than the hand is a choice: the hand already means
//! "a click does something" across the window, as in zui's `Cursor`.
//! [`TEXT_CURSOR`] is the one place to change it.

use super::super::Shell;
use crate::chrome;
use winit::window::{CursorIcon, ResizeDirection};

/// The cursor over selectable text and while a drag selects it.
const TEXT_CURSOR: CursorIcon = CursorIcon::Text;

impl Shell {
    /// The pointer's shape where it is: what a drag being held wants,
    /// arrows over what resizes, the chat's own, a hand over what a
    /// click acts on, the I-beam over text, else the arrow.
    pub fn cursor_icon(&self) -> CursorIcon {
        self.lightbox_cursor()
            .or_else(|| self.overview_cursor())
            .or_else(|| self.phone_cursor())
            .or_else(|| self.drag_cursor())
            .or_else(|| self.resize_cursor())
            .or_else(|| self.chat_cursor())
            .unwrap_or_else(|| self.hover_cursor())
    }

    /// While a drag is held: a hand grabbing what it moves, or the
    /// I-beam while it selects text.
    fn drag_cursor(&self) -> Option<CursorIcon> {
        let panning = self.pointer.canvas.is_some_and(|press| press.moved)
            || self.tabs.front().tui.list_dragging();
        if self.pointer.tab_drag.is_some() || panning {
            Some(CursorIcon::Grabbing)
        } else if self.selecting_text() {
            Some(TEXT_CURSOR)
        } else {
            None
        }
    }

    /// Whether a drag is selecting text: the chat's, the input's, or one
    /// the terminal UI holds.
    fn selecting_text(&self) -> bool {
        self.chat_dragging() || self.input_pressed() || self.tabs.front().tui.selecting_text()
    }

    /// Arrows over the window's edge or a divider, or one being dragged.
    fn resize_cursor(&self) -> Option<CursorIcon> {
        if let Some(edge) = self.pointer.edge {
            return Some(edge_cursor(edge));
        }
        let divider =
            self.pointer
                .dragging
                .map(|drag| drag.band)
                .or(match self.chrome.hover() {
                    Some(chrome::Hit::Divider(divider)) => Some(divider),
                    _ => None,
                })?;
        Some(if divider.sideways() {
            CursorIcon::EwResize
        } else {
            CursorIcon::NsResize
        })
    }

    /// Off the chat the window draws: a hand over a panel's tab, a link,
    /// the model's name in the status line or an image's token in the
    /// input, the I-beam over text, else the arrow.
    fn hover_cursor(&self) -> CursorIcon {
        let tui = &self.tabs.front().tui;
        let clicks = matches!(
            self.chrome.hover(),
            Some(
                chrome::Hit::Tab(_)
                    | chrome::Hit::Close(_)
                    | chrome::Hit::Expand(_)
                    | chrome::Hit::Scope(_)
                    | chrome::Hit::Plan(_)
            )
        ) || tui.hovers_link()
            || tui.hovers_model_button()
            || self.over_input_token();
        if clicks {
            CursorIcon::Pointer
        } else if self.over_text() {
            TEXT_CURSOR
        } else {
            CursorIcon::Default
        }
    }

    /// Whether the pointer is on text a drag selects, besides the chat
    /// the window draws, whose hits say so themselves: the input's text,
    /// or text the terminal UI selects. Not on a popup, a canvas or the
    /// panels' title bars the window draws over the grid.
    fn over_text(&self) -> bool {
        let Some(in_grid) = self.pointer.on_grid else {
            return false;
        };
        if self.chrome.hover().is_some()
            || self.on_overlay(in_grid).is_some()
            || self.canvas_point(in_grid).is_some()
        {
            return false;
        }
        let at = self.chat_point(in_grid);
        if self.painter.chat().input().char_at(at).is_some() {
            return true;
        }
        if self.over_chat(in_grid) {
            return false;
        }
        let cell = self.cell_at(in_grid);
        self.tabs.front().tui.over_selectable_text(cell.x, cell.y)
    }
}

const fn edge_cursor(edge: ResizeDirection) -> CursorIcon {
    use ResizeDirection::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    match edge {
        North | South => CursorIcon::NsResize,
        East | West => CursorIcon::EwResize,
        NorthEast | SouthWest => CursorIcon::NeswResize,
        NorthWest | SouthEast => CursorIcon::NwseResize,
    }
}
