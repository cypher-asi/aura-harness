//! Dragging a channel up or down CHANNELS, on the shared reorder pieces
//! (see `app::reorder`).
//!
//! A press on a channel's row does not open it at once: it waits to see
//! whether the pointer moves. Let go on the row it went down on, it is a
//! click and opens the channel as before. Moved to another row, it is a
//! drag: the channel takes the place of the one under the pointer, the
//! list is drawn again at every step, and held past the list's top or
//! bottom it scrolls the list. A group's heading is no handle, and while
//! the search filters the list no channel moves. A channel moves only within its section (ungrouped,
//! or its group); "Move to group" in its menu moves it between them.
//!
//! A drag changes neither the open channel nor the highlighted one, only
//! where they are listed. On release the order is kept on the App and
//! written with the rest of the saved selection (`LastSelection`), so it
//! is the user's own and survives a restart; the channels themselves and
//! their ids are left alone, and nothing goes to the session. Esc puts
//! the order back as it was when the press began.

use crate::app::reorder::{order_by, ReorderHit, ReorderPress};
use crate::app::wheel_views::WheelList;
use crate::app::{AgentsTab, App};
use ratatui::layout::Rect;

impl App {
    /// Take a press on a channel's row of CHANNELS, leaving what a click
    /// does for the release. Returns whether it was on one.
    pub(in crate::app) fn press_channel(&mut self, column: u16, row: u16) -> bool {
        if self.agents_tab != AgentsTab::Channels {
            return false;
        }
        let Some(id) = self
            .channel_row_at(column, row)
            .and_then(|index| self.channels.channel_on_row(index))
            .map(|channel| channel.id.clone())
        else {
            return false;
        };
        let before = self.channel_ids();
        self.channels.drag = Some(ReorderPress::new(id, row, before));
        true
    }

    /// The pointer moved to `row` with the button down on a channel.
    /// Returns whether one is pressed, which keeps the drag from
    /// selecting text. While the search filters the list nothing moves:
    /// the rows it hides would leave where a channel lands unclear.
    pub(in crate::app) fn drag_channel(&mut self, row: u16) -> bool {
        let filtered = self.channels.is_filtered();
        let Some(press) = self.channels.drag.as_mut() else {
            return false;
        };
        if !filtered && press.step(row) {
            let id = press.key.clone();
            let swapped = self.move_channel_under(&id, row);
            if let Some(press) = self.channels.drag.as_mut() {
                press.swapped(swapped);
            }
        }
        true
    }

    /// The button came up. A press that never left its row opens the
    /// channel, as a click does; a drag keeps the new order. Returns
    /// whether a channel was pressed.
    pub(in crate::app) fn release_channel(&mut self) -> bool {
        let Some(press) = self.channels.drag.take() else {
            return false;
        };
        if press.moved {
            self.channels.saved_order = self.channel_ids();
        } else if let Some(row) = self.channels.row_of_channel(&press.key) {
            self.channels.set_selected(row);
            self.activate_channel_row();
        }
        true
    }

    /// Esc mid-drag: the list goes back to the order it had at the press.
    /// Returns whether a channel was pressed.
    pub(crate) fn cancel_channel_drag(&mut self) -> bool {
        let Some(press) = self.channels.drag.take() else {
            return false;
        };
        let lit = self.lit_channel_id();
        order_by(&mut self.channels.list, &press.before, |channel| {
            &channel.id
        });
        self.channels.arrange();
        self.relight_channel(lit);
        true
    }

    /// Whether a channel is being dragged, not just pressed.
    #[must_use]
    pub(crate) fn channel_dragging(&self) -> bool {
        self.channels.drag.as_ref().is_some_and(|press| press.moved)
    }

    /// The rows the list is drawn in and the pointer's screen row, while a
    /// channel is dragged.
    pub(crate) fn channel_drag_view(&self) -> Option<(Rect, u16)> {
        let press = self.channels.drag.as_ref().filter(|press| press.moved)?;
        Some((self.channels.rows_area?, press.pointer))
    }

    /// Where a channel drag stands, for drawing it: the dragged row and
    /// the row under the pointer, as list rows.
    #[must_use]
    pub(crate) fn channel_drag_hit(&self) -> Option<ReorderHit> {
        let press = self.channels.drag.as_ref().filter(|press| press.moved)?;
        let from = self.channels.row_of_channel(&press.key)?;
        let target = self.channel_row_under(press.pointer).map(|at| at..at + 1);
        Some(ReorderHit::new(from..from + 1, target, press.swapped_down))
    }

    /// Scroll the list `delta` rows under a held drag, as the wheel does.
    pub(crate) fn scroll_channel_rows(&mut self, delta: isize) {
        let visible = self
            .channels
            .rows_area
            .map_or(1, |rows| usize::from(rows.height));
        let last = self.channels.rows.len().saturating_sub(visible);
        let scroll = self.wheel_list(WheelList::Channels, self.channels.scroll, delta);
        self.channels.scroll = scroll.min(last);
    }

    /// The order CHANNELS was dragged into, by id; empty until a drag.
    #[must_use]
    pub fn channel_order(&self) -> &[String] {
        &self.channels.saved_order
    }

    /// Show every channel list from here on in `order`, as a restored
    /// selection says, and the list shown now.
    pub fn set_channel_order(&mut self, order: Vec<String>) {
        self.channels.saved_order = order;
        let lit = self.lit_channel_id();
        let order = &self.channels.saved_order;
        order_by(&mut self.channels.list, order, |channel| &channel.id);
        self.channels.arrange();
        self.relight_channel(lit);
    }

    /// Move channel `id` into the place of the channel drawn at screen
    /// `row`, the highlight staying on the channel it was on. A channel
    /// stays in its section: over a heading, a gap or a channel of another
    /// section it does not move. Returns `Some(true)` when it moved down,
    /// `Some(false)` up.
    fn move_channel_under(&mut self, id: &str, row: u16) -> Option<bool> {
        let under = self.channel_row_under(row)?;
        let target = self.channels.channel_on_row(under)?.id.clone();
        if target == id || !self.channels.same_section(id, &target) {
            return None;
        }
        let at = self.channel_index(&target)?;
        let from = self.channel_index(id)?;
        let lit = self.lit_channel_id();
        let channel = self.channels.list.remove(from);
        self.channels.list.insert(at, channel);
        self.channels.arrange();
        self.relight_channel(lit);
        Some(from < at)
    }

    /// The row under screen `row`, clamped to the list's rows: a pointer
    /// past the list's edge is over its first or last row shown.
    fn channel_row_under(&self, row: u16) -> Option<usize> {
        let rows = self.channels.rows_area?;
        let last = rows.y.saturating_add(rows.height.saturating_sub(1));
        let index = self.channels.scroll + usize::from(row.clamp(rows.y, last) - rows.y);
        Some(index.min(self.channels.rows.len().checked_sub(1)?))
    }

    fn channel_ids(&self) -> Vec<String> {
        self.channels.list.iter().map(|c| c.id.clone()).collect()
    }

    fn channel_index(&self, id: &str) -> Option<usize> {
        self.channels
            .list
            .iter()
            .position(|channel| channel.id == id)
    }

    /// The channel the highlight is on, by id; `None` on the search row's "+"
    /// or a group's heading.
    fn lit_channel_id(&self) -> Option<String> {
        let state = &self.channels;
        state.channel_on_row(state.selected).map(|c| c.id.clone())
    }

    /// Put the highlight back on channel `id` wherever it is listed now.
    fn relight_channel(&mut self, id: Option<String>) {
        if let Some(row) = id.and_then(|id| self.channels.row_of_channel(&id)) {
            self.channels.selected = row;
        }
    }
}

#[cfg(test)]
mod tests;
