//! QUEUE's list as rows: the merges of the open channel's queue, the one
//! that changed last first, under a heading for each day they last
//! changed on, as `queue_status` orders them (see
//! `renderer::day_heading`). A heading takes one row and a merge
//! [`QUEUE_ROWS`], so the list scrolls by rows and finds what is
//! under the pointer by walking them, as TASKS does. A folded day keeps
//! its heading and leaves its merges out.

use super::folds::DayList;
use super::queue::QUEUE_ROWS;
use crate::app::days::{self, day_rows, rfc3339_day, row_of_item, DayRow};
use crate::app::wheel_views::WheelList;
use crate::app::{contains, App};
use chrono::NaiveDate;

/// Screen rows `row` takes.
pub(crate) const fn queue_row_lines(row: DayRow) -> usize {
    days::day_row_lines(row, QUEUE_ROWS)
}

/// Screen rows above row `index` of `rows`.
pub(crate) fn queue_line_of(rows: &[DayRow], index: usize) -> usize {
    days::line_of(rows, QUEUE_ROWS, index)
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
        let visible = days::rows_that_fit(rows, QUEUE_ROWS, (state.scroll.min(selected), lines));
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
        let line = usize::from(row - area.y);
        let top = state.top_line;
        let at = days::row_at_line(&rows, QUEUE_ROWS, (0, top + line))?;
        Some((at, *rows.get(at)?))
    }

    /// The screen row the list's top shows: the line of its content on
    /// the top of its rows, as last drawn.
    pub(in crate::app) const fn channel_queue_top_line(&self) -> usize {
        self.channels.queue.top_line
    }
}
