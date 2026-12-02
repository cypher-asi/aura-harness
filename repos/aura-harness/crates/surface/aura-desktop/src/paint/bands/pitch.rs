//! Where a band's lines are painted.
//!
//! The drawn rows share the band's pixel span, so the strip a taller
//! pitch would leave under the last whole item is split across the
//! lines. A band that starts under a panel's top border and ends on its
//! bottom border runs from stroke to stroke: the stroke sits in the
//! middle of its cell, half a cell outside the interior.

use crate::grid::Metrics;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;

/// Where a band's lines go, the one place every part of a list row is
/// placed by. Text, glyphs, spinners, badges and highlights are drawn by
/// one brush whose cell is as tall as the row, so each is centred in its
/// line the same way, and the pointer is mapped back through the same
/// lines.
#[derive(Debug, Clone, Copy)]
pub(super) struct RowPitch {
    /// A grid row's height
    pub grid: f32,
    /// A drawn row's height
    pub line: f32,
    /// How many of the band's rows are drawn at `line`
    pub shown: u16,
    /// How far above the band's first grid row the block starts
    pub rise: f32,
    /// How far below the band's last grid row the block ends
    pub drop: f32,
}

impl RowPitch {
    /// The pitch `band` is painted at. `cells` is the grid, `cols` wide,
    /// so a horizontal border against the band pulls the block out to
    /// that stroke.
    pub(super) fn of(metrics: Metrics, band: &ListBand, cells: &[Cell], cols: usize) -> Self {
        let grid = metrics.cell.height;
        let rows = band.rows.end.saturating_sub(band.rows.start);
        let (rise, drop) = inset(band, cells, cols, grid);
        let span = f32::from(rows) * grid + rise + drop;
        let shown = band.shown;
        let nominal = f32::from(band.tall);
        let drawn = f32::from(shown) * nominal;
        let line = if shown > 0 && drawn + 0.5 < span {
            span / f32::from(shown)
        } else {
            nominal
        };
        Self {
            grid,
            line,
            shown,
            rise,
            drop,
        }
    }

    /// The top of the band's row `k`, below the band's first grid row.
    /// The first drawn row starts `rise` above that row.
    pub(super) fn top(self, k: u16) -> f32 {
        if k < self.shown {
            -self.rise + f32::from(k) * self.line
        } else {
            -self.rise + f32::from(self.shown) * self.line + f32::from(k - self.shown) * self.grid
        }
    }

    /// The band's row at `into` pixels below the painted block's top.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn row_at(self, into: f32) -> u16 {
        if self.line <= 0.0 {
            return 0;
        }
        let stretched = f32::from(self.shown) * self.line;
        if into < stretched {
            (into / self.line).floor() as u16
        } else if self.grid <= 0.0 {
            self.shown
        } else {
            self.shown + ((into - stretched) / self.grid).floor() as u16
        }
    }

    /// The whole pixels the drawn row `k` is tall, from its top to the
    /// next row's, both rounded as the rows are placed. A line of part of
    /// a pixel painted at its own height would leave the screen showing
    /// between two rows.
    fn height(self, k: u16) -> f32 {
        self.top(k + 1).round() - self.top(k).round()
    }

    /// The metrics of the brush that paints the drawn row `k`: a cell as
    /// tall as the row, so its text, glyphs and background fill it,
    /// centred.
    pub(super) fn metrics(self, metrics: Metrics, k: u16) -> Metrics {
        Metrics {
            cell: crate::geom::Size::new(metrics.cell.width, self.height(k)),
            ..metrics
        }
    }

    /// Cache key for quads built for the drawn row `k`, by its height.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn key(self, k: u16) -> u32 {
        (self.height(k) * 64.0).round() as u32
    }
}

/// How far `band` reaches past its grid rows to meet a horizontal border
/// on either end, in pixels. No border, no reach.
fn inset(band: &ListBand, cells: &[Cell], cols: usize, grid: f32) -> (f32, f32) {
    let half = grid / 2.0;
    let x = band.columns.start;
    let rise = (band.rows.start > 0 && hbar(cells, cols, band.rows.start - 1, x)).then_some(half);
    let drop = hbar(cells, cols, band.rows.end, x).then_some(half);
    (rise.unwrap_or(0.0), drop.unwrap_or(0.0))
}

/// Whether the cell at (`x`, `y`) of the grid `cells`, `cols` wide, is a
/// horizontal panel border.
pub(super) fn hbar(cells: &[Cell], cols: usize, y: u16, x: u16) -> bool {
    if cols == 0 {
        return false;
    }
    let index = usize::from(y) * cols + usize::from(x);
    let Some(cell) = cells.get(index) else {
        return false;
    };
    let mut chars = cell.symbol().chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => is_horizontal_box(c),
        _ => false,
    }
}

/// A box-drawing character with a horizontal stroke. The panel borders
/// are these, light or heavy.
fn is_horizontal_box(c: char) -> bool {
    matches!(
        c,
        '─' | '┄'
            | '┈'
            | '╌'
            | '━'
            | '┅'
            | '┉'
            | '╍'
            | '┌'
            | '┍'
            | '┎'
            | '┏'
            | '┐'
            | '┑'
            | '┒'
            | '┓'
            | '└'
            | '┕'
            | '┖'
            | '┗'
            | '┘'
            | '┙'
            | '┚'
            | '┛'
            | '├'
            | '┝'
            | '┠'
            | '┣'
            | '┤'
            | '┥'
            | '┨'
            | '┫'
            | '┬'
            | '┯'
            | '┰'
            | '┳'
            | '┴'
            | '┷'
            | '┸'
            | '┻'
            | '┼'
            | '┿'
            | '╂'
            | '╋'
            | '╴'
            | '╶'
            | '╸'
            | '╺'
            | '╼'
            | '╾'
    )
}
