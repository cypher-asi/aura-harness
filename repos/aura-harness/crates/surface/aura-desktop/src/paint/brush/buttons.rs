//! Buttons drawn as the design system's one box.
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
//! A boxed text button ([`text_button_width`]), such as the footer's
//! placement switch, is lit in the same box ([`button_box`]): as tall as
//! the square, with the same corners, across its columns. Its cells take
//! the fill around it and keep their glyphs, so its words stay where the
//! terminal UI put them.
//!
//! A row painted taller than a cell, in a list band, keeps the same
//! box: it is worked out from the font, not the row.

use super::{Brush, Look, Row};
use crate::geom::{rgba, Color, Rectangle};
use crate::scene::Layers;
use crate::shapes::icon::{boxed_size, button_box, button_side, fill_button, icon_in, line_width};
use aura_ui_terminal::components::{icon_button_mark, text_button_width};
use aura_ui_terminal::Icon;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// What a marked button on a row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A glyph alone, in the column given, drawn in the square
    Icon(usize),
    /// Words, left on its cells
    Text,
}

/// A marked button on a row.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct IconButton {
    /// Its columns
    pub(super) columns: Range<usize>,
    /// What it shows
    kind: Kind,
    /// The background around it, which its cells take
    around: Color,
}

impl IconButton {
    /// Whether it shows words rather than a glyph alone.
    pub(super) const fn is_text(&self) -> bool {
        matches!(self.kind, Kind::Text)
    }
}

/// The marked buttons wholly inside `columns` of `row`, left to right; a
/// button only part of which is in them is left to its cells. `bg` is
/// the fill around a button with no unmarked cell beside it.
pub(super) fn find(row: &Row<'_>, columns: &Range<usize>, bg: Color) -> Vec<IconButton> {
    let mut found = Vec::new();
    let mut col = columns.start;
    while col < columns.end {
        let at = button_at(row, columns, col).or_else(|| text_button_at(row, columns, col));
        if let Some((cells, kind)) = at {
            col = cells.end;
            found.push(IconButton {
                around: around(row, columns, cells.clone()).unwrap_or(bg),
                columns: cells,
                kind,
            });
        } else {
            col += 1;
        }
    }
    found
}

/// The icon button whose glyph is in column `col`, when it is one: its
/// first marked cell that is not blank.
fn button_at(row: &Row<'_>, columns: &Range<usize>, col: usize) -> Option<(Range<usize>, Kind)> {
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
    whole.then_some((start..end, Kind::Icon(col)))
}

/// The boxed text button that starts at column `col`, when one does:
/// as many cells as its mark says from there, all carrying the mark.
fn text_button_at(
    row: &Row<'_>,
    columns: &Range<usize>,
    col: usize,
) -> Option<(Range<usize>, Kind)> {
    let width = text_button_width(row.cells.get(col)?)?;
    let end = col + usize::from(width);
    if end > columns.end {
        return None;
    }
    let whole = (col..end).all(|at| text_button_width(&row.cells[at]) == Some(width));
    whole.then_some((col..end, Kind::Text))
}

/// Whether `col` of `row` is part of a marked button.
fn is_marked(row: &Row<'_>, col: usize) -> bool {
    let cell = &row.cells[col];
    icon_button_mark(cell).is_some() || text_button_width(cell).is_some()
}

/// The background of the nearest cell beside `button` in `columns` that
/// is not part of a marked button, the left side first.
fn around(row: &Row<'_>, columns: &Range<usize>, button: Range<usize>) -> Option<Color> {
    let plain = |at: &usize| !is_marked(row, *at);
    let left = (columns.start..button.start).rev().find(plain);
    let beside = left.or_else(|| (button.end..columns.end).find(plain))?;
    Some(row.looks[beside].bg)
}

/// `looks` with the cells of `buttons` in the fill around them, an icon
/// button's showing nothing, for the backgrounds and glyphs of the rest.
pub(super) fn hidden(looks: &[Look], buttons: &[IconButton]) -> Vec<Look> {
    let mut looks = looks.to_vec();
    for button in buttons {
        for look in &mut looks[button.columns.clone()] {
            look.bg = button.around;
            look.hidden |= !button.is_text();
        }
    }
    looks
}

impl Brush<'_> {
    /// The box `button` of `row` is lit in.
    fn box_of(&self, button: &IconButton) -> Rectangle {
        let (left, right) = (
            self.x_at(button.columns.start),
            self.x_at(button.columns.end),
        );
        if button.is_text() {
            return button_box(&self.metrics, (left, right), 0.0);
        }
        let half = button_side(&self.metrics) / 2.0;
        let middle = (left + right) / 2.0;
        button_box(&self.metrics, (middle - half, middle + half), 0.0)
    }

    /// The hover fill of `button` of `row` while it is lit: its box in
    /// the lit cells' color. Nothing at rest, when its cells have the
    /// fill around it.
    pub(super) fn button_fill(&self, out: &mut Layers, row: &Row<'_>, button: &IconButton) {
        let first = match button.kind {
            Kind::Icon(glyph) => glyph,
            Kind::Text => button.columns.start,
        };
        let bg = row.looks[first].bg;
        if bg != button.around {
            fill_button(&mut out.under, self.box_of(button), bg);
        }
    }

    /// `button` of `row` as its square: the hover fill while it is lit,
    /// then its icon, or its glyph when that is not one of the icons. A
    /// text button's glyphs are its cells', so only its fill is drawn.
    pub(super) fn icon_button(&mut self, out: &mut Layers, row: &Row<'_>, button: &IconButton) {
        let Kind::Icon(glyph) = button.kind else {
            return;
        };
        self.button_fill(out, row, button);
        let look = row.looks[glyph];
        if look.hidden {
            return;
        }
        let square = self.box_of(button);
        let symbol = row.cells[glyph].symbol();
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
        let columns = &button.columns;
        let middle = (self.x_at(columns.start) + self.x_at(columns.end)) / 2.0;
        self.symbol(out, symbol, middle - width / 2.0, &glyph);
    }
}

#[cfg(test)]
mod tests;
