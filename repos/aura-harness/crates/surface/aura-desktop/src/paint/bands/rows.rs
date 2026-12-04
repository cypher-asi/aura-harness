//! Where a screen row is painted once the bands are stretched, for what
//! moves rows as a whole: a list opening or closing under its chevron.
//! A band's pinned row starts right under its drawn rows.
//!
//! A row is moved by its middle, so its middle has to sit where it is
//! painted in every frame. A band's drawn rows end where they are painted
//! to, past its grid rows when it reaches into a border stroke under it,
//! whether or not it left rows blank under them (those have no height),
//! and the row under it starts there. A border stroke a band reaches into
//! keeps a pixel of its row on each side of it, so the stroke moves with
//! its own row even between two bands that both reach into it, as the
//! drawers under the chat do.

use super::{is_flat, is_pinned_row, pitch::RowPitch};
use crate::grid::Metrics;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;

/// How far below the top of the grid's first row screen row `y` is
/// painted once the band holding column `x` is stretched, in pixels.
#[allow(clippy::cast_possible_truncation)]
pub(in crate::paint) fn row_top(
    bands: &[ListBand],
    metrics: Metrics,
    grid: (&[Cell], usize),
    x: u16,
    y: u16,
) -> i32 {
    let plain = (f32::from(y) * metrics.cell.height).round() as i32;
    let stretched =
        |band: &&ListBand| band.columns.contains(&x) && !is_flat(band, metrics, grid.0, grid.1);
    let holding = bands
        .iter()
        .filter(|band| band.rows.contains(&y) || is_pinned_row(band, y))
        .find(stretched);
    let Some(band) = holding else {
        // The row under a band starts where its drawn rows end.
        let above = bands
            .iter()
            .filter(|band| band.rows.end == y && !band.pinned && !band.rows.is_empty())
            .find(stretched);
        return above.map_or(plain, |band| drawn_end(band, metrics, grid).max(plain));
    };
    let pitch = RowPitch::of(metrics, band, grid.0, grid.1);
    let band_top = (f32::from(band.rows.start) * metrics.cell.height).round() as i32;
    if is_pinned_row(band, y) {
        return band_top + pitch.pinned_top().round() as i32;
    }
    let k = y - band.rows.start;
    if k >= band.shown {
        return drawn_end(band, metrics, grid);
    }
    let top = band_top + pitch.top(k).round() as i32;
    // The stroke above keeps the pixel under it.
    if k == 0 && pitch.rise >= 1.0 {
        return top + 1;
    }
    top
}

/// Where `band`'s drawn rows end, below the top of the grid's first row:
/// a pixel short of a stroke under the band they reach into.
#[allow(clippy::cast_possible_truncation)]
fn drawn_end(band: &ListBand, metrics: Metrics, (cells, cols): (&[Cell], usize)) -> i32 {
    let pitch = RowPitch::of(metrics, band, cells, cols);
    let grid = metrics.cell.height;
    let band_top = (f32::from(band.rows.start) * grid).round() as i32;
    let end = band_top + pitch.top(band.shown).round() as i32;
    if pitch.drop < 1.0 || band.pinned {
        return end;
    }
    let stroke = (f32::from(band.rows.end) * grid + pitch.drop).round() as i32;
    end.min(stroke - 1)
}
