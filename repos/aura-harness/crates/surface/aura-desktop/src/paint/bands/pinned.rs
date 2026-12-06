//! The pinned row under a band, the list's "+ New channel": painted a
//! single-line row tall right under the band's drawn rows, as the band's
//! pitch places it ([`RowPitch::pinned_top`]), whether a border lies under
//! it or not, so it is as tall as the rows above it. What was drawn over
//! it, a menu, is painted where the grid has it, unstretched, on top.

use super::pitch::RowPitch;
use super::{is_pinned_row, piece_quads, source};
use crate::paint::bleed::Borders;
use crate::paint::brush::Brush;
use crate::paint::{Painted, Painter};
use crate::zui_paint::solid;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;
use std::ops::Range;

/// The band whose pinned row is screen row `y` and holds the piece
/// `columns`, if any.
fn pinned_band<'a>(bands: &'a [ListBand], y: u16, columns: &Range<usize>) -> Option<&'a ListBand> {
    bands.iter().find(|band| {
        is_pinned_row(band, y)
            && usize::from(band.columns.start) <= columns.start
            && columns.end <= usize::from(band.columns.end)
    })
}

impl Painter {
    /// Paint the piece `columns` of a band's pinned row at the band's
    /// row height, its fills run on to the lines of the `borders` beside
    /// it. Returns whether this piece is one.
    #[allow(clippy::cast_possible_truncation)]
    pub(in crate::paint) fn paint_pinned(
        &mut self,
        brush: &mut Brush<'_>,
        row: &Painted<'_>,
        columns: &Range<usize>,
        borders: Borders,
    ) -> bool {
        let Some(band) = pinned_band(row.bands, row.y, columns) else {
            return false;
        };
        let pitch = RowPitch::of(brush.metrics, band, row.grid, row.cells.len());
        let pixels = |at: f32| at.round() as i32;
        let rows = f32::from(band.rows.end - band.rows.start);
        let band_top = row.top - pixels(rows * pitch.grid);
        let at = band_top + pixels(pitch.pinned_top());
        let (drawn, content, marks) = source(row, band, columns);
        let cells: &[Cell] = &drawn;
        let mut stretched = Brush {
            text: &mut *brush.text,
            metrics: pitch.pinned_metrics(brush.metrics),
            palette: brush.palette,
            origin: brush.origin,
            corner: 0,
        };
        let cache = self.tall_rows.at(pitch.pinned_key());
        let quads = piece_quads(cache, &mut stretched, cells, columns, (&content, marks));
        self.frame.extend_lowered(quads, at);
        self.paint_bleed(&stretched, (cells, cells), (columns, borders), (at, None));
        let covered = u16::try_from(columns.start).is_ok_and(|x| band.is_covered(x, row.y));
        if covered {
            let left = brush.x_at(columns.start).round();
            let width = brush.x_at(columns.end).round() - left;
            let (y, height) = (row.top as f32, brush.metrics.cell.height);
            let ground = (left, y, width, height);
            solid(&mut self.top.under, ground, brush.palette.bg, 0.0);
            let shown = (&row.content[..], &row.marks[..]);
            let quads = piece_quads(&mut self.rows, brush, row.cells, columns, shown);
            self.top.extend_lowered(quads, row.top);
        }
        true
    }
}
