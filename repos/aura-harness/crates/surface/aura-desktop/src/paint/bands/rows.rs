//! Where a screen row is painted once the bands are stretched, for what
//! moves rows as a whole: a list opening or closing under its chevron.
//! A band's pinned row starts right under its drawn rows.

use super::{is_flat, is_pinned_row, pitch::RowPitch};
use crate::grid::Metrics;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;

/// How far below the top of the grid's first row screen row `y` is
/// painted once the band holding column `x` is stretched, in pixels. The
/// rows a band leaves blank under its drawn ones start where it ends.
#[allow(clippy::cast_possible_truncation)]
pub(in crate::paint) fn row_top(
    bands: &[ListBand],
    metrics: Metrics,
    (cells, cols): (&[Cell], usize),
    x: u16,
    y: u16,
) -> i32 {
    let grid = metrics.cell.height;
    let plain = (f32::from(y) * grid).round() as i32;
    let Some(band) = bands.iter().find(|band| {
        band.columns.contains(&x) && (band.rows.contains(&y) || is_pinned_row(band, y))
    }) else {
        return plain;
    };
    if is_flat(band, metrics, cells, cols) {
        return plain;
    }
    let pitch = RowPitch::of(metrics, band, cells, cols);
    let band_top = (f32::from(band.rows.start) * grid).round() as i32;
    if is_pinned_row(band, y) {
        return band_top + pitch.pinned_top().round() as i32;
    }
    let k = (y - band.rows.start).min(band.shown);
    band_top + pitch.top(k).round() as i32
}
