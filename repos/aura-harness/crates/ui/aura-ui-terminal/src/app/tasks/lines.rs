//! How many screen rows TASKS' rows take, as on MEMBERS: a heading one,
//! a task, to-do or item two (its line, then its detail), and the screen
//! rows of the list, for scrolling, clicks and drag-scroll.

use super::{TaskList, TaskRow};

/// Screen rows a task, to-do or item takes: its line, then its detail
/// under it, as on MEMBERS. Headings (a day, a plan, an earlier round)
/// take one.
pub(crate) const TASK_ITEM_ROWS: usize = 2;

impl TaskRow {
    /// Screen rows the row takes.
    #[must_use]
    pub const fn lines(self) -> usize {
        match self {
            Self::Day { .. } | Self::Plan { .. } | Self::Round { .. } => 1,
            Self::Task { .. } | Self::Todo { .. } | Self::Item { .. } => TASK_ITEM_ROWS,
        }
    }
}

impl TaskList {
    /// Screen rows above row `index`.
    #[must_use]
    pub fn line_of(&self, index: usize) -> usize {
        self.rows.iter().take(index).map(|row| row.lines()).sum()
    }

    /// Screen rows all the rows take.
    #[must_use]
    pub fn total_lines(&self) -> usize {
        self.line_of(self.rows.len())
    }

    /// The row `line` screen rows below the top of row `from`.
    #[must_use]
    pub fn row_at_line(&self, from: usize, line: usize) -> Option<usize> {
        let mut at = 0;
        for (index, row) in self.rows.iter().enumerate().skip(from) {
            if line < at + row.lines() {
                return Some(index);
            }
            at += row.lines();
        }
        None
    }
}
