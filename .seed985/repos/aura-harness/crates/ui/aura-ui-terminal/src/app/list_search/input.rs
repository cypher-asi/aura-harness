//! Keys, pastes and the pointer on a list's search row.
//!
//! - A left press on the row, away from its `+`, sends keys to it, the
//!   caret at the end of what is typed. A press anywhere else, the `+`
//!   included, stops that and goes on to what it was on; what is typed
//!   stays.
//! - While keys go to it, every editing key edits it as the input line
//!   is edited (`line_edit`), and the list follows at once. Enter, Tab, Up
//!   and Down leave it, keeping the query; Esc empties it and leaves it.
//!   A Ctrl or Alt chord it has no use for leaves it and goes on, so the
//!   app's shortcuts still work.
//! - A paste goes in on one line.

use super::{ListSearch, SearchList};
use crate::app::line_edit::{edit_line, LineEdit};
use crate::app::{contains, App, HoverTarget};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

impl App {
    /// The list whose search keys go to, while it is the one on screen;
    /// keys stop going to a search whose list went away.
    fn focused_search(&mut self) -> Option<SearchList> {
        let focused = self.searches.focused?;
        if self.searched_list() == Some(focused) {
            return Some(focused);
        }
        self.leave_list_search();
        None
    }

    /// A key while keys go to a list's search. Returns whether it took
    /// the key.
    pub(in crate::app) fn list_search_key(&mut self, key: KeyEvent) -> bool {
        let Some(list) = self.focused_search() else {
            return false;
        };
        match key.code {
            KeyCode::Esc => {
                self.set_list_search(list, "");
                self.leave_list_search();
                return true;
            }
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                self.leave_list_search();
                return true;
            }
            _ => {}
        }
        let search = &mut self.searches.queries[list.slot()];
        let ListSearch {
            text,
            caret,
            selection,
        } = search;
        match edit_line(text, caret, selection, key) {
            Some(LineEdit::Changed) => self.list_search_changed(list),
            Some(LineEdit::Moved) => {}
            None if key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.leave_list_search();
                return false;
            }
            None => {}
        }
        true
    }

    /// Paste `text` into the search keys go to, on one line. Returns
    /// whether one took it.
    pub(in crate::app) fn paste_into_list_search(&mut self, text: &str) -> bool {
        let Some(list) = self.focused_search() else {
            return false;
        };
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let search = &mut self.searches.queries[list.slot()];
        let held = search.selection.take();
        if let Some(range) =
            crate::app::line_select::selected(&search.text, search.caret, held.as_ref())
        {
            crate::app::line_select::replace(&mut search.text, &mut search.caret, range, "");
        }
        let at = search.caret.min(search.text.len());
        if !search.text.is_char_boundary(at) {
            return true;
        }
        search.text.insert_str(at, &line);
        search.caret = at + line.len();
        self.list_search_changed(list);
        true
    }

    /// A pointer event, before the panels see it: a left press on the
    /// search row away from its `+` sends keys to the search and is
    /// taken; any other press stops keys going there and goes on. Returns
    /// whether it took the event.
    pub(in crate::app) fn list_search_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !matches!(mouse.kind, MouseEventKind::Down(_)) {
            return false;
        }
        let on_field = self.on_list_search(mouse.column, mouse.row);
        let left = mouse.kind == MouseEventKind::Down(MouseButton::Left);
        if on_field && left {
            self.focus_list_search();
        } else {
            self.leave_list_search();
        }
        on_field
    }

    /// Whether a screen cell is on the shown list's search row, away from
    /// its `+` (which is the list's "new" row, see `set_new_*_area`).
    pub(in crate::app) fn on_list_search(&self, column: u16, row: u16) -> bool {
        self.searched_list().is_some()
            && contains(self.areas.list_search, column, row)
            && self.hovered_agents_row(column, row).is_none()
    }

    /// What the pointer is over on the search row: the row itself, unless
    /// it is on the `+`.
    pub(in crate::app) fn hovered_list_search(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.on_list_search(column, row)
            .then_some(HoverTarget::ListSearch)
    }
}
