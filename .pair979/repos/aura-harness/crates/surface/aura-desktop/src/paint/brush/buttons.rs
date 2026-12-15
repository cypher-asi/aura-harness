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
//! its width and the column of its first glyph. Its words may be
//! content-face text instead, as Send Now's are: those cells are a
//! content run in place of the button's mark, and are taken as the button's
//! all the same, set in the proportional face. Its cells keep their
//! glyphs but take the fill around the button, and while it is lit its
//! hover fill is painted under them as the icon square's height and
//! corners, across its cells and past each side as far as a small icon
//! button's square reaches past its three cells. So a row of mixed
//! buttons, as a drawer's `+N more` beside its icons, lights the same.
//!
//! A row painted taller than a cell, in a list band, keeps the same
//! square: it is worked out from the font, not the row.

use super::{is_content, Brush, Look, Row};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::scene::Layers;
use crate::shapes::icon::{button_side, line_width, text_button_box};
use crate::zui_paint::{self, Canvas, NoImages};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui::zui_look::icon_key;
use aura_ui_terminal::components::{icon_button_mark, text_button_mark};
use aura_ui_terminal::Icon;
use ratatui::buffer::CellDiffOption;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;
use zui::paint::{DisplayList, Item};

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
    /// The buttons wholly inside `columns` of `row` and outside `flow`,
    /// a button with words counting its cells in the `content` runs as
    /// its own; `bg` is the fill around a button with no plain cell
    /// beside it.
    pub(super) fn of(
        row: &Row<'_>,
        (columns, flow): (&Range<usize>, &Range<usize>),
        content: &[Range<usize>],
        bg: Color,
    ) -> Self {
        let outside = |c: &Range<usize>| c.end <= flow.start || flow.end <= c.start;
        let mut icons = find(row, columns, bg);
        icons.retain(|button| outside(&button.columns));
        let mut texts = find_text(row, columns, content, bg);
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
fn find_text(
    row: &Row<'_>,
    columns: &Range<usize>,
    content: &[Range<usize>],
    bg: Color,
) -> Vec<TextButton> {
    let mut found = Vec::new();
    let mut col = columns.start;
    while col < columns.end {
        if let Some(button) = text_button_at(row, (columns, content), col, bg) {
            col = button.columns.end;
            found.push(button);
        } else {
            col += 1;
        }
    }
    found
}

/// The button with words whose first glyph is in column `col`, when it
/// is one and every one of its cells carries its mark or is one of its
/// words set in the content face.
fn text_button_at(
    row: &Row<'_>,
    (columns, content): (&Range<usize>, &[Range<usize>]),
    col: usize,
    bg: Color,
) -> Option<TextButton> {
    let cell = row.cells.get(col)?;
    let mark = text_button_mark(cell)?;
    if cell.diff_option == CellDiffOption::Skip || cell.symbol().trim().is_empty() {
        return None;
    }
    let start = col.checked_sub(usize::from(mark.1))?;
    let end = start + usize::from(mark.0);
    if start < columns.start || end > columns.end {
        return None;
    }
    let whole = (start..end)
        .all(|at| text_button_mark(&row.cells[at]) == Some(mark) || is_content(at, content));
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
    if cell.diff_option == CellDiffOption::Skip || cell.symbol().trim().is_empty() {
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

/// A button's square or lit box `rect` in `fill`, its corners rounded
/// as every button's are.
fn square_item(rect: Rectangle, fill: Option<Color>) -> Item {
    let fill = fill.map(|color| {
        let [r, g, b, a] = rgba(color);
        zui::Color::rgba(r, g, b, a)
    });
    Item::Rect {
        rect: zui::Rect::new(rect.x, rect.y, rect.width, rect.height),
        fill,
        border: None,
        radius: f32::from(ICON_BUTTON_RADIUS),
        shadow: None,
    }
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
        let cells = (
            self.x_at(button.columns.start),
            self.x_at(button.columns.end),
        );
        let lit = text_button_box(&self.metrics, cells, 0.0);
        zui_paint::boxes(&[square_item(lit, Some(bg))], &mut out.under);
    }

    /// The middle of `columns`, across.
    fn middle(&self, columns: &Range<usize>) -> f32 {
        (self.x_at(columns.start) + self.x_at(columns.end)) / 2.0
    }

    /// The square of an icon button whose cells' middle is at `middle`:
    /// [`button_side`] across, centred there and on the row, on whole
    /// pixels.
    fn square(&self, middle: f32) -> Rectangle {
        let side = button_side(&self.metrics);
        Rectangle::new(
            Point::new(
                (middle - side / 2.0).round(),
                ((self.metrics.cell.height - side) / 2.0).round(),
            ),
            Size::new(side, side),
        )
    }

    /// `button` of `row` as its square, through zui: the hover fill
    /// while it is lit, then its icon, or its glyph when that is not one
    /// of the icons.
    pub(super) fn icon_button(&mut self, out: &mut Layers, row: &Row<'_>, button: &IconButton) {
        let look = row.looks[button.glyph];
        let middle = self.middle(&button.columns);
        let square = self.square(middle);
        let mut list = DisplayList::default();
        if look.bg != button.around {
            list.items.push(square_item(square, Some(look.bg)));
        }
        let symbol = row.cells[button.glyph].symbol();
        let mut chars = symbol.chars();
        let icon = match (chars.next().and_then(Icon::from_char), chars.next()) {
            (Some(icon), None) if !look.hidden => Some(icon),
            _ => None,
        };
        let line = line_width(&self.metrics);
        if let Some(icon) = icon {
            let [r, g, b, a] = rgba(look.fg);
            list.items.push(Item::Icon {
                rect: zui_paint::icon_at(square, line),
                name: icon_key(icon),
                color: zui::Color::rgba(r, g, b, a),
            });
        }
        let text = &mut *self.text;
        let canvas = &mut Canvas {
            text,
            images: &mut NoImages,
            line,
        };
        zui_paint::paint(&list, canvas, out);
        if look.hidden || icon.is_some() {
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
