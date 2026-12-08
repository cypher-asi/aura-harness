//! Side-panel lists and documents painted from what they show rather
//! than from the grid's cells.
//!
//! The terminal UI hands over a view of each list or info document it
//! draws in a side panel ([`aura_ui_terminal::App::pane_views`]) and
//! leaves those rows of the grid blank, marked `skip`, once the frame is
//! captured. A [`PanelList`] is that body drawn from its view, as the
//! terminal draws it ([`PaneView::draw`]), and its band ([`super::bands`])
//! paints these rows in place of the grid's. What was drawn over it
//! afterwards, a notice, still comes from the grid; a popup is painted
//! over it as a layer of its own ([`super::OverlayLayer`]). Whatever
//! reads what the window shows, such as a chevron that turns on a click,
//! reads [`shown_row`].
//!
//! `AURA_DESKTOP_NATIVE_PANELS=0` paints every list from the grid.

use aura_ui_terminal::components::selected_cell_style;
use aura_ui_terminal::view::PaneView;
use aura_ui_terminal::{CellRun, ListBand, Selection, Theme};
use ratatui::buffer::{Cell, CellDiffOption};
use std::borrow::Cow;
use std::ops::Range;
use std::sync::OnceLock;

/// A side panel's list or document drawn from its view: rows as wide as
/// the grid, blank but for the body's columns.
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
    /// The centred icons and held shimmers of each of its rows
    marks: Vec<Vec<CellRun>>,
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
        let marks = (0..view.rows.height)
            .map(|k| super::brush::marks_on(&runs, usize::from(k)))
            .collect();
        Self {
            columns: usize::from(view.rows.x)..usize::from(view.rows.right()),
            rows: view.rows.y..view.rows.bottom(),
            cells: buffer.content,
            content,
            marks,
            width: usize::from(cols),
        }
    }

    /// Whether the piece `columns` of a row of `band` is in this list.
    pub(super) fn holds(&self, band: &ListBand, columns: &Range<usize>) -> bool {
        band.rows.start == self.rows.start
            && self.columns.start <= columns.start
            && columns.end <= self.columns.end
    }

    /// Whether the cell at column `x` of screen row `y` is one of this
    /// list's.
    pub(super) fn holds_cell(&self, x: u16, y: u16) -> bool {
        self.rows.contains(&y) && self.columns.contains(&usize::from(x))
    }

    /// Screen row `y` with this list's columns drawn from its view, when
    /// it is one of the list's rows and the grid is `width` wide.
    pub(crate) fn row(&self, y: u16, width: usize) -> Option<&[Cell]> {
        let k = usize::from(y.checked_sub(self.rows.start)?);
        if !self.rows.contains(&y) || width != self.width {
            return None;
        }
        self.cells.get(k * width..(k + 1) * width)
    }

    /// The grid's screen row `y`, `cells`, with this list's columns drawn
    /// from its view, when it is one of the list's rows.
    pub(super) fn over(&self, y: u16, cells: &[Cell]) -> Option<Vec<Cell>> {
        let drawn = self.row(y, cells.len())?;
        let mut row = cells.to_vec();
        let columns = self.columns.clone();
        row.get_mut(columns.clone())?
            .clone_from_slice(drawn.get(columns)?);
        Some(row)
    }

    /// The content-face columns of screen row `y`.
    pub(crate) fn content(&self, y: u16) -> &[Range<usize>] {
        y.checked_sub(self.rows.start)
            .and_then(|k| self.content.get(usize::from(k)))
            .map_or(&[], Vec::as_slice)
    }

    /// The centred icons and held shimmers of screen row `y`.
    pub(crate) fn marks(&self, y: u16) -> &[CellRun] {
        y.checked_sub(self.rows.start)
            .and_then(|k| self.marks.get(usize::from(k)))
            .map_or(&[], Vec::as_slice)
    }

    /// The cell the list holds at column `x` of screen row `y`, when it
    /// has it: its data, which the brush paints.
    pub fn held_mut(&mut self, x: u16, y: u16) -> Option<&mut Cell> {
        if !self.holds_cell(x, y) {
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

/// Mark the cells of `lists` that `selection` covers as selected text
/// ([`selected_cell_style`]). The grid leaves a hosted list's rows blank and
/// unselected, so the selection is drawn here, on the text the views
/// drew.
pub fn highlight(lists: &mut [PanelList], selection: &Selection, theme: &Theme) {
    for at in selection.cells() {
        for list in lists.iter_mut() {
            if let Some(cell) = list.held_mut(at.x, at.y) {
                cell.set_style(selected_cell_style(theme));
            }
        }
    }
}

/// Screen row `y` of the grid, `cells`, as the window shows it: where a
/// hosted list left its cells blank, the cells its view drew. Cells drawn
/// over the list, a menu's, stay the grid's.
#[must_use]
pub fn shown_row<'a>(lists: &[PanelList], y: u16, cells: &'a [Cell]) -> Cow<'a, [Cell]> {
    let mut row = Cow::Borrowed(cells);
    for list in lists {
        let Some(drawn) = list.row(y, cells.len()) else {
            continue;
        };
        for x in list.columns.clone() {
            let (Some(cell), Some(view)) = (cells.get(x), drawn.get(x)) else {
                continue;
            };
            if cell.diff_option == CellDiffOption::Skip {
                if let Some(slot) = row.to_mut().get_mut(x) {
                    slot.clone_from(view);
                }
            }
        }
    }
    row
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
