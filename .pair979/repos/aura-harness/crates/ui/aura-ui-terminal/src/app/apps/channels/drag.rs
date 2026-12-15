//! Dragging in CHANNELS, on the shared reorder pieces (see
//! `app::reorder`): a channel up or down the list, into, between and out
//! of groups, and a group, with its channels, up or down among the
//! groups.
//!
//! A press on a channel's row or a group's heading does not act at once:
//! it waits to see whether the pointer moves. Let go on the row it went
//! down on, it is a click: a channel opens, a heading folds or opens its
//! group. Moved to another row, it is a drag, and the list is drawn again
//! at every step (see `moves` for where each lands). Held past the
//! list's top or bottom it scrolls the list, and while the search
//! filters the list nothing moves.
//!
//! A drag changes neither the open channel nor the highlighted row, only
//! where they are listed and which group a channel is in. On release the
//! order is kept on the App and written with the rest of the saved
//! selection (`LastSelection`), with the groups as the drag left them, so
//! both are the user's own and survive a restart; the channels themselves
//! and their ids are left alone, and nothing goes to the session. Esc
//! puts the order and the groups back as they were when the press began.

mod moves;
#[cfg(test)]
mod tests;

use super::groups::ChannelGroups;
use super::ChannelRow;
use crate::app::reorder::{order_by, ReorderHit, ReorderPress};
use crate::app::wheel_views::WheelList;
use crate::app::{AgentsTab, App};
use ratatui::layout::Rect;

/// What the left button went down on in CHANNELS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pressed {
    /// A channel's row, by channel id
    Channel(String),
    /// A group's heading, by group id
    Group(String),
}

/// A press in CHANNELS, and the groups as they were when it began: Esc
/// puts them back with the order.
#[derive(Debug, Clone)]
pub(super) struct ChannelDrag {
    press: ReorderPress<Pressed>,
    groups: ChannelGroups,
}

impl App {
    /// Take a press on a channel's row or a group's heading in CHANNELS,
    /// leaving what a click does for the release. Returns whether it was
    /// on one.
    pub(in crate::app) fn press_channel(&mut self, column: u16, row: u16) -> bool {
        if self.agents_tab != AgentsTab::Channels {
            return false;
        }
        let Some(pressed) = self
            .channel_row_at(column, row)
            .and_then(|index| self.pressed_on(index))
        else {
            return false;
        };
        let before = self.channel_ids();
        self.channels.drag = Some(ChannelDrag {
            press: ReorderPress::new(pressed, row, before),
            groups: self.channels.groups.clone(),
        });
        true
    }

    /// What a press on list row `index` takes hold of; the search row's
    /// "+" is no handle.
    fn pressed_on(&self, index: usize) -> Option<Pressed> {
        let state = &self.channels;
        match state.rows.get(index)? {
            ChannelRow::Channel(at) => {
                (state.list.get(*at)).map(|channel| Pressed::Channel(channel.id.clone()))
            }
            ChannelRow::Group(id) => Some(Pressed::Group(id.clone())),
            ChannelRow::Setup(_) => None,
        }
    }

    /// The pointer moved to `row` with the button down on a channel or a
    /// heading. Returns whether one is pressed, which keeps the drag from
    /// selecting text. While the search filters the list nothing moves:
    /// the rows it hides would leave where a row lands unclear.
    pub(in crate::app) fn drag_channel(&mut self, row: u16) -> bool {
        let filtered = self.channels.is_filtered();
        let Some(drag) = self.channels.drag.as_mut() else {
            return false;
        };
        if !filtered && drag.press.step(row) {
            let swapped = match drag.press.key.clone() {
                Pressed::Channel(id) => self.move_channel_under(&id, row),
                Pressed::Group(id) => self.move_group_under(&id, row),
            };
            if let Some(drag) = self.channels.drag.as_mut() {
                drag.press.swapped(swapped);
            }
        }
        true
    }

    /// The button came up. A press that never left its row acts as a
    /// click: a channel opens, a heading folds or opens its group. A drag
    /// keeps the new order; the groups already are as it left them.
    /// Returns whether anything was pressed.
    pub(in crate::app) fn release_channel(&mut self) -> bool {
        let Some(drag) = self.channels.drag.take() else {
            return false;
        };
        if drag.press.moved {
            self.channels.saved_order = self.channel_ids();
            return true;
        }
        let row = match &drag.press.key {
            Pressed::Channel(id) => self.channels.row_of_channel(id),
            Pressed::Group(id) => self.channels.row_of_group(id),
        };
        if let Some(row) = row {
            self.channels.set_selected(row);
            self.activate_channel_row();
        }
        true
    }

    /// Esc mid-drag: the list goes back to the order and the groups it had
    /// at the press. Returns whether anything was pressed.
    pub(crate) fn cancel_channel_drag(&mut self) -> bool {
        let Some(ChannelDrag { press, groups }) = self.channels.drag.take() else {
            return false;
        };
        self.channels.rearrange(|state| {
            order_by(&mut state.list, &press.before, |channel| &channel.id);
            state.groups = groups;
        });
        true
    }

    /// Whether a channel or group is being dragged, not just pressed.
    #[must_use]
    pub(crate) fn channel_dragging(&self) -> bool {
        self.channel_press().is_some()
    }

    /// The press of a drag under way; `None` for a mere press.
    fn channel_press(&self) -> Option<&ReorderPress<Pressed>> {
        (self.channels.drag.as_ref())
            .map(|drag| &drag.press)
            .filter(|press| press.moved)
    }

    /// The rows the list is drawn in and the pointer's screen row, while a
    /// channel or group is dragged.
    pub(crate) fn channel_drag_view(&self) -> Option<(Rect, u16)> {
        let press = self.channel_press()?;
        Some((self.channels.rows_area?, press.pointer))
    }

    /// Where a drag stands, for drawing it, as list rows: the dragged
    /// channel's row or group's block, and the row or block under the
    /// pointer it goes to.
    #[must_use]
    pub(crate) fn channel_drag_hit(&self) -> Option<ReorderHit> {
        let press = self.channel_press()?;
        let state = &self.channels;
        let under = self.channel_row_under(press.pointer);
        let (dragged, target) = match &press.key {
            Pressed::Channel(id) => {
                let from = state.row_of_channel(id)?;
                (from..from + 1, under.map(|at| at..at + 1))
            }
            Pressed::Group(id) => {
                let target = (under.and_then(|at| state.group_at_row(at)))
                    .and_then(|group| state.group_rows(group));
                (state.group_rows(id)?, target)
            }
        };
        Some(ReorderHit::new(dragged, target, press.swapped_down))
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
        self.channels.rearrange(|state| {
            order_by(&mut state.list, &state.saved_order, |channel| &channel.id);
        });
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
}
