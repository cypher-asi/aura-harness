//! The rows of the CHANNELS list, once the user has groups.
//!
//! The list keeps its channels in their sections: the ungrouped channels
//! first, with no heading, then each group in the order it was made, a
//! blank row and its heading above its channels. A folded group shows its
//! heading alone. Inside a section, channels keep the user's dragged
//! order. With no groups the rows are the channels, one each, as before
//! groups came.
//!
//! ```text
//!  #  zode
//!
//!  ▾  COMPANIES
//!  #  acme
//!
//!  ▸  PERSONAL
//! ```
//!
//! The list's highlight, scroll and hover are rows of this layout, and
//! "+ New channel" is the row past the last (`rows.len()`). The rows are
//! laid out again ([`ChannelState::arrange`]) whenever the channels, their
//! order, the groups or a fold change, the highlight staying on what it
//! was on.

use super::ChannelState;
use crate::app::{contains, App, ChannelGroup};
use crate::events::ChannelSummary;
use std::collections::HashMap;

/// One row of CHANNELS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChannelRow {
    /// A channel, by its index in the list
    Channel(usize),
    /// The blank row above a group's heading
    Gap,
    /// A group's heading, by the group's id
    Group(String),
}

/// What the highlight is on, to put it back there once the rows move.
enum Lit {
    Channel(String),
    Group(String),
    NewChannel,
    Row(usize),
}

impl ChannelState {
    /// Sort the channels into their sections and lay the rows out again,
    /// the highlight staying on what it was on.
    pub(super) fn arrange(&mut self) {
        let lit = self.lit();
        let sections = sections(self.groups.as_slice());
        let section = |channel: &ChannelSummary| sections.get(channel.id.as_str()).copied();
        // Stable: inside a section the dragged order stays.
        self.list
            .sort_by_key(|channel| section(channel).map_or(0, |at| at + 1));
        let mut rows: Vec<ChannelRow> = (0..self.list.len())
            .filter(|&index| section(&self.list[index]).is_none())
            .map(ChannelRow::Channel)
            .collect();
        for (at, group) in self.groups.as_slice().iter().enumerate() {
            if !rows.is_empty() {
                rows.push(ChannelRow::Gap);
            }
            rows.push(ChannelRow::Group(group.id.clone()));
            if !group.folded {
                let inside = (0..self.list.len())
                    .filter(|&index| section(&self.list[index]) == Some(at))
                    .map(ChannelRow::Channel);
                rows.extend(inside);
            }
        }
        self.rows = rows;
        self.relight(lit);
    }

    /// What the highlight is on.
    fn lit(&self) -> Lit {
        match self.rows.get(self.selected) {
            Some(ChannelRow::Channel(index)) => self
                .list
                .get(*index)
                .map_or(Lit::Row(self.selected), |c| Lit::Channel(c.id.clone())),
            Some(ChannelRow::Group(id)) => Lit::Group(id.clone()),
            Some(ChannelRow::Gap) => Lit::Row(self.selected),
            None => Lit::NewChannel,
        }
    }

    /// Put the highlight back on `lit` wherever it is now: a channel in a
    /// folded group on its group's heading.
    fn relight(&mut self, lit: Lit) {
        let row = match lit {
            Lit::Channel(id) => self.row_of_channel(&id).or_else(|| {
                let group = self.groups.group_of(&id)?.to_owned();
                self.row_of_group(&group)
            }),
            Lit::Group(id) => self.row_of_group(&id),
            Lit::NewChannel => Some(self.rows.len()),
            Lit::Row(row) => Some(row),
        };
        self.selected = row.unwrap_or(self.selected).min(self.rows.len());
    }

    /// The row channel `id` is on, unless it is hidden in a folded group.
    pub(super) fn row_of_channel(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|row| match row {
            ChannelRow::Channel(index) => self.list.get(*index).is_some_and(|c| c.id == id),
            _ => false,
        })
    }

    /// The row of group `id`'s heading.
    pub(super) fn row_of_group(&self, id: &str) -> Option<usize> {
        let heading = ChannelRow::Group(id.to_owned());
        self.rows.iter().position(|row| *row == heading)
    }

    /// The channel on row `row`, if a channel is there.
    pub(super) fn channel_on_row(&self, row: usize) -> Option<&ChannelSummary> {
        match self.rows.get(row)? {
            ChannelRow::Channel(index) => self.list.get(*index),
            ChannelRow::Gap | ChannelRow::Group(_) => None,
        }
    }

    /// Whether channels `a` and `b` are in the same section: both
    /// ungrouped or in one group.
    pub(super) fn same_section(&self, a: &str, b: &str) -> bool {
        self.groups.group_of(a) == self.groups.group_of(b)
    }
}

/// The index of the group each grouped channel is in, by channel id.
fn sections(groups: &[ChannelGroup]) -> HashMap<&str, usize> {
    let mut sections = HashMap::new();
    for (at, group) in groups.iter().enumerate() {
        for id in &group.channels {
            sections.entry(id.as_str()).or_insert(at);
        }
    }
    sections
}

impl App {
    /// The rows of CHANNELS, in order; "+ New channel" is past the last.
    #[must_use]
    pub(crate) fn channel_rows(&self) -> &[ChannelRow] {
        &self.channels.rows
    }

    /// The channel group `id`.
    #[must_use]
    pub(crate) fn channel_group(&self, id: &str) -> Option<&ChannelGroup> {
        self.channels.groups.get(id)
    }

    /// How many listed channels group `id` holds, folded or not. An
    /// archived channel is not listed, so it isn't counted.
    #[must_use]
    pub(crate) fn channel_group_count(&self, id: &str) -> usize {
        let state = &self.channels;
        (state.list.iter())
            .filter(|channel| state.groups.group_of(&channel.id) == Some(id))
            .count()
    }

    /// Whether a screen cell is on CHANNELS' rows or "+ New channel",
    /// a channel there or not.
    pub(in crate::app) fn on_channel_list(&self, column: u16, row: u16) -> bool {
        let state = &self.channels;
        contains(state.rows_area, column, row) || contains(state.new_channel_area, column, row)
    }

    /// Highlight row `row` of CHANNELS, as a right click on it does.
    pub(in crate::app) fn select_channel_row(&mut self, row: usize) {
        self.channels.set_selected(row);
    }
}

#[cfg(test)]
mod tests;
