//! How many wrapped rows each line of a run's output takes, kept between
//! frames for the merge over the chat (`renderer::detail::merge_entry`),
//! so a frame never measures the whole log again.
//!
//! ## Invariants
//!
//! - The rows are of one run's output at one width: its channel, entry,
//!   [`RunOutputView::generation`] and the width are the key, and any
//!   other key starts over.
//! - After [`OutputRows::sync`] there is a count for every whole line the
//!   run holds and for nothing else: lines dropped from its front are
//!   popped without measuring, and only lines added since are measured.
//!   The unfinished last line is never kept; it is measured when drawn.
//! - Counts are running totals, so the rows before any line and the
//!   rows in all of them are answered at once.

use crate::events::RunOutputView;
use std::collections::VecDeque;

/// What the counts are of: a channel's entry's run, by its generation,
/// laid out `width` columns wide.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RowsKey {
    pub channel_id: String,
    pub entry_id: String,
    pub generation: u64,
    pub width: usize,
}

/// Running totals of the rows of a run's whole lines.
#[derive(Debug, Default)]
pub(crate) struct OutputRows {
    key: Option<RowsKey>,
    /// The run's dropped lines when last synced: line `i` of the run is
    /// count `i` here
    first: usize,
    /// The rows of every line counted up to and including each
    ends: VecDeque<usize>,
    /// The total before the first line's
    base: usize,
}

impl OutputRows {
    /// Bring the counts up to date with `run` under `key`, measuring with
    /// `measure` only the lines not counted yet. Returns how many lines
    /// it measured.
    pub(crate) fn sync(
        &mut self,
        key: &RowsKey,
        run: &RunOutputView,
        mut measure: impl FnMut(&str) -> usize,
    ) -> usize {
        let behind = run.dropped < self.first;
        if self.key.as_ref() != Some(key) || behind {
            *self = Self {
                key: Some(key.clone()),
                first: run.dropped,
                ..Self::default()
            };
        }
        let gone = run.dropped - self.first;
        for _ in 0..gone.min(self.ends.len()) {
            self.base = self.ends.pop_front().unwrap_or(self.base);
        }
        self.first = run.dropped;
        let counted = self.ends.len().min(run.lines.len());
        self.ends.truncate(counted);
        let mut total = self.ends.back().copied().unwrap_or(self.base);
        for line in run.lines.range(counted..) {
            total += measure(line);
            self.ends.push_back(total);
        }
        run.lines.len() - counted
    }

    /// Rows of whole line `line`; one past the counted lines, none.
    pub(crate) fn rows(&self, line: usize) -> usize {
        self.end(line + 1) - self.end(line)
    }

    /// Rows of the whole lines before `line`.
    pub(crate) fn rows_before(&self, line: usize) -> usize {
        self.end(line) - self.base
    }

    /// The running total before line `line`, at most every line's.
    fn end(&self, line: usize) -> usize {
        match line.min(self.ends.len()).checked_sub(1) {
            Some(last) => self.ends.get(last).copied().unwrap_or(self.base),
            None => self.base,
        }
    }
}

#[cfg(test)]
mod tests;
