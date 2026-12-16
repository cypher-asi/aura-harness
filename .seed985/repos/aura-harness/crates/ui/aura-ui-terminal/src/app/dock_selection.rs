//! Text selection in the rows docked under the chat (the to-do drawer,
//! the queued-messages panel and the status line under the input), and
//! the click a press on a selectable row holds until the button comes up,
//! there and in the side and Record panels.
//!
//! These rows reuse the grid's selection ([`Selection`]), its colors
//! ([`Selection::highlight`]) and its copy, as the chat and the side
//! panels do. What differs is that an item there also acts on a click: a
//! press starts a selection and keeps what a click would do
//! ([`HeldClick`]) until the button comes up. Let go on the cell it went
//! down on and the click runs; dragged to another cell, the text is
//! selected and copied and nothing is clicked.
//!
//! A side or Record panel's row or link holds its click the same way
//! ([`App::press_or_hold`]), so a selection started on it never changes
//! what it is drawn over: no highlight moves, no list scrolls to follow
//! one, and nothing opens over the chat while the text is dragged.
//! Tabs, buttons and fold headings still act on the press.
//!
//! The to-do drawer's and the queue's entries scroll under a selection
//! started in them, by the wheel or by a drag held past their top or
//! bottom (`dock_scroll`, `drag_scroll`), and the selection stays on its
//! text. In the queue a drag on an entry's text only selects, across
//! entries too; an entry is moved by its icon column, its drag handle
//! (`queue_panel::mouse`).
//!
//! Invariants:
//! - A docked selection is held with `SelectionState::docked` set, so the
//!   chat's overlay never draws it; each drawer draws it over its own rows
//!   before they are copied into its band (`App::dock_band`), so a front
//!   end that stretches the rows shows it on them.
//! - A selection started anywhere else resets `docked` and the held
//!   click (`App::new_selection`, `SelectionState::clear`), before a
//!   panel's press holds its own.

use super::dock_scroll::{DockList, ViewOwner};
use super::panel_input::{ItemPart, TargetKind};
use super::selection::Selection;
use super::{contains, App, Pane, TodoHit};
use crate::Theme;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

/// What a press on a selectable row does if the button comes up without
/// the pointer having moved off its cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HeldClick {
    /// Open what a to-do drawer row opens: the item's agent, or the merge
    /// runner at a merge
    TodoItem(TodoHit),
    /// Open the queued entry with this id in full ([`App::open_queued`])
    QueueEntry(u64),
    /// Press a side or Record panel's row or link at `at`
    /// ([`App::panel_press_at`])
    Panel { pane: Pane, at: Position },
}

impl App {
    /// A left press at `column`, `row` of `pane`, a side or Record panel,
    /// after a selection may have started there: on a row or a link the
    /// click waits for the release ([`HeldClick::Panel`]); anything else
    /// (a tab, a button, a fold heading) acts now.
    pub(super) fn press_or_hold(&mut self, pane: Pane, column: u16, row: u16) {
        let holds = self.select.selecting.is_some()
            && self
                .panel_target_at(column, row)
                .filter(|target| target.pane == pane)
                .is_some_and(|target| {
                    matches!(
                        target.kind,
                        TargetKind::Item {
                            part: ItemPart::Row,
                            ..
                        } | TargetKind::Link { .. }
                    )
                });
        if holds {
            let at = Position::new(column, row);
            self.select.held_click = Some(HeldClick::Panel { pane, at });
        } else {
            self.panel_press_at(pane, column, row);
        }
    }

    /// Start a selection of the docked rows at `at`, with `click` to run
    /// if the press turns out to be a plain click. In the entries `list`
    /// drew last frame it is held in their rows and scrolls with them;
    /// anywhere else it is held in `bounds` as they stand. The input's
    /// selection goes, so a copy takes what was selected last.
    pub(super) fn start_dock_selection(
        &mut self,
        (list, bounds): (Option<DockList>, Rect),
        at: Position,
        click: Option<HeldClick>,
    ) {
        self.clear_selection();
        self.clear_input_selection();
        let view = list.and_then(|list| {
            let view = self.dock_view(list).filter(|view| view.rows.contains(at))?;
            Some((list, view.rows, view.top()))
        });
        let selection = match view {
            Some((list, rows, top)) => {
                self.select.scroll_view = Some(ViewOwner::Dock(list));
                Selection::new(rows, top, at)
            }
            None => Selection::new(bounds, 0, at),
        };
        self.select.selection = Some(selection);
        self.select.selecting = Some(at);
        self.select.docked = true;
        self.select.held_click = click;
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
    /// (none on the status line), in a side or Record panel the row's or
    /// link's; elsewhere a link or an activity row. A link opens on
    /// release rather than press, so a drag that starts on one selects
    /// its text.
    pub(super) fn finish_selection(&mut self, column: u16, row: u16) {
        let click = self.select.held_click.take();
        let docked = self.select.docked;
        if self.end_selection_at(Position::new(column, row)) {
            return;
        }
        match click {
            Some(HeldClick::TodoItem(hit)) => self.open_todo_hit(hit),
            Some(HeldClick::QueueEntry(id)) => self.open_queued(id),
            Some(HeldClick::Panel { pane, at }) => self.panel_press_at(pane, at.x, at.y),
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
        self.start_dock_selection((None, line), Position::new(column, row), None);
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
