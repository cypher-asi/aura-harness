//! Drawing a bar's tabs: their labels and icons, and the accent border
//! around the shown one, by whole cells.
//!
//! A cell has one foreground color and the frame's `─` fills it, so the
//! accent moves a column at a time: half-line glyphs (`╴`, `╶`) would
//! leave a hole in the frame's line rather than a two-colored cell. A tab
//! is some 8 to 14 columns, so a swipe moves a column or two a frame.

use super::{IconTab, Tabs};
use crate::animation::AccentSpan;
use crate::renderer::header::draw_centered;
use crate::renderer::text::display_width;
use crate::{TabStyle, Theme};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

/// Rows of a framed bar: the frame's top, the labels and its bottom.
const FRAMED_HEIGHT: u16 = 3;

/// A tab cell's style. The selected tab is in `text` with no fill;
/// its accent border is drawn around the cell. A tab under the pointer
/// is shaded.
pub(in crate::renderer) fn tab_style(active: bool, hovered: bool, theme: &Theme) -> Style {
    let colors = &theme.colors;
    if active {
        Style::default().fg(colors.text)
    } else if hovered {
        Style::default().bg(colors.surface_hover).fg(colors.muted)
    } else {
        Style::default().fg(colors.muted)
    }
}

/// A tab's style as the theme's tab style lights it: with no lines to
/// mark it ([`TabStyle::Borderless`]) the shown tab's label takes the
/// accent the lines would have had.
fn lit_tab_style(active: bool, hovered: bool, theme: &Theme) -> Style {
    let style = tab_style(active, hovered, theme);
    if active && theme.tab_style == TabStyle::Borderless {
        style.fg(theme.colors.success)
    } else {
        style
    }
}

/// The row of `bar` its labels are drawn on.
const fn label_row(bar: Rect) -> u16 {
    if bar.height >= FRAMED_HEIGHT {
        bar.y + 1
    } else {
        bar.y
    }
}

/// The labelled tabs, cut at `limit` columns from the bar's left edge
/// (the first button's divider), then the icon tabs.
pub(in crate::renderer) fn draw_tabs<T: Copy + PartialEq>(
    buf: &mut Buffer,
    bar: Rect,
    limit: u16,
    tabs: &Tabs<T>,
    theme: &Theme,
) {
    let row = label_row(bar);
    for cell in &tabs.layout.cells {
        if cell.start >= limit {
            break;
        }
        let width = cell.width.min(limit - cell.start);
        let style = lit_tab_style(
            tabs.active == Some(cell.tab),
            tabs.hovered == Some(cell.tab),
            theme,
        );
        draw_centered(
            buf,
            Rect::new(bar.x + cell.start, row, width, 1),
            cell.label,
            style,
        );
    }
    for icon in tabs.icons() {
        draw_icon_tab(buf, tabs, icon, theme);
    }
}

/// The tab drawn as its icon, lit as the labelled tabs are.
fn draw_icon_tab<T: Copy + PartialEq>(
    buf: &mut Buffer,
    tabs: &Tabs<T>,
    icon: IconTab<T>,
    theme: &Theme,
) {
    let Some(cell) = icon.cell else {
        return;
    };
    let style = lit_tab_style(
        tabs.active == Some(icon.tab),
        tabs.hovered == Some(icon.tab),
        theme,
    );
    buf.set_style(cell, style);
    // Both of the icon's columns centered, the blank one included.
    let width = u16::try_from(display_width(icon.icon)).unwrap_or(u16::MAX);
    let x = cell.x + cell.width.saturating_sub(width) / 2;
    buf.set_string(x, cell.y, icon.icon, style);
}

/// The columns of each tab in `tabs`' order, from the bar's left edge:
/// its left divider to its right one, both included. `None` for a tab
/// not drawn: past `limit`, or an icon with no room.
fn slots<T: Copy + PartialEq>(bar: Rect, limit: u16, tabs: &Tabs<T>) -> Vec<Option<(u16, u16)>> {
    let last = bar.width.saturating_sub(1);
    let labelled = tabs.layout.cells.iter().map(|cell| {
        (cell.start < limit).then(|| {
            let width = cell.width.min(limit - cell.start);
            (cell.start.saturating_sub(1), (cell.start + width).min(last))
        })
    });
    let icons = tabs.icons().map(|icon| {
        icon.cell.map(|cell| {
            let start = cell.x.saturating_sub(bar.x);
            (start.saturating_sub(1), (start + cell.width).min(last))
        })
    });
    labelled.chain(icons).collect()
}

/// Whole columns of `share` of `columns`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn columns_of(share: f32, columns: u16) -> u16 {
    // Clamped to `0..=columns`, which fits a `u16`.
    (share * f32::from(columns))
        .round()
        .clamp(0.0, f32::from(columns)) as u16
}

/// The accent border where `accent` is: each tab it covers lit over the
/// share it covers, from its left divider to its right one. `style` says
/// which of the tab's lines take it: the frame around it, only the line
/// under it, or none ([`TabStyle::Borderless`], whose shown label takes
/// the accent instead).
pub(in crate::renderer) fn draw_accent<T: Copy + PartialEq>(
    buf: &mut Buffer,
    bar: Rect,
    limit: u16,
    (tabs, accent): (&Tabs<T>, AccentSpan),
    (color, style): (Color, TabStyle),
) {
    if bar.width < 2 || bar.height == 0 || style == TabStyle::Borderless {
        return;
    }
    for (index, slot) in slots(bar, limit, tabs).into_iter().enumerate() {
        let (Some((left, right)), Some((from, to))) = (slot, accent.cover(index)) else {
            continue;
        };
        let columns = right - left + 1;
        let lit = (
            left + columns_of(from, columns),
            left + columns_of(to, columns),
        );
        if style == TabStyle::Bottom && bar.height >= FRAMED_HEIGHT {
            underline_slot(buf, bar, (left, right), lit, color);
        } else {
            tint_slot(buf, bar, (left, right), lit, color);
        }
    }
}

/// Light the columns `lit.0..lit.1` of the frame's bottom under the slot
/// from `left` to `right`, drawing the line where the panel's borders
/// left it blank, so the shown tab is underlined either way.
fn underline_slot(
    buf: &mut Buffer,
    bar: Rect,
    (left, right): (u16, u16),
    lit: (u16, u16),
    color: Color,
) {
    let bottom = bar.y + FRAMED_HEIGHT - 1;
    for column in lit.0.max(left)..lit.1.min(right + 1) {
        if let Some(cell) = buf.cell_mut((bar.x + column, bottom)) {
            if cell.symbol() == " " {
                cell.set_symbol("─");
            }
            cell.fg = color;
        }
    }
}

/// Recolor the frame around the cell `width` columns wide starting
/// `start` columns from the bar's left edge, as the accent does a shown
/// tab: for a button lit like one.
pub(in crate::renderer) fn outline_cell(
    buf: &mut Buffer,
    bar: Rect,
    (start, width): (u16, u16),
    color: Color,
) {
    if width == 0 || bar.width < 2 {
        return;
    }
    let left = start.saturating_sub(1);
    let right = (start + width).min(bar.width - 1);
    tint_slot(buf, bar, (left, right), (left, right + 1), color);
}

/// Light the columns `lit.0..lit.1` of the slot from `left` to `right`:
/// the frame's top and bottom over them, and each divider whose column
/// is lit.
fn tint_slot(
    buf: &mut Buffer,
    bar: Rect,
    (left, right): (u16, u16),
    lit: (u16, u16),
    color: Color,
) {
    let (from, to) = (lit.0.max(left), lit.1.min(right + 1));
    if from >= to {
        return;
    }
    if bar.height >= FRAMED_HEIGHT {
        for column in from..to {
            tint(buf, bar.x + column, bar.y, color);
            tint(buf, bar.x + column, bar.y + 2, color);
        }
    }
    let row = label_row(bar);
    if from == left {
        tint(buf, bar.x + left, row, color);
    }
    if to > right {
        tint(buf, bar.x + right, row, color);
    }
}

fn tint(buf: &mut Buffer, x: u16, y: u16, color: Color) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.fg = color;
    }
}
