//! Where a caret stands on a row: after the text before it as that text
//! is painted, in the proportional face inside a content-face run, on
//! the grid's columns elsewhere.

use super::{room_after, Brush, Row};
use crate::text::Family;
use std::ops::Range;

impl Brush<'_> {
    /// The left edge of a caret before column `col` of `row`, whose
    /// content-face columns are `content`. Inside a run of one background
    /// (one [`Self::content_run`] sets in the proportional face), it is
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
            .filter(|run| one_background(row, run));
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
            if row.cells[col].skip {
                col += 1;
                continue;
            }
            let face = row.looks[col].face(Family::Sans);
            let mut text = String::new();
            while col < columns.end
                && !row.cells[col].skip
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

/// Whether the cells of `run` share one background, so the run is set in
/// the proportional face rather than left on the grid.
fn one_background(row: &Row<'_>, run: &Range<usize>) -> bool {
    let Some(first) = row.looks.get(run.start) else {
        return false;
    };
    let end = run.end.min(row.looks.len());
    row.looks[run.start..end]
        .iter()
        .all(|look| look.bg == first.bg)
}
