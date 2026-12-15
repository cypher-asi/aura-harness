//! The Archive's days: each archived agent under a heading for the local
//! day it was archived on, made by the shared day rows (`app::days`) the
//! channel panel's QUEUE, HISTORY and archived members use. A heading
//! folds its day: the heading stays and the day's agents, and the agents
//! under them, leave the list. Every day starts open; which are folded is
//! kept while another app is in front. A heading is one row, so the list
//! still scrolls and hit-tests a row at a time.
//!
//! The highlight stays on its agent when its day folds; the list then
//! scrolls to the day's heading, which stands for it.

use super::ArchiveRow;
use crate::app::days::{day_of, day_rows, row_of_item, DayRow};
use crate::app::list_search::{shown_indices, SearchList};
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App, HoverTarget};
use chrono::NaiveDate;

impl App {
    /// The Archive as drawn: a heading wherever the day changes from the
    /// agent above, then each archived agent drawn, the agents under a
    /// head staying with it. A folded day keeps only its heading.
    #[must_use]
    ///
    /// While the search filters it, only the agents whose name holds the
    /// query are listed, under their days, every day and agent open.
    pub fn archive_rows(&self) -> Vec<ArchiveRow> {
        let needle = self.search_needle(SearchList::Archive);
        let (shown, days) = self.shown_archive_days(needle.as_deref());
        let rows = day_rows(&days, |day| needle.is_some() || self.archive_day_open(day));
        rows.into_iter()
            .filter_map(|row| match row {
                DayRow::Day(day) => Some(ArchiveRow::Day(day)),
                DayRow::Item(at) => shown.get(at).map(|&index| ArchiveRow::Agent { index }),
            })
            .collect()
    }

    /// The archived agents that have a row while their day is open (all
    /// but those under a folded agent), each with the day of its head:
    /// the day the nearest agent at depth 0 above it, or it, was archived.
    /// With a `needle`, the agents whose name holds it instead.
    fn shown_archive_days(&self, needle: Option<&str>) -> (Vec<usize>, Vec<Option<NaiveDate>>) {
        let mut head_day = None;
        let days: Vec<Option<NaiveDate>> = (self.archived.items.iter())
            .map(|agent| {
                let own = day_of(agent.archived_at_ms);
                if agent.depth == 0 || head_day.is_none() {
                    head_day = Some(own);
                }
                head_day.flatten()
            })
            .collect();
        let shown = match needle {
            Some(_) => shown_indices(&self.archived.items, needle, |agent| &agent.name),
            None => self.shown_archived(),
        };
        let shown_days = shown.iter().map(|&index| days[index]).collect();
        (shown, shown_days)
    }

    /// Whether the Archive's day `day` is open: every day is, until its
    /// heading is clicked.
    #[must_use]
    pub(crate) fn archive_day_open(&self, day: Option<NaiveDate>) -> bool {
        !self.project_list.folded_archive_days.contains(&day)
    }

    /// Fold the Archive's day `day`, or open it. The highlight stays on
    /// its agent.
    pub(in crate::app) fn toggle_archive_day(&mut self, day: Option<NaiveDate>) {
        let folded = &mut self.project_list.folded_archive_days;
        if !folded.remove(&day) {
            folded.insert(day);
        }
    }

    /// The row standing for the highlighted agent: its own, else the
    /// heading of the folded day it is in.
    fn selected_archive_row(&self) -> Option<usize> {
        let needle = self.search_needle(SearchList::Archive);
        let (shown, days) = self.shown_archive_days(needle.as_deref());
        let at = shown.iter().position(|&i| i == self.archived.selected)?;
        row_of_item(
            &days,
            |day| needle.is_some() || self.archive_day_open(day),
            at,
        )
    }

    /// Keep the highlighted agent, or the folded day over it, inside a
    /// list `visible_rows` tall. When the agent is the first of its day
    /// and comes in from above, its heading comes in with it.
    pub fn sync_archived_scroll(&mut self, visible_rows: usize) {
        let rows = self.archive_rows();
        let Some(selected) = self.selected_archive_row() else {
            self.archived.scroll = 0;
            return;
        };
        let scroll = self.panels.wheel.place(
            WheelList::Archive,
            (self.archived.scroll, selected),
            (visible_rows, rows.len()),
        );
        if self.panels.wheel.is_detached(WheelList::Archive) {
            // Left where the wheel put it.
            self.archived.scroll = scroll;
            return;
        }
        let on_agent = matches!(rows.get(selected), Some(ArchiveRow::Agent { .. }));
        let header_above = selected
            .checked_sub(1)
            .filter(|&above| on_agent && matches!(rows.get(above), Some(ArchiveRow::Day(_))));
        self.archived.scroll = match header_above {
            Some(header) if scroll == selected && visible_rows > 1 => header,
            _ => scroll,
        };
    }

    /// The Archive's row drawn at a screen cell: its index in
    /// [`Self::archive_rows`], and what it is.
    pub(in crate::app) fn archive_row_at(
        &self,
        column: u16,
        row: u16,
    ) -> Option<(usize, ArchiveRow)> {
        let rows = self
            .areas
            .archived_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let at = self.archived.scroll + usize::from(row - rows.y);
        Some((at, *self.archive_rows().get(at)?))
    }

    /// Archived agent drawn at a screen cell; `None` on a day heading.
    pub(in crate::app) fn archived_row_at(&self, column: u16, row: u16) -> Option<usize> {
        match self.archive_row_at(column, row)? {
            (_, ArchiveRow::Agent { index }) => Some(index),
            (_, ArchiveRow::Day(_)) => None,
        }
    }

    /// What the pointer lights on the Archive: an agent's row, or a day
    /// heading by its row in the list.
    pub(in crate::app) fn hovered_archive_row(&self, column: u16, row: u16) -> Option<HoverTarget> {
        self.archive_row_at(column, row).map(|(at, row)| match row {
            ArchiveRow::Day(_) => HoverTarget::ArchiveDay(at),
            ArchiveRow::Agent { index } => HoverTarget::ArchivedRow(index),
        })
    }
}
