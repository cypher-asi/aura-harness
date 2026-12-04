//! Icon-only buttons drawn as the design system's one square.
//!
//! The terminal UI writes an icon button as cells: its glyph padded by
//! its size, so it takes two, three or four columns by the icon and the
//! size, and its hover fill is those cells. Each of its cells carries the
//! button's mark ([`icon_button_mark`]): its width and the column of its
//! glyph. Here every marked button is painted the same instead: a square
//! [`button_side`] pixels across, centred on its cells and on the row,
//! filled only while the button is lit, its corners rounded to
//! [`ICON_BUTTON_RADIUS`], and its icon at the boxed size
//! ([`boxed_size`]) in the middle in the glyph's own color. Its cells
//! take the fill around the button and show nothing, so no cell's
//! background or half-placed glyph is left.
//!
//! A button with words carries a mark of its own ([`text_button_mark`]):
//! its width and the column of its first glyph. Its cells keep their
//! glyphs but take the fill around the button, and while it is lit its
//! hover fill is painted under them as the icon square's height and
//! corners, across its cells and past each side as far as a small icon
//! button's square reaches past its three cells. So a row of mixed
//! buttons, as a drawer's `+N more` beside its icons, lights the same.
//!
//! A row painted taller than a cell, in a list band, keeps the same
//! square: it is worked out from the font, not the row.

use super::{Brush, Look, Row};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::scene::{fill_round, Layers};
use crate::shapes::icon::{boxed_size, button_side, icon_in, line_width};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::components::{icon_button_mark, text_button_mark};
use aura_ui_terminal::Icon;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// Columns of a small icon-only button: its glyph padded on each side.
const SMALL_ICON_COLUMNS: f32 = 3.0;

/// An icon-only button on a row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct IconButton {
    /// Its columns
    pub(super) columns: Range<usize>,
    /// The column of its glyph
    glyph: usize,
    /// The background around it, which its cells take
    around: Color,
}

/// A button with words on a row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TextButton {
    /// Its columns
    pub(super) columns: Range<usize>,
    /// Its hover fill, while it is lit
    lit: Option<Color>,
    /// The background around it, which its cells take
    around: Color,
}

/// The buttons of a piece of a row, outside its prose.
pub(super) struct Found {
    pub(super) icons: Vec<IconButton>,
    pub(super) texts: Vec<TextButton>,
}

impl Found {
    /// The buttons wholly inside `columns` of `row` and outside `flow`;
    /// `bg` is the fill around a button with no plain cell beside it.
    pub(super) fn of(
        row: &Row<'_>,
        columns: &Range<usize>,
        flow: &Range<usize>,
        bg: Color,
    ) -> Self {
        let outside = |c: &Range<usize>| c.end <= flow.start || flow.end <= c.start;
        let mut icons = find(row, columns, bg);
        icons.retain(|button| outside(&button.columns));
        let mut texts = find_text(row, columns, bg);
        texts.retain(|button| outside(&button.columns));
        Self { icons, texts }
    }

    /// `looks` with every button's cells in the fill around it, an icon
    /// button's showing nothing; `None` when there is no button.
    pub(super) fn hidden(&self, looks: &[Look]) -> Option<Vec<Look>> {
        if self.icons.is_empty() && self.texts.is_empty() {
            return None;
        }
        let mut looks = hidden(looks, &self.icons);
        for button in &self.texts {
            for look in &mut looks[button.columns.clone()] {
                look.bg = button.around;
            }
        }
        Some(looks)
    }
}

/// Whether the cell at `at` of `row` is part of no button.
fn is_plain(row: &Row<'_>, at: usize) -> bool {
    let cell = &row.cells[at];
    icon_button_mark(cell).is_none() && text_button_mark(cell).is_none()
}

/// The buttons with words wholly inside `columns` of `row`, left to
/// right, each found by its first glyph.
fn find_text(row: &Row<'_>, columns: &Range<usize>, bg: Color) -> Vec<TextButton> {
    let mut found = Vec::new();
    let mut col = columns.start;
    while col < columns.end {
        if let Some(button) = text_button_at(row, columns, col, bg) {
            col = button.columns.end;
            found.push(button);
        } else {
            col += 1;
        }
    }
    found
}

/// The button with words whose first glyph is in column `col`, when it
/// is one and every one of its cells carries its mark.
fn text_button_at(
    row: &Row<'_>,
    columns: &Range<usize>,
    col: usize,
    bg: Color,
) -> Option<TextButton> {
    let cell = row.cells.get(col)?;
    let mark = text_button_mark(cell)?;
    if cell.skip || cell.symbol().trim().is_empty() {
        return None;
    }
    let start = col.checked_sub(usize::from(mark.1))?;
    let end = start + usize::from(mark.0);
    if start < columns.start || end > columns.end {
        return None;
    }
    let whole = (start..end).all(|at| text_button_mark(&row.cells[at]) == Some(mark));
    let around = around(row, columns, start..end).unwrap_or(bg);
    let fill = row.looks[col].bg;
    whole.then(|| TextButton {
        columns: start..end,
        lit: (fill != around).then_some(fill),
        around,
    })
}

/// The icon buttons wholly inside `columns` of `row`, left to right; a
/// button only part of which is in them is left to its cells. `bg` is
/// the fill around a button with no unmarked cell beside it.
pub(super) fn find(row: &Row<'_>, columns: &Range<usize>, bg: Color) -> Vec<IconButton> {
    let mut found = Vec::new();
    let mut col = columns.start;
    while col < columns.end {
        if let Some(button) = button_at(row, columns, col, bg) {
            col = button.columns.end;
            found.push(button);
        } else {
            col += 1;
        }
    }
    found
}

/// The button whose glyph is in column `col`, when it is one: its first
/// marked cell that is not blank.
fn button_at(row: &Row<'_>, columns: &Range<usize>, col: usize, bg: Color) -> Option<IconButton> {
    let cell = row.cells.get(col)?;
    let mark = icon_button_mark(cell)?;
    if cell.skip || cell.symbol().trim().is_empty() {
        return None;
    }
    let start = col.checked_sub(usize::from(mark.1))?;
    let end = start + usize::from(mark.0);
    if start < columns.start || end > columns.end {
        return None;
    }
    let whole = (start..end).all(|at| icon_button_mark(&row.cells[at]) == Some(mark));
    whole.then(|| IconButton {
        columns: start..end,
        glyph: col,
        around: around(row, columns, start..end).unwrap_or(bg),
    })
}

/// The background of the nearest cell beside `button` in `columns` that
/// is not part of a button, the left side first.
fn around(row: &Row<'_>, columns: &Range<usize>, button: Range<usize>) -> Option<Color> {
    let plain = |at: &usize| is_plain(row, *at);
    let left = (columns.start..button.start).rev().find(plain);
    let beside = left.or_else(|| (button.end..columns.end).find(plain))?;
    Some(row.looks[beside].bg)
}

/// `looks` with the cells of `buttons` in the fill around them and
/// showing nothing, for the backgrounds and glyphs of the rest.
fn hidden(looks: &[Look], buttons: &[IconButton]) -> Vec<Look> {
    let mut looks = looks.to_vec();
    for button in buttons {
        for look in &mut looks[button.columns.clone()] {
            look.bg = button.around;
            look.hidden = true;
        }
    }
    looks
}

impl Brush<'_> {
    /// `button`'s hover fill while it is lit: as tall as the icon square
    /// and centred on the row as it is, its corners rounded the same,
    /// across its cells and past each side as far as a small icon
    /// button's square reaches past its three cells.
    pub(super) fn text_button(&self, out: &mut Layers, button: &TextButton) {
        let Some(bg) = button.lit else {
            return;
        };
        let side = button_side(&self.metrics);
        let reach = ((side - SMALL_ICON_COLUMNS * self.metrics.cell.width) / 2.0).max(0.0);
        let left = (self.x_at(button.columns.start) - reach).round();
        let right = (self.x_at(button.columns.end) + reach).round();
        let top = ((self.metrics.cell.height - side) / 2.0).round();
        fill_round(
            &mut out.under,
            left,
            top,
            right - left,
            side,
            bg,
            ICON_BUTTON_RADIUS,
        );
    }

    /// `button` of `row` as its square: the hover fill while it is lit,
    /// then its icon, or its glyph when that is not one of the icons.
    pub(super) fn icon_button(&mut self, out: &mut Layers, row: &Row<'_>, button: &IconButton) {
        let look = row.looks[button.glyph];
        let side = button_side(&self.metrics);
        let (left, right) = (
            self.x_at(button.columns.start),
            self.x_at(button.columns.end),
        );
        let middle = (left + right) / 2.0;
        let square = Rectangle::new(
            Point::new(
                (middle - side / 2.0).round(),
                ((self.metrics.cell.height - side) / 2.0).round(),
            ),
            Size::new(side, side),
        );
        if look.bg != button.around {
            let (x, y, bg) = (square.x, square.y, look.bg);
            fill_round(&mut out.under, x, y, side, side, bg, ICON_BUTTON_RADIUS);
        }
        if look.hidden {
            return;
        }
        let symbol = row.cells[button.glyph].symbol();
        let mut chars = symbol.chars();
        if let (Some(icon), None) = (chars.next().and_then(Icon::from_char), chars.next()) {
            let size = boxed_size(square, line_width(&self.metrics));
            let atlas = self.text.atlas_mut();
            icon_in(&mut out.under, atlas, icon, square, size, rgba(look.fg));
            return;
        }
        #[allow(clippy::cast_precision_loss)] // a glyph is a cell or two
        let width = symbol.width().max(1) as f32 * self.metrics.cell.width;
        let glyph = Look {
            underline: None,
            strike: false,
            ..look
        };
        self.symbol(out, symbol, middle - width / 2.0, &glyph);
    }
}

#[cfg(test)]
mod tests;
