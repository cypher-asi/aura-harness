//! Prose rows laid out in flow, in the proportional face.

use super::{Brush, Look, Row};
use crate::geom::Point;
use crate::scene::Layers;
use crate::text::{Face, Family, Shaping};
use crate::theme;
use ratatui::buffer::Cell;
use ratatui::style::Modifier;
use std::ops::Range;

impl Brush<'_> {
    /// A prose row's `columns` after its indent, laid out in flow: runs
    /// of text in the proportional face, as wide as they measure; inline
    /// `code` a cell per column, in the monospace face, on the text's
    /// baseline and on a background that hugs it (see [`Self::chip`]).
    pub(in crate::paint) fn prose(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        code: &[Range<u16>],
    ) {
        let (cells, looks) = (row.cells, row.looks);
        let sans = Face {
            family: Family::Sans,
            bold: false,
            italic: false,
        };
        let baseline = self.baseline("x", sans, theme::prose_size(self.metrics.font_size));
        let is_code =
            |i: usize| u16::try_from(i).is_ok_and(|i| code.iter().any(|r| r.contains(&i)));
        let mut x = self.x_at(columns.start);
        let mut col = columns.start;
        while col < columns.end {
            let look = looks[col];
            if cells[col].skip {
                col += 1;
                continue;
            }
            let code = is_code(col);
            let end = (col..columns.end)
                .find(|&i| looks[i] != look || cells[i].skip || is_code(i) != code)
                .unwrap_or(columns.end);
            let look = look.at_sweep(looks, col);
            let run: String = cells[col..end].iter().map(Cell::symbol).collect();
            let reversed = cells[col].modifier.contains(Modifier::REVERSED);
            let code_run = (code, end - col, reversed);
            let width = self.prose_run(out, &run, x, &look, code_run, baseline);
            x += width;
            col = end;
        }
    }

    /// One run of a prose row from `x`, `cells` wide if it is `code`:
    /// its background, its text and its decorations. How wide it is.
    pub(in crate::paint) fn prose_run(
        &mut self,
        out: &mut Layers,
        run: &str,
        x: f32,
        look: &Look,
        (code, cells, reversed): (bool, usize, bool),
        baseline: f32,
    ) -> f32 {
        let (face, size, width) = if code {
            let size = self.metrics.font_size;
            (
                look.face(Family::Mono),
                size,
                cells as f32 * self.metrics.cell.width,
            )
        } else {
            let (face, size) = (
                look.face(Family::Sans),
                theme::prose_size(self.metrics.font_size),
            );
            (face, size, self.text.run_width(run, face, size))
        };
        let (x0, x1) = (x.round(), (x + width).round());
        // Selected code is highlighted across the row like the text
        // around it.
        if code && !reversed {
            self.chip(out, look.bg, (x0, x1), baseline);
        } else {
            self.background(out, look.bg, x0, x1);
        }
        let shown = run.trim_end();
        if !look.hidden && !shown.is_empty() {
            // Monospace glyphs sit higher in the row than the prose
            // face's: lowered onto its baseline.
            let y = if code {
                baseline - self.baseline(shown, face, size)
            } else {
                0.0
            };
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
