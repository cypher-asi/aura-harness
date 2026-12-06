//! How many of a channel's agents are at work, which its CHANNELS row
//! ends in while that is above 0, and the card of them the pointer on
//! that count opens (`renderer::channel_active_card`).
//!
//! A member counts while [`App::agent_thinking`] says so, the rule the
//! row's spinner follows: its turn, command or task runs, or it is the
//! agent on screen with a turn under way. Programmed rows (the merge
//! runner, the supervisor) are not agents at work and never count;
//! archived members are not in the list at all.
//!
//! The count is drawn as the row's end, ` N ` flush with the list's right
//! edge (`RowEnd::Text`), and its cells are the hover target
//! ([`HoverTarget::ChannelActive`]): the card is open while the pointer is
//! on them, and closes when it leaves them or the window, or the count
//! drops to 0.

use super::ChannelRow;
use crate::app::{contains, App, HoverTarget};
use crate::events::{AgentSummary, ChannelSummary};

impl App {
    /// The members of `channel` at work now, in list order.
    #[must_use]
    pub(crate) fn channel_active_members<'a>(
        &self,
        channel: &'a ChannelSummary,
    ) -> Vec<&'a AgentSummary> {
        channel
            .members
            .iter()
            .filter(|member| member.system.is_none() && self.agent_thinking(member))
            .collect()
    }

    /// What `channel`'s row ends in: how many of its agents are at work,
    /// when any are.
    #[must_use]
    pub(crate) fn channel_active_count(&self, channel: &ChannelSummary) -> Option<String> {
        let count = self.channel_active_members(channel).len();
        (count > 0).then(|| count.to_string())
    }

    /// The channel row `index` of the list, when it is a channel's.
    fn channel_of_row(&self, index: usize) -> Option<&ChannelSummary> {
        match self.channels.rows.get(index)? {
            ChannelRow::Channel(at) => self.channels.list.get(*at),
            ChannelRow::Group(_) | ChannelRow::Setup(_) => None,
        }
    }

    /// The row whose count of agents at work is under the cell (`column`,
    /// `row`): its ` N ` at the right end of the list's rows.
    #[must_use]
    pub(in crate::app) fn channel_active_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .channels
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.channels.scroll + usize::from(row - rows.y);
        let count = self.channel_of_row(index).and_then(|channel| {
            // Only a channel with agents at work has a count to point at.
            self.channel_active_count(channel)
        })?;
        let cells = u16::try_from(count.chars().count() + 2).ok()?;
        let right = rows.x + rows.width;
        (column >= right.saturating_sub(cells)).then_some(index)
    }

    /// The channel whose card of agents at work is open: the pointer is
    /// on its count and some of them still work.
    #[must_use]
    pub(crate) fn hovered_channel_active(&self) -> Option<(usize, &ChannelSummary)> {
        let Some(HoverTarget::ChannelActive(index)) = self.hover() else {
            return None;
        };
        let channel = self.channel_of_row(index)?;
        self.channel_active_count(channel).map(|_| (index, channel))
    }

    /// Where the list's rows were drawn this frame.
    #[must_use]
    pub(crate) const fn channel_rows_area(&self) -> Option<ratatui::layout::Rect> {
        self.channels.rows_area
    }
}
