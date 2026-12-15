//! The rows of the CHANNELS list, once the user has groups.
//!
//! The list keeps its channels in their sections: the ungrouped channels
//! first, with no heading, then each group in the user's order, its
//! heading above its channels, with no blank row between one section's
//! last row and the next heading. A folded group shows its heading
//! alone. Inside a section, channels keep the user's dragged order. With
//! no groups the rows are the channels, one each, as before groups came.
//!
//! ```text
//!  #  zode
//!  ▾  COMPANIES
//!  #  acme
//!  ▸  PERSONAL
//! ```
//!
//! A new channel whose repo the session is setting up has a row of its
//! own after the ungrouped channels, where the channel will be listed
//! once it is made (see `setups`). Nothing acts on it.
//!
//! While the search filters the list, only the channels whose slug holds
//! the query have rows, and a group's heading shows only over a match,
//! its channels shown whether it is folded or not.
//!
//! The list's highlight, scroll and hover are rows of this layout, and
//! the search row's "+" (a new channel) is the row past the last
//! (`rows.len()`). The rows are
//! laid out again ([`ChannelState::arrange`]) whenever the channels, their
//! order, the groups or a fold change, the highlight staying on what it
//! was on.

use super::ChannelState;
use crate::app::list_search::name_matches;
use crate::app::{contains, App, ChannelGroup};
use crate::events::ChannelSummary;
use std::collections::HashMap;
use std::ops::Range;

/// One row of CHANNELS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChannelRow {
    /// A channel, by its index in the list
    Channel(usize),
    /// A group's heading, by the group's id
    Group(String),
    /// A new channel whose repo is being set up, by its index in the
    /// set-ups (see `setups`)
    Setup(usize),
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
        self.rearrange(|_| {});
    }

    /// Make `change` to the channels' order or the groups, then sort the
    /// channels into their sections and lay the rows out again, the
    /// highlight staying on the channel or heading it was on.
    pub(super) fn rearrange(&mut self, change: impl FnOnce(&mut Self)) {
        let lit = self.lit();
        change(self);
        let sections = sections(self.groups.as_slice());
        let section = |channel: &ChannelSummary| sections.get(channel.id.as_str()).copied();
        // Stable: inside a section the dragged order stays.
        self.list
            .sort_by_key(|channel| section(channel).map_or(0, |at| at + 1));
        let shown = |index: &usize| {
            (self.filter.as_deref())
                .is_none_or(|needle| name_matches(needle, &self.list[*index].slug))
        };
        let mut rows: Vec<ChannelRow> = (0..self.list.len())
            .filter(|&index| section(&self.list[index]).is_none())
            .filter(shown)
            .map(ChannelRow::Channel)
            .collect();
        rows.extend(self.setup_rows());
        for (at, group) in self.groups.as_slice().iter().enumerate() {
            let inside: Vec<ChannelRow> = (0..self.list.len())
                .filter(|&index| section(&self.list[index]) == Some(at))
                .filter(shown)
                .map(ChannelRow::Channel)
                .collect();
            if self.filter.is_some() && inside.is_empty() {
                continue;
            }
            rows.push(ChannelRow::Group(group.id.clone()));
            if !group.folded || self.filter.is_some() {
                rows.extend(inside);
            }
        }
        self.rows = rows;
        self.relight(lit);
    }

    /// Show only the channels whose slug holds `needle`, all of them for
    /// `None`, and lay the rows out again.
    pub(in crate::app) fn filter_by(&mut self, needle: Option<String>) {
        self.filter = needle;
        self.arrange();
    }

    /// Whether the search filters the list.
    pub(in crate::app) const fn is_filtered(&self) -> bool {
        self.filter.is_some()
    }

    /// What the highlight is on.
    fn lit(&self) -> Lit {
        match self.rows.get(self.selected) {
            Some(ChannelRow::Channel(index)) => self
                .list
                .get(*index)
                .map_or(Lit::Row(self.selected), |c| Lit::Channel(c.id.clone())),
            Some(ChannelRow::Group(id)) => Lit::Group(id.clone()),
            Some(ChannelRow::Setup(_)) => Lit::Row(self.selected),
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
            ChannelRow::Group(_) | ChannelRow::Setup(_) => None,
        }
    }

    /// The rows of group `id`'s block: its heading and the channels shown
    /// under it, up to the next heading.
    pub(super) fn group_rows(&self, id: &str) -> Option<Range<usize>> {
        let start = self.row_of_group(id)?;
        let end = (self.rows.iter().enumerate().skip(start + 1))
            .find(|(_, row)| matches!(row, ChannelRow::Group(_)))
            .map_or(self.rows.len(), |(at, _)| at);
        Some(start..end)
    }

    /// The group row `row` belongs to: the heading it is or is under. An
    /// ungrouped channel's row, above every heading, counts as the first
    /// group's, as groups always come after the ungrouped channels.
    /// `None` with no groups.
    pub(super) fn group_at_row(&self, row: usize) -> Option<&str> {
        let upto = self.rows.get(..=row).unwrap_or(&self.rows);
        (upto.iter().rev())
            .find_map(|row| match row {
                ChannelRow::Group(id) => Some(id.as_str()),
                ChannelRow::Channel(_) | ChannelRow::Setup(_) => None,
            })
            .or_else(|| self.groups.first())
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
    /// The rows of CHANNELS, in order; the search row's "+" is past the last.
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

    /// Whether a screen cell is on CHANNELS' rows or the search row's "+",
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
