//! How many screen rows TASKS' rows take, as on MEMBERS: a heading one,
//! a task, to-do or item its title, wrapped to the panel, then its
//! detail; and the screen rows of the list, for scrolling, clicks and
//! drag-scroll.

use super::{TaskList, TaskRow};
use crate::components::{wrap_name, TIME_COLUMNS};

impl TaskRow {
    /// Whether the row is a task, to-do or item, whose title wraps over
    /// as many rows as it needs with its detail under it; a heading (a
    /// day, a plan, an earlier round) takes one row.
    #[must_use]
    pub const fn is_item(self) -> bool {
        matches!(
            self,
            Self::Task { .. } | Self::Todo { .. } | Self::Item { .. }
        )
    }
}

impl TaskList {
    /// Wrap the titles to a body `width` columns wide, as last drawn.
    pub const fn set_width(&mut self, width: usize) {
        self.width = width;
    }

    /// The title of `row` wrapped to the body: a task's beside its time,
    /// a to-do's or item's first line; none for a heading.
    #[must_use]
    pub fn title_rows(&self, row: TaskRow) -> Vec<String> {
        let (title, end) = match row {
            TaskRow::Task { task, .. } => {
                let timed = self.tasks.get(task).is_some_and(|task| task.updated_ms > 0);
                (self.title_of(row), if timed { TIME_COLUMNS } else { 0 })
            }
            TaskRow::Todo { plan, todo, .. } => (
                self.plans
                    .get(plan)
                    .and_then(|plan| plan.todos.get(todo))
                    .map_or("", |todo| first_line(&todo.content)),
                0,
            ),
            TaskRow::Item { task, item, .. } => (
                self.item(task, item)
                    .map_or("", |item| first_line(&item.content)),
                0,
            ),
            TaskRow::Day { .. } | TaskRow::Plan { .. } | TaskRow::Round { .. } => {
                return Vec::new()
            }
        };
        wrap_name(self.width, row.depth(), title, end)
    }

    /// Screen rows `row` takes: its title's rows and its detail, or one.
    #[must_use]
    pub fn lines_of(&self, row: TaskRow) -> usize {
        if row.is_item() {
            self.title_rows(row).len() + 1
        } else {
            1
        }
    }

    /// Screen rows above row `index`.
    #[must_use]
    pub fn line_of(&self, index: usize) -> usize {
        self.rows
            .iter()
            .take(index)
            .map(|&row| self.lines_of(row))
            .sum()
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
        for (index, &row) in self.rows.iter().enumerate().skip(from) {
            let lines = self.lines_of(row);
            if line < at + lines {
                return Some(index);
            }
            at += lines;
        }
        None
    }

    /// How many rows, `index` and those right above it, fit whole in
    /// `lines` screen rows: at least the one.
    #[must_use]
    pub fn rows_fitting_above(&self, index: usize, lines: usize) -> usize {
        let mut used = 0;
        let fitting = self
            .rows
            .iter()
            .take(index + 1)
            .rev()
            .take_while(|&&row| {
                used += self.lines_of(row);
                used <= lines
            })
            .count();
        fitting.max(1)
    }
}

/// The first line of `text`.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("")
}
