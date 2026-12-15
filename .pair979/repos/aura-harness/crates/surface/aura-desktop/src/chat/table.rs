//! Native tables wrap each cell independently; selection uses the same logical cells
//! regardless of the number of visual lines they occupy.

use super::block::Cursor;
use super::look::plain;
use crate::text::{Face, RichLayout, RichMetrics};
use crate::zui_paint;
use aura_ui_terminal::view::chat::{ColumnAlign, Span, TableView};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// The view supplies rectangular rows. Keep this order for both painting and copying.
pub(super) fn cells(table: &TableView) -> impl Iterator<Item = (usize, &[Span])> {
    std::iter::once(&table.header)
        .chain(&table.rows)
        .flatten()
        .map(Vec::as_slice)
        .enumerate()
}

/// Reserve short columns' natural widths, sharing the remaining space among wider ones.
#[allow(clippy::cast_precision_loss)] // Counts of columns in a visible table.
fn fit(widths: &mut [f32], mut room: f32) {
    let mut order: Vec<_> = (0..widths.len()).collect();
    order.sort_unstable_by(|&a, &b| widths[a].total_cmp(&widths[b]));
    for (i, col) in order.into_iter().enumerate() {
        widths[col] = widths[col].min(room / (widths.len() - i) as f32);
        room -= widths[col];
    }
}

impl Cursor<'_, '_> {
    #[allow(clippy::cast_precision_loss)] // Counts of columns in a visible table.
    pub(super) fn table(&mut self, table: &TableView) {
        let cols = table.header.len();
        if cols == 0 {
            return;
        }
        let mut widths = vec![1.0_f32; cols];
        let mut natural = Vec::new();
        let colors = self.pen.colors;
        for (part, spans) in cells(table) {
            let text: String = spans.iter().map(|s| s.text.as_str()).collect();
            let color = if part < cols {
                colors.text
            } else {
                colors.muted
            };
            let span = plain(&text, Face::mono(false), color);
            let layout = self.lay(part, &[span], self.pen.space.mono());
            widths[part % cols] = widths[part % cols].max(layout.width.ceil());
            natural.push(layout);
        }
        let gap = (self.pen.space.cell_w * 3.0).min(self.pen.width / (2.0 * cols as f32));
        fit(&mut widths, self.pen.width - gap * (cols - 1) as f32);
        for (row, layouts) in natural.chunks(cols).enumerate() {
            self.table_row(row, layouts, &widths, gap, &table.alignments);
        }
    }

    fn table_row(
        &mut self,
        row: usize,
        layouts: &[Arc<RichLayout>],
        widths: &[f32],
        gap: f32,
        aligns: &[ColumnAlign],
    ) {
        let mut x = 0.0;
        let mut height = self.pen.space.line;
        let top = self.y;
        for (col, (layout, &width)) in layouts.iter().zip(widths).enumerate() {
            let part = row * widths.len() + col;
            let color = if row == 0 {
                self.pen.colors.text
            } else {
                self.pen.colors.muted
            };
            let wrapped;
            let layout = if layout.width > width {
                let span = plain(&layout.text, Face::mono(false), color);
                wrapped = self.lay(
                    part,
                    &[span],
                    RichMetrics {
                        width,
                        ..self.pen.space.mono()
                    },
                );
                &wrapped
            } else {
                layout
            };
            let room = (width - layout.width).max(0.0);
            let inset = match aligns.get(col) {
                Some(ColumnAlign::Right) => room,
                Some(ColumnAlign::Center) => room / 2.0,
                _ => 0.0,
            };
            height = height.max(self.write(layout, x + inset, Some(part)));
            if let Some(spot) = self.spots.last_mut() {
                spot.rect[2] = self.pen.left + x + width;
            }
            x += width + gap;
        }
        self.y += height;
        self.table_rules(top, widths, gap, x - gap, row == 0);
    }

    fn table_rules(&mut self, top: f32, widths: &[f32], gap: f32, width: f32, header: bool) {
        let left = self.pen.left;
        let color = self.pen.colors.faint;
        let mut edge = left - gap / 2.0;
        for width in widths.iter().take(widths.len() - 1) {
            edge += width + gap;
            self.out.under.extend(zui_paint::rgba_quad(
                [edge, top, edge + 1.0, self.y],
                color,
                0,
            ));
        }
        if header {
            self.out.under.extend(zui_paint::rgba_quad(
                [left, self.y, left + width, self.y + 1.0],
                color,
                0,
            ));
            self.y += 1.0;
        }
    }
}
