//! Side-panel lists painted from what they show rather than from the
//! grid's cells.
//!
//! The terminal UI hands over a view of each list it draws in a side
//! panel ([`aura_ui_terminal::App::pane_views`]) and still lays the list
//! out in the grid, where the pointer and text selection find it. A
//! [`PanelList`] is that list drawn from its view, as the terminal draws
//! it ([`PaneView::draw`]), and the list's band ([`super::bands`]) paints
//! these rows in place of the grid's: what a panel shows no longer
//! depends on the cells under it. What was drawn over the list
//! afterwards, a menu or a notice, still comes from the grid, on top.
//!
//! `AURA_DESKTOP_NATIVE_PANELS=0` paints every list from the grid.

use aura_ui_terminal::view::PaneView;
use aura_ui_terminal::{ListBand, Theme};
use ratatui::buffer::Cell;
use std::ops::Range;
use std::sync::OnceLock;

/// A side panel's list drawn from its view: rows as wide as the grid,
/// blank but for the list's columns.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelList {
    /// The columns of its rows, inside its panel's borders
    columns: Range<usize>,
    /// Its screen rows: those its items are drawn in
    rows: Range<u16>,
    /// Its rows' cells, row after row
    cells: Vec<Cell>,
    /// The content-face columns of each of its rows
    content: Vec<Vec<Range<usize>>>,
    /// A grid row's width
    width: usize,
}

impl PanelList {
    /// The list `view` shows, drawn with `theme` for a grid `cols` wide.
    #[must_use]
    pub fn new(view: &PaneView, cols: u16, theme: &Theme) -> Self {
        let (buffer, runs) = view.draw(cols, theme);
        let content = (0..view.rows.height)
            .map(|k| super::brush::content_columns(&runs, usize::from(k)))
            .collect();
        Self {
            columns: usize::from(view.rows.x)..usize::from(view.rows.right()),
            rows: view.rows.y..view.rows.bottom(),
            cells: buffer.content,
            content,
            width: usize::from(cols),
        }
    }

    /// Whether the piece `columns` of a row of `band` is in this list.
    pub(super) fn holds(&self, band: &ListBand, columns: &Range<usize>) -> bool {
        band.rows.start == self.rows.start
            && self.columns.start <= columns.start
            && columns.end <= self.columns.end
    }

    /// Screen row `y` with this list's columns drawn from its view, when
    /// it is one of the list's rows and the grid is `width` wide.
    pub(super) fn row(&self, y: u16, width: usize) -> Option<&[Cell]> {
        let k = usize::from(y.checked_sub(self.rows.start)?);
        if !self.rows.contains(&y) || width != self.width {
            return None;
        }
        self.cells.get(k * width..(k + 1) * width)
    }

    /// The content-face columns of screen row `y`.
    pub(super) fn content(&self, y: u16) -> &[Range<usize>] {
        y.checked_sub(self.rows.start)
            .and_then(|k| self.content.get(usize::from(k)))
            .map_or(&[], Vec::as_slice)
    }

    /// The cell at column `x` of screen row `y`, when the list has it.
    pub fn cell_mut(&mut self, x: u16, y: u16) -> Option<&mut Cell> {
        if !self.rows.contains(&y) || !self.columns.contains(&usize::from(x)) {
            return None;
        }
        let k = usize::from(y - self.rows.start);
        self.cells.get_mut(k * self.width + usize::from(x))
    }
}

/// The lists of `views`, drawn with `theme` for a grid `cols` wide.
#[must_use]
pub fn lists(views: &[PaneView], cols: u16, theme: &Theme) -> Vec<PanelList> {
    views
        .iter()
        .map(|view| PanelList::new(view, cols, theme))
        .collect()
}

/// Whether side-panel lists are painted from their views: unless
/// `AURA_DESKTOP_NATIVE_PANELS` is `0`, `false` or `off`.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("AURA_DESKTOP_NATIVE_PANELS")
            .map_or(true, |value| !matches!(value.trim(), "0" | "false" | "off"))
    })
}

#[cfg(test)]
mod tests;
