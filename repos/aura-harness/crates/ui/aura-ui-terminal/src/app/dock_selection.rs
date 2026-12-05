//! Text selection in the rows docked under the chat: the to-do drawer,
//! the queued-messages panel and the status line under the input.
//!
//! These rows reuse the grid's selection ([`Selection`]), its colors
//! ([`Selection::highlight`]) and its copy, as the chat and the side
//! panels do. What differs is that an item there also acts on a click: a
//! press starts a selection and keeps what a click would do
//! ([`DockClick`]) until the button comes up. Let go on the cell it went
//! down on and the click runs; dragged to another cell, the text is
//! selected and copied and nothing is clicked.
//!
//! Invariants:
//! - A docked selection is held with `SelectionState::docked` set, so the
//!   chat's overlay never draws it; each drawer draws it over its own rows
//!   before they are copied into its band (`App::dock_band`), so a front
//!   end that stretches the rows shows it on them.
//! - A selection started anywhere else resets `docked` and the pending
//!   click (`App::new_selection`, `SelectionState::clear`).

use super::selection::Selection;
use super::{contains, App, TodoHit};
use crate::Theme;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

/// What a press in the docked rows does if the button comes up without
/// the pointer having moved off its cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DockClick {
    /// Open what a to-do drawer row opens: the item's agent, or the merge
    /// runner at a merge
    TodoItem(TodoHit),
}

impl App {
    /// Start a selection of the docked rows in `bounds` at `at`, with
    /// `click` to run if the press turns out to be a plain click. The
    /// input's selection goes, so a copy takes what was selected last.
    pub(super) fn start_dock_selection(
        &mut self,
        bounds: Rect,
        at: Position,
        click: Option<DockClick>,
    ) {
        self.clear_selection();
        self.clear_input_selection();
        self.select.selection = Some(Selection::new(bounds, 0, at));
        self.select.selecting = Some(at);
        self.select.docked = true;
        self.select.dock_click = click;
    }

    /// Drop the selection when it is in the docked rows, as when rows
    /// scroll under it.
    pub(super) fn clear_docked_selection(&mut self) {
        if self.select.docked {
            self.clear_selection();
        }
    }

    /// End the selection at `at`: when it took any text it is copied
    /// after the next frame and `true` is returned; otherwise it is
    /// dropped.
    pub(super) fn end_selection_at(&mut self, at: Position) -> bool {
        let taken = self.select.selection.as_mut().is_some_and(|selection| {
            selection.extend_to(at);
            !selection.is_empty()
        });
        if taken {
            self.select.copy_requested = true;
        } else {
            self.select.selection = None;
            self.select.docked = false;
        }
        taken
    }

    /// End the selection at the pointer: copy it, or treat an empty one
    /// as a click. In the docked rows that is the click the press kept
    /// (none on the status line); elsewhere a link or an activity row. A
    /// link opens on release rather than press, so a drag that starts on
    /// one selects its text.
    pub(super) fn finish_selection(&mut self, column: u16, row: u16) {
        let click = self.select.dock_click.take();
        let docked = self.select.docked;
        if self.end_selection_at(Position::new(column, row)) {
            return;
        }
        match click {
            Some(DockClick::TodoItem(hit)) => self.open_todo_hit(hit),
            None if docked => {}
            None => {
                if self.detail.view.is_none() && !self.open_link_at(column, row) {
                    self.toggle_activity_at(column, row);
                }
            }
        }
    }

    /// Whether the selection is in the docked rows.
    #[must_use]
    pub(crate) const fn selection_docked(&self) -> bool {
        self.select.docked
    }

    /// Draw the docked selection over `buffer` when it lies in `area`,
    /// rows a drawer or the status line just drew.
    pub(crate) fn highlight_docked_selection(
        &self,
        buffer: &mut Buffer,
        area: Rect,
        theme: &Theme,
    ) {
        let Some(selection) = self.select.selection.as_ref() else {
            return;
        };
        if self.select.docked && area.union(selection.bounds()) == area {
            selection.highlight(buffer, theme);
        }
    }

    /// Record the status line's row as drawn this frame, `None` when it
    /// was not.
    pub(crate) fn set_status_line(&mut self, row: Option<Rect>) {
        self.areas.status_line = row;
    }

    /// A left press on the status line's text starts selecting it; a
    /// click there does nothing. Its buttons took their presses before.
    /// Returns whether the press was the status line's.
    pub(super) fn status_line_mouse(
        &mut self,
        kind: MouseEventKind,
        column: u16,
        row: u16,
    ) -> bool {
        let line = self.areas.status_line;
        if kind != MouseEventKind::Down(MouseButton::Left) || !contains(line, column, row) {
            return false;
        }
        let Some(line) = line else {
            return false;
        };
        self.start_dock_selection(line, Position::new(column, row), None);
        true
    }

    /// Whether a screen cell holds docked text a selection can take: the
    /// to-do drawer, the queued-messages panel or the status line.
    #[must_use]
    pub(super) fn dock_text_at(&self, column: u16, row: u16) -> bool {
        contains(self.todo_drawer_body(), column, row)
            || self.queue_text_at(column, row)
            || contains(self.areas.status_line, column, row)
    }
}
