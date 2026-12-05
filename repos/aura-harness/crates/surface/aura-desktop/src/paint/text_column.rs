//! Which column of a field's text the pointer is on, where the text is
//! set in the proportional face, narrower than its cells: the column
//! whose caret, as the caret is painted there, is nearest the pointer.
//! The terminal UI takes the press on that column, so a press, a drag or
//! a double click lands on the character painted under the pointer.

use super::brush::{content_columns, Brush, Row};
use super::panels::{self, PanelList};
use crate::grid::{Metrics, Palette};
use aura_ui_terminal::ContentRun;
use ratatui::buffer::Cell;
use ratatui::layout::Position;
use std::ops::Range;

/// The grid as last painted, for measuring a row's text.
pub struct GridText<'a> {
    pub cells: &'a [Cell],
    pub cols: u16,
    pub lists: &'a [PanelList],
    pub content: &'a [ContentRun],
    pub metrics: Metrics,
    pub palette: Palette,
    /// The grid's left edge, in pixels
    pub origin: f32,
}

/// The column of `columns` on row `at.y` whose caret is nearest `x`,
/// pixels across the grid's part of the window; `at.x` when the row is
/// not on the grid.
#[must_use]
pub fn text_column_at(grid: &GridText<'_>, at: Position, columns: Range<u16>, x: f32) -> u16 {
    let width = usize::from(grid.cols);
    let start = usize::from(at.y) * width;
    let Some(cells) = grid.cells.get(start..start + width) else {
        return at.x;
    };
    let shown = panels::shown_row(grid.lists, at.y, cells);
    let list = grid.lists.iter().find(|list| list.holds_cell(at.x, at.y));
    let content = match list {
        Some(list) => list.content(at.y).to_vec(),
        None => content_columns(grid.content, usize::from(at.y)),
    };
    crate::text::with(|text| {
        let mut brush = Brush {
            text,
            metrics: grid.metrics,
            palette: grid.palette,
            origin: grid.origin,
            corner: 0,
        };
        let looks = brush.looks(&shown);
        let row = Row {
            cells: &shown,
            looks: &looks,
        };
        let last = columns.end.saturating_sub(1).max(columns.start);
        (columns.start..=last)
            .map(|column| {
                let caret = brush.caret_x(&row, &content, usize::from(column));
                (column, (caret - x).abs())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(at.x, |(column, _)| column)
    })
}
