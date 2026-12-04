//! QUEUE's list as rows: the merges of the open channel's queue, the one
//! that changed last first, under a heading for each day they last
//! changed on, as `queue_status` orders them (see
//! `renderer::day_heading`). A heading takes [`DAY_HEADING_ROWS`] rows and
//! a merge [`QUEUE_ROWS`], so the list scrolls by rows and finds what is
//! under the pointer by walking them, as TASKS does. A folded day keeps
//! its heading and leaves its merges out.

use super::folds::DayList;
use super::queue::QUEUE_ROWS;
use crate::app::days::{day_rows, rfc3339_day, row_of_item, DayRow, DAY_HEADING_ROWS};
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App};
use chrono::NaiveDate;

/// Screen rows `row` takes.
pub(crate) const fn queue_row_lines(row: DayRow) -> usize {
    match row {
        DayRow::Day(_) => DAY_HEADING_ROWS,
        DayRow::Item(_) => QUEUE_ROWS,
    }
}

/// Screen rows above row `index` of `rows`.
pub(crate) fn queue_line_of(rows: &[DayRow], index: usize) -> usize {
    rows.iter().take(index).copied().map(queue_row_lines).sum()
}

/// The row `line` screen rows below the top of row `from`.
fn queue_row_at_line(rows: &[DayRow], from: usize, line: usize) -> Option<usize> {
    let mut at = 0;
    for (index, &row) in rows.iter().enumerate().skip(from) {
        at += queue_row_lines(row);
        if line < at {
            return Some(index);
        }
    }
    None
}

/// How many rows from `from` fit whole in `lines` screen rows: at least
/// one.
fn rows_that_fit(rows: &[DayRow], from: usize, lines: usize) -> usize {
    let mut used = 0;
    let mut fit = 0;
    for &row in rows.iter().skip(from) {
        used += queue_row_lines(row);
        if used > lines {
            break;
        }
        fit += 1;
    }
    fit.max(1)
}

impl App {
    /// The day each of QUEUE's merges last changed on (queued, started
    /// or finished), newest first.
    fn channel_queue_days(&self) -> Vec<Option<NaiveDate>> {
        self.open_channel_queue().map_or_else(Vec::new, |queue| {
            (queue.entries.iter())
                .map(|entry| rfc3339_day(entry.changed()))
                .collect()
        })
    }

    /// QUEUE's rows: each day's heading, then its merges while it is open.
    #[must_use]
    pub(crate) fn channel_queue_rows(&self) -> Vec<DayRow> {
        let days = self.channel_queue_days();
        day_rows(&days, |day| self.channel_day_open(DayList::Queue, day))
    }

    /// Keep QUEUE's first row inside `rows`, `lines` screen rows of them
    /// fitting, its highlighted merge (or the folded day it is in) on
    /// screen; returns it.
    pub(crate) fn sync_channel_queue_rows(&mut self, rows: &[DayRow], lines: usize) -> usize {
        let days = self.channel_queue_days();
        let open = |day| self.channel_day_open(DayList::Queue, day);
        let chosen = self
            .channels
            .queue
            .selected
            .min(days.len().saturating_sub(1));
        let selected = row_of_item(&days, open, chosen).unwrap_or(0);
        let state = &mut self.channels.queue;
        state.selected = chosen;
        let visible = rows_that_fit(rows, state.scroll.min(selected), lines);
        let at = (state.scroll, selected);
        state.scroll = self
            .panels
            .wheel
            .place(WheelList::ChannelQueue, at, (visible, rows.len()));
        state.scroll
    }

    /// The row of QUEUE's list drawn at a screen cell, on any of its
    /// screen rows: its index in the list, and what it is.
    pub(in crate::app) fn channel_queue_row_at(
        &self,
        column: u16,
        row: u16,
    ) -> Option<(usize, DayRow)> {
        let state = &self.channels.queue;
        let area = state
            .rows_area
            .filter(|&rows| contains(Some(rows), column, row))?;
        let rows = self.channel_queue_rows();
        let at = queue_row_at_line(&rows, state.scroll, usize::from(row - area.y))?;
        Some((at, *rows.get(at)?))
    }

    /// The screen row the list's top shows: the screen rows above its
    /// first row on screen.
    pub(in crate::app) fn channel_queue_top_line(&self) -> usize {
        queue_line_of(&self.channel_queue_rows(), self.channels.queue.scroll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_two_heights_are_walked_by_their_lines() {
        let rows = [
            DayRow::Day(None),
            DayRow::Item(0),
            DayRow::Item(1),
            DayRow::Day(None),
            DayRow::Item(2),
        ];
        assert_eq!(queue_line_of(&rows, 0), 0);
        assert_eq!(queue_line_of(&rows, 1), DAY_HEADING_ROWS);
        assert_eq!(queue_line_of(&rows, 3), DAY_HEADING_ROWS + 2 * QUEUE_ROWS);
        assert_eq!(queue_row_at_line(&rows, 0, 1), Some(0));
        assert_eq!(queue_row_at_line(&rows, 0, DAY_HEADING_ROWS), Some(1));
        assert_eq!(queue_row_at_line(&rows, 1, QUEUE_ROWS), Some(2));
        assert_eq!(queue_row_at_line(&rows, 4, QUEUE_ROWS), None);
        assert_eq!(rows_that_fit(&rows, 0, DAY_HEADING_ROWS + QUEUE_ROWS), 2);
        assert_eq!(rows_that_fit(&rows, 1, 1), 1, "at least one");
    }
}
