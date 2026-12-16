//! Selecting the text of the chat the window draws (phase 7 of
//! `docs/desktop-native-chat.md`): a press on text starts a selection,
//! a drag carries its end, two presses in a row take a word and three a
//! whole text, and holding the drag above or below the chat scrolls it a
//! row each tick. The selection is held as places in the chat's doc
//! ([`Selection`]), so it stays on its text as the chat scrolls, and
//! copying reads the doc. Letting go of the button copies what the drag
//! (or a double or triple click) took, as a selection of the grid's cells
//! is copied, and a right click opens the chat's text menu, whose Copy
//! copies it again. A selection in the grid, the input's and one in the
//! chat never stand together.

use super::super::Shell;
use super::DOUBLE_CLICK;
use crate::chat::select::{Mark, Selection, Unit};
use crate::geom::Point;
use aura_ui_terminal::view::chat::{ChatAction, ChatScrollRequest};
use std::time::Instant;

/// How far apart, in pixels, two presses still count as a double click.
const CLICK_SLOP: f32 = 4.0;

/// The chat's text being selected, or selected.
#[derive(Default)]
pub struct ChatSelect {
    /// The tab it was made in, and it
    held: Option<(u64, Selection)>,
    /// The left button is down making it
    dragging: bool,
    /// The last press on the chat's text, for double and triple clicks:
    /// when, where and how many in a row
    last: Option<(Instant, Point, u8)>,
}

impl Shell {
    /// Start selecting at `in_grid`, a press on the chat's text at `now`.
    pub(super) fn select_chat_from(&mut self, in_grid: Point, now: Instant) {
        let at = self.chat_point(in_grid);
        let count = match self.pointer.chat_select.last {
            Some((when, from, count))
                if now.saturating_duration_since(when) <= DOUBLE_CLICK
                    && (from.x - at.x).abs() <= CLICK_SLOP
                    && (from.y - at.y).abs() <= CLICK_SLOP =>
            {
                count % 3 + 1
            }
            _ => 1,
        };
        self.pointer.chat_select.last = Some((now, at, count));
        let tab = self.tabs.front_mut();
        tab.tui.clear_selection();
        // Ctrl+C copies what was selected last.
        tab.tui.clear_input_selection();
        let (Some(mark), Some(view)) = (self.painter.chat().mark_at(at), tab.tui.chat_view())
        else {
            self.pointer.chat_select.held = None;
            return;
        };
        let selection = Selection::new(&view.doc, mark, Unit::of_clicks(count));
        self.pointer.chat_select.held = Some((tab.id, selection));
        self.pointer.chat_select.dragging = true;
        self.dirty = true;
    }

    /// The pointer dragged to `in_grid` with the button down on the chat.
    pub(super) fn drag_chat_selection(&mut self, in_grid: Point) {
        if self.drag_code_thumb(in_grid) || !self.pointer.chat_select.dragging {
            return;
        }
        let at = self.chat_point(in_grid);
        let Some(mark) = self.painter.chat().mark_at(at) else {
            return;
        };
        let tab = self.tabs.front();
        let (Some((id, selection)), Some(view)) =
            (&mut self.pointer.chat_select.held, tab.tui.chat_view())
        else {
            return;
        };
        if *id == tab.id {
            let before = *selection;
            selection.extend(&view.doc, mark);
            self.dirty |= before != *selection;
        }
    }

    /// The button came up: the selection stays, no longer dragged.
    pub(super) fn end_chat_drag(&mut self) {
        self.pointer.chat_select.dragging = false;
    }

    /// Whether the left button is down selecting the chat's text.
    pub(super) fn chat_dragging(&self) -> bool {
        self.pointer.chat_select.dragging
    }

    /// Forget the chat's selection.
    pub(in crate::shell) fn clear_chat_selection(&mut self) {
        let select = &mut self.pointer.chat_select;
        self.dirty |= select.held.take().is_some();
        select.dragging = false;
    }

    /// Rows to scroll the chat by while a drag is held past its edge:
    /// up (1) above it, down (-1) below.
    fn chat_drag_past_edge(&self) -> Option<isize> {
        if !self.pointer.chat_select.dragging {
            return None;
        }
        let at = self.chat_point(self.pointer.on_grid?);
        let (top, bottom) = self.painter.chat().body();
        if at.y < top {
            Some(1)
        } else if at.y >= bottom {
            Some(-1)
        } else {
            None
        }
    }

    /// Whether a drag is held past the chat's edge, so it scrolls.
    pub(in crate::shell) fn chat_selection_scrolling(&self) -> bool {
        self.chat_drag_past_edge().is_some()
    }

    /// A tick while a drag is held past the chat's edge: scroll a row
    /// and take the text that comes into view.
    pub(in crate::shell) fn scroll_chat_selection(&mut self) {
        let (Some(rows), Some(in_grid)) = (self.chat_drag_past_edge(), self.pointer.on_grid) else {
            return;
        };
        let scroll = ChatAction::Scroll(ChatScrollRequest::Rows(rows));
        self.dirty |= self.tabs.front_mut().tui.chat_action(scroll);
        self.drag_chat_selection(in_grid);
    }

    /// The chat's selection in the tab in front, its first and last
    /// place, while it takes any text.
    pub(in crate::shell) fn chat_selection(&self) -> Option<(Mark, Mark)> {
        let tab = self.tabs.front();
        let (id, selection) = self.pointer.chat_select.held.as_ref()?;
        let view = tab.tui.chat_view()?;
        (*id == tab.id)
            .then(|| selection.ends(&view.doc))
            .flatten()
            .filter(|(first, last)| first != last)
    }

    /// The text of the chat's selection in the tab in front, if any.
    pub(super) fn chat_selection_text(&self) -> Option<String> {
        let tab = self.tabs.front();
        (self.pointer.chat_select.held.as_ref())
            .filter(|(id, _)| *id == tab.id)
            .zip(tab.tui.chat_view())
            .and_then(|((_, selection), view)| selection.text(&view.doc))
    }

    /// Copy what was selected last: the input's text (Ctrl+A), else the
    /// chat's. Returns whether anything was.
    pub(in crate::shell) fn copy_selection(&mut self) -> bool {
        if self.tabs.front_mut().tui.copy_input_selection() {
            self.dirty = true;
            return true;
        }
        self.copy_chat_selection()
    }

    /// Copy the chat's selection, if text of it is selected. Returns
    /// whether it was.
    pub(in crate::shell) fn copy_chat_selection(&mut self) -> bool {
        let Some(text) = self.chat_selection_text() else {
            return false;
        };
        self.tabs.front_mut().tui.copy_chat_text(text);
        self.dirty = true;
        true
    }
}
