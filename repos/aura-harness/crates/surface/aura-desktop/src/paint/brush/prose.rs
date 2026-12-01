//! Text runs in the proportional face: content-face runs on the grid
//! and prose rows laid out in flow.

use super::{Brush, Look, Row};
use crate::geom::Point;
use crate::scene::Layers;
use crate::text::{Face, Family, Shaping};
use crate::theme;
use ratatui::buffer::Cell;
use ratatui::style::Modifier;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

impl Brush<'_> {
    /// A content-face run, left-aligned in the cells it already occupies,
    /// at the grid's font size: one piece of text per look, each with its
    /// own color and decorations. Proportional glyphs are mostly narrower
    /// than the cells, so the line does not reflow and the columns beside
    /// it stay; text that measures wider, such as capitals, runs on up to
    /// column `room` and is cut there with `…`.
    pub(super) fn content_run(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        room: usize,
    ) {
        let (cells, looks) = (row.cells, row.looks);
        let size = self.metrics.font_size;
        let right = self.x_at(room);
        let mut x = self.x_at(columns.start);
        let mut col = columns.start;
        while col < columns.end {
            if cells[col].skip {
                col += 1;
                continue;
            }
            let look = looks[col];
            let mut text = String::new();
            let mut end = col;
            while end < columns.end && looks[end] == look && !cells[end].skip {
                let symbol = cells[end].symbol();
                text.push_str(symbol);
                // The cells a wide glyph covers hold blanks of their own.
                end += symbol.width().max(1);
            }
            let look = look.at_sweep(looks, col);
            let face = look.face(Family::Sans);
            let mut width = self.text.run_width(&text, face, size);
            let cut = width > right - x;
            if cut {
                (text, width) = self.ellipsized(&text, face, size, right - x);
                if width > right - x {
                    return;
                }
            }
            if !look.hidden {
                let at = Point::new(x, 0.0);
                self.run(out, &text, at, &look, (face, size, Shaping::Advanced));
            }
            self.decorate(out, &look, x, x + width);
            if cut {
                return;
            }
            x += width;
            col = end;
        }
    }

    /// The longest start of `text` that is no wider than `room` with `…`
    /// after it, and how wide it measures.
    fn ellipsized(&mut self, text: &str, face: Face, size: f32, room: f32) -> (String, f32) {
        let chars: Vec<char> = text.chars().collect();
        let mut measure = |keep: usize| {
            let mut cut: String = chars[..keep].iter().collect();
            cut.truncate(cut.trim_end().len());
            cut.push('…');
            let width = self.text.run_width(&cut, face, size);
            (cut, width)
        };
        let (mut fits, mut over) = (0, chars.len());
        while fits < over {
            let keep = (fits + over).div_ceil(2);
            if measure(keep).1 <= room {
                fits = keep;
            } else {
                over = keep - 1;
            }
        }
        measure(fits)
    }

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
