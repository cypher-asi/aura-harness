//! Fills that run on to the panels' border lines.
//!
//! A panel's side border is a line down the middle of its cells, so the
//! fill of the cells beside it, a hovered or selected row's, stops half
//! a cell short of the line. It runs on over that half cell to meet the
//! line instead, and a row's highlight spans its panel from border to
//! border; the row's text stays where its cells put it.

use super::brush::{Brush, Look};
use super::Painter;
use crate::geom::{Point, Rectangle, Size};
use crate::scene::Layers;
use crate::shapes::{self, Side};
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use std::ops::Range;

/// The side borders a piece of a row runs between: the column of the
/// border on its left and of the one on its right, where it has them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Borders {
    left: Option<usize>,
    right: Option<usize>,
}

impl Borders {
    /// The borders of `panes` beside the piece `columns` of screen row
    /// `y`.
    pub(super) fn of(panes: &[Rect], y: u16, columns: &Range<usize>) -> Self {
        let mut borders = Self::default();
        let crossing = panes
            .iter()
            .filter(|pane| pane.width > 2 && pane.y <= y && y < pane.bottom());
        for pane in crossing {
            let (left, right) = (usize::from(pane.x), usize::from(pane.right()) - 1);
            if columns.start == left + 1 {
                borders.left = Some(left);
            }
            if columns.end == right {
                borders.right = Some(right);
            }
        }
        borders
    }

    /// These borders with the edges of `band` beside the piece `columns`
    /// as well: a band's columns run from its panel's left border to its
    /// right one, so a drawer under the chat, which is no pane of its
    /// own, still has its rows' fills run on to its border lines. An edge
    /// with no upright line keeps its half ([`Brush::bleed`]).
    pub(super) fn within(self, band: Option<&ListBand>, columns: &Range<usize>) -> Self {
        let Some(band) = band.filter(|band| band.columns.len() > 2) else {
            return self;
        };
        let (left, right) = (
            usize::from(band.columns.start),
            usize::from(band.columns.end) - 1,
        );
        Self {
            left: self.left.or((columns.start == left + 1).then_some(left)),
            right: self.right.or((columns.end == right).then_some(right)),
        }
    }

    /// These borders but the ones beside a cell of the prose `flow`,
    /// which paints its own backgrounds.
    pub(super) fn outside(self, flow: Option<&Range<usize>>) -> Self {
        let free = |col: usize| !flow.is_some_and(|flow| flow.contains(&col));
        Self {
            left: self.left.filter(|&border| free(border + 1)),
            right: self.right.filter(|&border| free(border - 1)),
        }
    }
}

impl Brush<'_> {
    /// The fills of the end cells of the piece `columns` of a row of
    /// `cells`, run on to the lines of the `borders` beside them, which
    /// are drawn from `lines`. A border cell with no upright line, or a
    /// fill of its own, keeps its half.
    pub(super) fn bleed(
        &self,
        out: &mut Layers,
        (cells, lines): (&[Cell], &[Cell]),
        columns: &Range<usize>,
        borders: Borders,
    ) {
        let ends = [
            (borders.left, columns.start, Side::Right),
            (borders.right, columns.end.saturating_sub(1), Side::Left),
        ];
        for (border, end, inner) in ends {
            let Some(border) = border else {
                continue;
            };
            let (Some(cell), Some(line)) = (cells.get(end), lines.get(border)) else {
                continue;
            };
            let bg = Look::of(cell, self.palette).bg;
            if bg == self.palette.bg {
                continue;
            }
            match (self.line(line, border, inner), inner) {
                (Some((_, x1)), Side::Right) => {
                    self.background(out, bg, x1, self.x_at(end).round());
                }
                (Some((x0, _)), Side::Left) => {
                    self.background(out, bg, self.x_at(end + 1).round(), x0);
                }
                (None, _) => {}
            }
        }
    }

    /// Where the upright line drawn for `cell`, in column `col`, runs
    /// across the row, when it has one with nothing branching off it to
    /// the `inner` side and no fill of its own.
    fn line(&self, cell: &Cell, col: usize, inner: Side) -> Option<(f32, f32)> {
        let look = Look::of(cell, self.palette);
        if look.hidden || look.bg != self.palette.bg {
            return None;
        }
        let mut chars = cell.symbol().chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        let size = Size::new(self.metrics.cell.width, self.metrics.cell.height);
        let area = Rectangle::new(Point::new(self.x_at(col), 0.0), size);
        shapes::upright_line(c, area, inner)
    }
}

impl Painter {
    /// Paint the fills of the piece `columns` of a row of `cells` on to
    /// the lines of its `borders`, drawn from `lines`, with `brush`: the
    /// row's top at `top`, cut to `clip` when the piece is.
    pub(super) fn paint_bleed(
        &mut self,
        brush: &Brush<'_>,
        rows: (&[Cell], &[Cell]),
        (columns, borders): (&Range<usize>, Borders),
        (top, clip): (i32, Option<Range<i32>>),
    ) {
        if borders == Borders::default() {
            return;
        }
        self.scratch.clear();
        brush.bleed(&mut self.scratch, rows, columns, borders);
        match clip {
            Some(clip) => self.frame.extend_clipped(&self.scratch, top, clip),
            None => self.frame.extend_lowered(&self.scratch, top),
        }
    }
}

#[cfg(test)]
mod tests;
