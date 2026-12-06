//! The lowest right panel's bottom border partway between two rows while
//! a notice moves it. The terminal UI draws it on the last row it passed,
//! with only the panel's background under it; the window draws it the
//! rest of the way up, over everything else in the frame, so it glides by
//! the pixel rather than jumping a row at a time.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]

use super::brush::{Brush, Row};
use super::{Painter, View};
use crate::geom::Size;
use crate::scene::Layers;
use crate::tab_bar;
use crate::text::{self, TextSystem};
use aura_ui_terminal::NoticeLift;

impl Painter {
    /// Draw the border `lift` says is between two rows over the scene
    /// last painted from `view`, on the panel's background from there
    /// down to the panel's own bottom row.
    pub fn lift_notice(&mut self, view: &View<'_>, lift: &NoticeLift) {
        text::with(|text| self.lift_notice_with(view, lift, text));
    }

    /// [`Self::lift_notice`] with the fonts and atlas of `text`.
    pub fn lift_notice_with(&mut self, view: &View<'_>, lift: &NoticeLift, text: &mut TextSystem) {
        let cols = usize::from(view.cols);
        let start = usize::from(lift.row) * cols;
        let Some(cells) = view.cells.get(start..start + cols) else {
            return;
        };
        let left = usize::from(lift.x).min(cols);
        let columns = left..(left + usize::from(lift.width)).min(cols);
        let metrics = view.metrics;
        let bar = tab_bar::height(&metrics);
        let area = Size::new(view.size.width, (view.size.height - bar).max(0.0));
        let origin = metrics.origin(area, view.cols);
        let mut brush = Brush {
            text,
            metrics,
            palette: view.palette,
            origin: origin.x,
            corner: 0,
        };
        let height = metrics.cell.height;
        let grid = bar + origin.y;
        let top = (grid + (f32::from(lift.row) - lift.up.clamp(0.0, 1.0)) * height).round();
        let bottom = grid + f32::from(lift.bottom.saturating_add(1)) * height;
        let (x0, x1) = (
            brush.x_at(columns.start).round(),
            brush.x_at(columns.end).round(),
        );

        let looks = brush.looks(cells);
        let row = Row {
            cells,
            looks: &looks,
        };
        let mut border = Layers::default();
        brush.piece(&mut border, &row, columns, None, &[]);
        self.scratch.clear();
        let under = &mut self.scratch.under;
        crate::zui_paint::solid(
            under,
            (x0, top, x1 - x0, bottom - top),
            view.palette.bg,
            0.0,
        );
        self.scratch.extend_lowered(&border, top as i32);
        self.scene.quads.extend_from_slice(&self.scratch.under);
        self.scene.quads.extend_from_slice(&self.scratch.over);
    }
}

#[cfg(test)]
mod tests;
