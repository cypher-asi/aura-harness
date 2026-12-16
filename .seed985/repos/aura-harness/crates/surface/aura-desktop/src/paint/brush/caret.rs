//! Where a caret stands on a row: after the text before it as that text
//! is painted, in the proportional face inside a content-face run, on
//! the grid's columns elsewhere.

use super::selected::run_background;
use super::{room_after, Brush, Row};
use crate::text::Family;
use ratatui::buffer::CellDiffOption;
use std::ops::Range;

impl Brush<'_> {
    /// The left edge of a caret before column `col` of `row`, whose
    /// content-face columns are `content`. Inside a run on one background
    /// apart from a selection (one [`Self::content_run`] sets in the
    /// proportional face), it is
    /// the run's left edge and the width of its text before `col`, shaped
    /// per face as the run is and cut where the run is; anywhere else,
    /// the column's left edge.
    pub(in crate::paint) fn caret_x(
        &mut self,
        row: &Row<'_>,
        content: &[Range<usize>],
        col: usize,
    ) -> f32 {
        let len = row.cells.len().min(row.looks.len());
        let run = content
            .iter()
            .find(|run| run.start <= col && col <= run.end && run.end <= len)
            .filter(|run| run_background(row, run).is_some());
        let Some(run) = run else {
            return self.x_at(col);
        };
        let right = self.x_at(room_after(row, run, len));
        (self.x_at(run.start) + self.set_width(row, run.start..col)).min(right)
    }

    /// How wide the cells `columns` of `row` set, each stretch of one face
    /// shaped as one run, the cells a wide glyph covers skipped.
    fn set_width(&mut self, row: &Row<'_>, columns: Range<usize>) -> f32 {
        let size = self.metrics.font_size;
        let mut width = 0.0;
        let mut col = columns.start;
        while col < columns.end {
            if row.cells[col].diff_option == CellDiffOption::Skip {
                col += 1;
                continue;
            }
            let face = row.looks[col].face(Family::Sans);
            let mut text = String::new();
            while col < columns.end
                && row.cells[col].diff_option != CellDiffOption::Skip
                && row.looks[col].face(Family::Sans) == face
            {
                text.push_str(row.cells[col].symbol());
                col += 1;
            }
            width += self.text.run_width(&text, face, size);
        }
        width
    }
}
