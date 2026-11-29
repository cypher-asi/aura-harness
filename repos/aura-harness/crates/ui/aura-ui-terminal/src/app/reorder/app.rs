//! The App's side of reordering: what every list's drag shares while it
//! is held, whichever list it is in.

use super::{edge_step, order_by, EDGE_SCROLL_MOST};
use crate::app::{App, SELECTION_SCROLL_EVERY};
use std::time::Instant;

impl App {
    /// Whether an item of any list is being dragged, not just pressed:
    /// the desktop shows the grabbing pointer.
    #[must_use]
    pub fn list_dragging(&self) -> bool {
        self.project_dragging() || self.channel_dragging()
    }

    /// Esc while a drag is held: put the list back in the order it had
    /// when the press began and forget the press, saving nothing. Returns
    /// whether there was one to cancel.
    pub(crate) fn cancel_reorder(&mut self) -> bool {
        if let Some(press) = self.project_list.project_press.take() {
            order_by(&mut self.agents, &press.before, |agent| &agent.id);
            self.project_list.project_moves += 1;
            self.ticks.redraw = true;
            return true;
        }
        if self.cancel_channel_drag() {
            self.ticks.redraw = true;
            return true;
        }
        false
    }

    /// A drag held past its list's top or bottom scrolls the list, a step
    /// every [`SELECTION_SCROLL_EVERY`], and moves the dragged item on
    /// under the pointer, so it can go where the list does not show yet.
    pub(crate) fn reorder_tick(&mut self) {
        let Some((view, pointer)) = self.held_drag_view() else {
            self.ticks.reorder_scrolled = None;
            return;
        };
        let step = edge_step(view, pointer, EDGE_SCROLL_MOST);
        if step == 0 {
            self.ticks.reorder_scrolled = None;
            return;
        }
        let due = self
            .ticks
            .reorder_scrolled
            .is_none_or(|at| at.elapsed() >= SELECTION_SCROLL_EVERY);
        if !due {
            return;
        }
        self.ticks.reorder_scrolled = Some(Instant::now());
        if self.project_dragging() {
            self.scroll_project_rows(step);
            self.drag_project(pointer);
        } else {
            self.scroll_channel_rows(step);
            self.drag_channel(pointer);
        }
        self.ticks.redraw = true;
    }

    /// The rows of the list a drag is held in, as drawn, and the screen
    /// row of the pointer; `None` with no drag held.
    fn held_drag_view(&self) -> Option<(ratatui::layout::Rect, u16)> {
        if let Some(press) = self.project_list.project_press.as_ref().filter(|p| p.moved) {
            return Some((self.areas.agent_rows?, press.pointer));
        }
        self.channel_drag_view()
    }
}
