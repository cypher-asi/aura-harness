//! Mouse handling for the queued-messages panel: presses, drags and hover.
//!
//! A press on an entry's text starts selecting it
//! ([`App::start_dock_selection`]), in the rows of every entry drawn, and
//! keeps the click ([`HeldClick::QueueEntry`]): a drag only selects, and
//! the shared selection takes it from there (scrolling the entries when
//! held past them, copying on release, opening the entry after a plain
//! click). A text drag never moves an entry.
//!
//! A press on an entry's icon column, its drag handle, records the press
//! instead. Dragged off the entry's rows it moves the entry, the drop rail
//! showing where it lands; the release drops it there, or, after a plain
//! click, opens the entry.

use super::{QueuePart, QueuePress, QueueSpot};
use crate::app::dock_selection::HeldClick;
use crate::app::{contains, App, DockList};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Position;

impl App {
    /// Take a mouse event aimed at the panel. Returns whether the panel
    /// used it; a pointer move is never used up, so the rest of the screen
    /// still sees where the pointer went.
    pub(in crate::app) fn queue_mouse(
        &mut self,
        kind: MouseEventKind,
        column: u16,
        row: u16,
    ) -> bool {
        match kind {
            MouseEventKind::Down(button) => {
                // A press left over from a release we never saw ends here.
                self.queue_panel.press = None;
                if button != MouseButton::Left {
                    return false;
                }
                let Some(spot) = self.queue_spot_at(column, row) else {
                    return false;
                };
                self.clear_selection();
                self.click_queue_spot(spot, column, row);
                self.queue_panel.hover = self.queue_spot_at(column, row);
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => self.drag_queue_press(row),
            MouseEventKind::Up(button) => {
                let press = self.queue_panel.press.take();
                let press = press.filter(|_| button == MouseButton::Left);
                if let Some(press) = &press {
                    self.release_queue_row(press);
                }
                // What a text selection lit as it was pressed stays lit
                // for the frame its copy is taken from.
                if !self.selection_docked() || self.select.selecting.is_none() {
                    self.queue_panel.hover = self.queue_spot_at(column, row);
                }
                press.is_some()
            }
            MouseEventKind::Moved => {
                // A move reports no button down, so the release was lost.
                self.queue_panel.press = None;
                self.queue_panel.hover = self.queue_spot_at(column, row);
                false
            }
            MouseEventKind::Drag(_) => {
                self.queue_panel.press = None;
                false
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.wheel_queue(kind, column, row)
            }
            _ => false,
        }
    }

    /// The pointer dragged to `row` with the button down after a press on
    /// an entry's handle: off the entry's rows it moves the entry. Returns
    /// whether there was such a press.
    fn drag_queue_press(&mut self, row: u16) -> bool {
        let Some(press) = self.queue_panel.press.as_mut() else {
            return false;
        };
        press.moved |= !(press.rows.y..press.rows.bottom()).contains(&row);
        press.pointer = row;
        if press.moved {
            self.queue_panel.hover = None;
        }
        true
    }

    /// The wheel over the entries while some are off screen: an entry a
    /// notch. Returns whether it was over them.
    fn wheel_queue(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        if !contains(self.queue_scroll_rows(), column, row) {
            return false;
        }
        // A selection in the entries scrolls with them; any other docked
        // one would sit on entries scrolled under it.
        self.keep_or_clear_docked_selection(DockList::Queue);
        self.scroll_queue(if kind == MouseEventKind::ScrollUp {
            -1
        } else {
            1
        });
        true
    }

    /// A left press on `spot`, at screen cell `column`, `row`: the header
    /// folds or opens the panel, `+N more` expands it or shows the next
    /// entries, `Show less` goes back to the first view, and an entry's
    /// row is pressed.
    fn click_queue_spot(&mut self, spot: QueueSpot, column: u16, row: u16) {
        match spot {
            QueueSpot::Header => self.toggle_queue_collapsed(),
            QueueSpot::More => self.queue_more(),
            QueueSpot::Less => {
                self.show_less_queue();
            }
            QueueSpot::Row { id, part } => self.press_queue_row(id, part, column, row),
        }
    }

    /// A left press on `part` of entry `id`, at screen cell `column`,
    /// `row`: an action runs, the text starts a selection that opens the
    /// entry if it is let go as a click, and the handle waits for the
    /// release.
    fn press_queue_row(&mut self, id: u64, part: QueuePart, column: u16, row: u16) {
        let areas = &self.queue_panel.areas.rows;
        let Some(rows) = areas.iter().find(|area| area.id == id).map(|area| area.row) else {
            return;
        };
        match part {
            QueuePart::SendNow => self.send_queued_item_now(id),
            QueuePart::Edit => self.start_queue_edit(id),
            QueuePart::Remove => self.remove_queued(id),
            QueuePart::Body => {
                let at = Position::new(column, row);
                let click = Some(HeldClick::QueueEntry(id));
                self.start_dock_selection((Some(DockList::Queue), rows), at, click);
            }
            QueuePart::Handle => {
                self.queue_panel.press = Some(QueuePress {
                    id,
                    rows,
                    pointer: row,
                    moved: false,
                });
            }
        }
    }

    /// The button came up after a press on an entry's handle: a drag off
    /// the entry drops it at the row under the pointer, and a click opens
    /// the entry in full ([`App::open_queued`]); the keyboard stays with
    /// the input.
    fn release_queue_row(&mut self, press: &QueuePress) {
        if !press.moved {
            self.open_queued(press.id);
        } else if let Some(to) = self.queue_index_at_row(press.pointer) {
            self.move_queued(press.id, to);
        }
    }

    /// Whether a screen cell is on the panel's text: its header, an
    /// entry's rows or `Show less`.
    #[must_use]
    pub(in crate::app) fn queue_text_at(&self, column: u16, row: u16) -> bool {
        let areas = &self.queue_panel.areas;
        contains(areas.header, column, row)
            || contains(areas.less, column, row)
            || areas
                .rows
                .iter()
                .any(|area| contains(Some(area.row), column, row))
    }
}
