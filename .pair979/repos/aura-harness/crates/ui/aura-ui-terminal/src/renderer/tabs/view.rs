//! A bar's tabs as zui nodes: their labels and icons, lit by state, and
//! the accent around the shown one, by whole cells.
//!
//! A cell has one foreground colour and the frame's `─` fills it, so the
//! accent moves a column at a time: it colours the frame's cells over
//! the share of each tab it covers (`accent-ink`), the frame's lines
//! keeping their joints. Under [`TabStyle::Bottom`] it is a line of its
//! own under the shown tab (`accent-rule`), drawn where the panel's
//! borders left the row blank. A tab is some 8 to 14 columns, so a swipe
//! moves a column or two a frame.

use super::{IconTab, Tabs};
use crate::animation::AccentSpan;
use crate::components::truncate_record_info;
use crate::renderer::chrome::Scene;
use crate::{TabStyle, Theme};
use ratatui::{buffer::Buffer, layout::Rect};
use zui::{Node, State};

/// Rows of a framed bar: the frame's top, the labels and its bottom.
const FRAMED_HEIGHT: u16 = 3;

/// The row of `bar` its labels are drawn on.
const fn label_row(bar: Rect) -> u16 {
    if bar.height >= FRAMED_HEIGHT {
        bar.y + 1
    } else {
        bar.y
    }
}

/// A tab's label node: shown, under the pointer, and in the accent when
/// the theme's tab style draws no lines to mark the shown one.
fn tab_node(text: &str, (active, hovered): (bool, bool), style: TabStyle) -> Node {
    Node::text(text)
        .class("tab")
        .state(State::Selected, active)
        .state(State::Hover, hovered && !active)
        .variant_if("lit", style == TabStyle::Borderless)
}

/// Place the labelled tabs, cut at `limit` columns from the bar's left
/// edge (the first button's divider), then the icon tabs.
pub(in crate::renderer) fn place_tabs<T: Copy + PartialEq>(
    scene: &mut Scene,
    (bar, limit): (Rect, u16),
    tabs: &Tabs<T>,
    style: TabStyle,
) {
    let row = label_row(bar);
    for cell in &tabs.layout.cells {
        if cell.start >= limit {
            break;
        }
        let width = cell.width.min(limit - cell.start);
        let lit = (
            tabs.active == Some(cell.tab),
            tabs.hovered == Some(cell.tab),
        );
        let label = truncate_record_info(cell.label, usize::from(width));
        let at = Rect::new(bar.x + cell.start, row, width, 1);
        scene.place(at, tab_node(&label, lit, style));
    }
    for icon in tabs.icons() {
        place_icon_tab(scene, tabs, icon, style);
    }
}

/// The tab drawn as its icon, lit as the labelled tabs are: both of the
/// icon's columns centred, the blank one included.
fn place_icon_tab<T: Copy + PartialEq>(
    scene: &mut Scene,
    tabs: &Tabs<T>,
    icon: IconTab<T>,
    style: TabStyle,
) {
    let Some(cell) = icon.cell else {
        return;
    };
    let lit = (
        tabs.active == Some(icon.tab),
        tabs.hovered == Some(icon.tab),
    );
    scene.place(cell, tab_node(icon.icon, lit, style));
}

/// Draw the labelled tabs and the icon tabs of `tabs` into `bar`: a
/// strip of tabs with no frame of its own.
pub(in crate::renderer) fn draw_tabs<T: Copy + PartialEq>(
    buf: &mut Buffer,
    bar: Rect,
    limit: u16,
    tabs: &Tabs<T>,
    theme: &Theme,
) {
    let mut scene = Scene::new(bar, theme);
    place_tabs(&mut scene, (bar, limit), tabs, theme.tab_style);
    scene.draw(buf);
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

/// Place the accent where `accent` is: each tab it covers lit over the
/// share it covers, from its left divider to its right one. `style` says
/// which of the tab's lines take it: the frame around it, only the line
/// under it, or none ([`TabStyle::Borderless`], whose shown label takes
/// the accent instead).
pub(in crate::renderer) fn place_accent<T: Copy + PartialEq>(
    scene: &mut Scene,
    (bar, limit): (Rect, u16),
    (tabs, accent): (&Tabs<T>, AccentSpan),
    style: TabStyle,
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
            underline_slot(scene, bar, (left, right), lit);
        } else {
            tint_slot(scene, bar, (left, right), lit);
        }
    }
}

/// A line under the columns `lit.0..lit.1` of the slot from `left` to
/// `right`, on the frame's bottom row: the shown tab underlined.
fn underline_slot(scene: &mut Scene, bar: Rect, (left, right): (u16, u16), lit: (u16, u16)) {
    let (from, to) = (lit.0.max(left), lit.1.min(right + 1));
    if from < to {
        let at = Rect::new(bar.x + from, bar.y + FRAMED_HEIGHT - 1, to - from, 1);
        scene.place(at, Node::column().class("accent-rule"));
    }
}

/// Light the cells over `start` columns from the bar's left edge, `width`
/// wide, as the accent does a shown tab: the frame around them. For a
/// button lit like one.
pub(in crate::renderer) fn place_outline(scene: &mut Scene, bar: Rect, (start, width): (u16, u16)) {
    if width == 0 || bar.width < 2 {
        return;
    }
    let left = start.saturating_sub(1);
    let right = (start + width).min(bar.width - 1);
    tint_slot(scene, bar, (left, right), (left, right + 1));
}

/// Light the columns `lit.0..lit.1` of the slot from `left` to `right`:
/// the frame's top and bottom over them, and each divider whose column
/// is lit.
fn tint_slot(scene: &mut Scene, bar: Rect, (left, right): (u16, u16), lit: (u16, u16)) {
    let (from, to) = (lit.0.max(left), lit.1.min(right + 1));
    if from >= to {
        return;
    }
    let ink = |scene: &mut Scene, x: u16, y: u16, width: u16| {
        let at = Rect::new(bar.x + x, y, width, 1);
        scene.place(at, Node::text("").class("accent-ink"));
    };
    if bar.height >= FRAMED_HEIGHT {
        ink(scene, from, bar.y, to - from);
        ink(scene, from, bar.y + 2, to - from);
    }
    let row = label_row(bar);
    if from == left {
        ink(scene, left, row, 1);
    }
    if to > right {
        ink(scene, right, row, 1);
    }
}
