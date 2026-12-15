//! Prose rows laid out in flow, in the proportional face.

use super::content::{Advance, Backdrop, Segment, Setting};
use super::{Brush, Look, Row};
use crate::geom::Point;
use crate::scene::Layers;
use crate::text::{Face, Family, Shaping};
use crate::theme;
use ratatui::buffer::{Cell, CellDiffOption};
use ratatui::style::Modifier;
use std::ops::Range;

impl Brush<'_> {
    /// A prose row's `columns` after its indent, laid out in flow: its
    /// text in the proportional face, one shaped piece per face whatever
    /// colors its cells have, so a selection's edge in a word moves no
    /// glyph (see `content`); inline `code` a cell per column, in the
    /// monospace face, on the text's baseline and on a background that
    /// hugs it (see [`Self::chip`]).
    pub(in crate::paint) fn prose(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        code: &[Range<u16>],
    ) {
        let cells = row.cells;
        let sans = Face {
            family: Family::Sans,
            bold: false,
            italic: false,
        };
        let size = theme::prose_size(self.metrics.font_size);
        let baseline = self.baseline("x", sans, size);
        let setting = Setting {
            size,
            advance: Advance::ByCell,
            backdrop: Backdrop::Every,
        };
        let is_code =
            |i: usize| u16::try_from(i).is_ok_and(|i| code.iter().any(|r| r.contains(&i)));
        let mut x = self.x_at(columns.start);
        let mut col = columns.start;
        while col < columns.end {
            if cells[col].diff_option == CellDiffOption::Skip {
                col += 1;
                continue;
            }
            if is_code(col) {
                let limit = (col..columns.end)
                    .find(|&i| !is_code(i))
                    .unwrap_or(columns.end);
                let (end, width) = self.code_run(out, row, (col, limit), x, baseline);
                x += width;
                col = end;
                continue;
            }
            let limit = (col..columns.end)
                .find(|&i| is_code(i))
                .unwrap_or(columns.end);
            let segment = Segment::at(row, col, limit, setting);
            let width = self.segment_width(&segment);
            self.set(out, &segment, x, (x + width, x + width));
            x += width;
            col = segment.end.max(col + 1);
        }
    }

    /// The inline code of `row` from column `col` in one look, before
    /// `limit`, set from `x`: the column after it, and how wide it is.
    fn code_run(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        (col, limit): (usize, usize),
        x: f32,
        baseline: f32,
    ) -> (usize, f32) {
        let (cells, looks) = (row.cells, row.looks);
        let look = looks[col];
        let end = (col + 1..limit)
            .find(|&i| looks[i] != look || cells[i].diff_option == CellDiffOption::Skip)
            .unwrap_or(limit);
        let look = look.at_sweep(looks, col);
        let run: String = cells[col..end].iter().map(Cell::symbol).collect();
        let reversed = cells[col].modifier.contains(Modifier::REVERSED);
        let width = self.prose_code(out, &run, x, &look, (end - col, reversed), baseline);
        (end, width)
    }

    /// One run of a prose row's inline code from `x`, `cells` wide: its
    /// background, its text and its decorations. How wide it is.
    pub(in crate::paint) fn prose_code(
        &mut self,
        out: &mut Layers,
        run: &str,
        x: f32,
        look: &Look,
        (cells, reversed): (usize, bool),
        baseline: f32,
    ) -> f32 {
        let size = self.metrics.font_size;
        let face = look.face(Family::Mono);
        let width = cells as f32 * self.metrics.cell.width;
        let (x0, x1) = (x.round(), (x + width).round());
        // Selected code is highlighted across the row like the text
        // around it.
        if reversed {
            self.background(out, look.bg, x0, x1);
        } else {
            self.chip(out, look.bg, (x0, x1), baseline);
        }
        let shown = run.trim_end();
        if !look.hidden && !shown.is_empty() {
            // Monospace glyphs sit higher in the row than the prose
            // face's: lowered onto its baseline.
            let y = baseline - self.baseline(shown, face, size);
            self.run(
                out,
                shown,
                Point::new(x, y),
                look,
                (face, size, Shaping::Advanced),
            );
        }
        self.decorate(out, look, x, x + width);
        width
    }
}
