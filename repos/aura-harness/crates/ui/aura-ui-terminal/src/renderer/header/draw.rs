//! Drawing a header bar: its frame, tabs, info cell and buttons.

use super::HOSTED_ICONS;
use super::{close_button, close_cell, ExpandButton, PanelHeader, ScopeButton, FRAMED_HEIGHT};
use crate::animation::AccentSpan;
use crate::components::{truncate_record_info, Button};
use crate::renderer::tabs::{draw_accent, draw_tabs, outline_cell, tab_style};
use crate::renderer::text::display_width;
use crate::{TabStyle, Theme};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, Frame};

/// Draw `header` into `bar`, the area `split` gave it, its tabs' accent
/// where `accent` puts it.
pub(in crate::renderer) fn render_panel_header<T: Copy + PartialEq>(
    frame: &mut Frame,
    bar: Rect,
    header: &PanelHeader<'_, T>,
    accent: Option<AccentSpan>,
    theme: &Theme,
) {
    if bar.width < 2 || bar.height == 0 {
        return;
    }
    let frame_style = Style::default().fg(super::super::chrome::border_color(theme));
    let buf = frame.buffer_mut();
    if header.hosted {
        // With the borders off the front end's bar sits on blank rows.
        if theme.panel_borders {
            draw_hosted_frame(buf, bar, frame_style);
        }
        return;
    }
    let parts = BarParts::new(bar, header, theme.tab_style);
    draw_frame(buf, &parts, (frame_style, theme.panel_borders));
    draw_tabs(buf, bar, parts.limit, &header.tabs, theme);
    draw_scope_button(buf, &parts, theme);
    if let Some(accent) = accent {
        let color = theme.colors.success;
        let lines = (color, theme.tab_style);
        draw_accent(buf, bar, parts.limit, (&header.tabs, accent), lines);
    }
    draw_info_cell(buf, &parts, header, theme);
    draw_buttons(buf, &parts, theme);
}

/// Where the parts of a bar the grid draws itself fall.
struct BarParts {
    bar: Rect,
    framed: bool,
    /// The row with the labels
    middle: u16,
    /// The bar's last column
    last: u16,
    /// The column the tabs stop at
    limit: u16,
    dividers: Vec<u16>,
    close: Option<(bool, Rect)>,
    scope: Option<(ScopeButton, Rect)>,
    expand: Option<(ExpandButton, Rect)>,
}

impl BarParts {
    /// Where `header`'s parts fall in `bar`. Tabs drawn whole
    /// (`tab_style`) sit between dividers; otherwise only the buttons
    /// keep theirs.
    fn new<T: Copy>(bar: Rect, header: &PanelHeader<'_, T>, tab_style: TabStyle) -> Self {
        let framed = bar.height >= FRAMED_HEIGHT;
        let middle = if framed { bar.y + 1 } else { bar.y };
        let last = bar.width - 1;
        let close = header.close.zip(close_cell(bar));
        let scope = header.scope.and_then(|button| Some((button, button.cell?)));
        let expand = header
            .expand
            .and_then(|button| Some((button, button.cell?)));
        let tabs = &header.tabs;
        let icon_tab = tabs.icon_tab.and_then(|icon| icon.cell);
        let leads = tabs.lead_icons.iter().filter_map(|icon| icon.cell);
        // A tabbed bar's buttons each sit after a divider of their own, and
        // its tabs stop at the first of those.
        let button_dividers: Vec<u16> = if tabs.layout.cells.is_empty() {
            Vec::new()
        } else {
            leads
                .chain(
                    [
                        icon_tab,
                        scope.map(|(_, cell)| cell),
                        expand.map(|(_, cell)| cell),
                    ]
                    .into_iter()
                    .flatten(),
                )
                .map(|cell| cell.x.saturating_sub(bar.x).saturating_sub(1))
                .filter(|&column| column > 0 && column < last)
                .collect()
        };
        let limit = button_dividers.iter().copied().min().unwrap_or(last);
        let dividers: Vec<u16> = tabs
            .layout
            .cells
            .iter()
            .map(|cell| cell.start + cell.width)
            .filter(|&column| column < limit && tab_style.is_full())
            .chain(button_dividers.iter().copied())
            .collect();
        Self {
            bar,
            framed,
            middle,
            last,
            limit,
            dividers,
            close,
            scope,
            expand,
        }
    }
}

/// The frame's top and bottom edges, when framed, and its sides and
/// dividers on the labels' row. With the panels' borders off, `outlined`
/// false, only the dividers between the tabs and buttons stay.
fn draw_frame(buf: &mut Buffer, parts: &BarParts, (frame_style, outlined): (Style, bool)) {
    let BarParts {
        bar,
        last,
        ref dividers,
        ..
    } = *parts;
    if !outlined {
        for &column in dividers {
            buf.set_string(bar.x + column, parts.middle, "│", frame_style);
        }
        return;
    }
    if parts.framed {
        let edge = |left: &str, join: &str, right: &str| -> String {
            (0..bar.width)
                .map(|column| match column {
                    0 => left,
                    c if c == last => right,
                    c if dividers.contains(&c) => join,
                    _ => "─",
                })
                .collect()
        };
        buf.set_string(bar.x, bar.y, edge("┌", "┬", "┐"), frame_style);
        buf.set_string(bar.x, bar.y + 2, edge("└", "┴", "┘"), frame_style);
    }
    for column in [0, last].into_iter().chain(dividers.iter().copied()) {
        buf.set_string(bar.x + column, parts.middle, "│", frame_style);
    }
}

/// The scope button: a [`Button`] at rest or under the pointer while
/// off, lit like a shown tab while on.
fn draw_scope_button(buf: &mut Buffer, parts: &BarParts, theme: &Theme) {
    if let Some((scope, cell)) = parts.scope {
        let button = scope.button();
        let style = if scope.on {
            tab_style(true, scope.hovered, theme)
        } else {
            button.style(theme)
        };
        draw_button(buf, cell, &button, style);
        if scope.on {
            let start = cell.x.saturating_sub(parts.bar.x);
            outline_cell(buf, parts.bar, (start, cell.width), theme.colors.success);
        }
    }
}

/// The info cell, less the columns of the buttons beside it: it ends on
/// the first button's leading blank, so one blank is left before the
/// button's icon.
fn draw_info_cell<T>(
    buf: &mut Buffer,
    parts: &BarParts,
    header: &PanelHeader<'_, T>,
    theme: &Theme,
) {
    if let Some((start, width)) = header.tabs.layout.info {
        let buttons: u16 = [
            parts.close.map(|(_, cell)| cell),
            parts.expand.map(|(_, cell)| cell),
        ]
        .into_iter()
        .flatten()
        .map(|cell| cell.width)
        .sum();
        let width = width
            .min(parts.last - start)
            .saturating_sub(buttons.saturating_sub(1));
        let area = Rect::new(parts.bar.x + start, parts.middle, width, 1);
        draw_info(buf, area, header, theme);
    }
}

/// The close and expand buttons, each a [`Button`] filling its cell.
fn draw_buttons(buf: &mut Buffer, parts: &BarParts, theme: &Theme) {
    if let Some((hovered, cell)) = parts.close {
        let button = close_button(hovered);
        draw_button(buf, cell, &button, button.style(theme));
    }
    if let Some((expand, cell)) = parts.expand {
        let button = expand.button();
        draw_button(buf, cell, &button, button.style(theme));
    }
}

/// `button` in `cell`, in `style`: its text, padding and all, in a cell
/// as wide as it; just its content in a tight cell of a narrow bar
/// ([`super::bar_end`]).
fn draw_button(buf: &mut Buffer, cell: Rect, button: &Button, style: Style) {
    let text = if usize::from(cell.width) >= button.width() {
        button.text(HOSTED_ICONS)
    } else {
        button.content_text(HOSTED_ICONS)
    };
    draw_centered(buf, cell, &text, style);
}

/// The frame of a bar the front end draws: its top and sides around empty
/// rows, open at the bottom for the body's top border to close.
fn draw_hosted_frame(buf: &mut Buffer, bar: Rect, style: Style) {
    let inner = usize::from(bar.width.saturating_sub(2));
    let mut rows = bar.rows();
    if bar.height > 1 {
        if let Some(top) = rows.next() {
            buf.set_string(top.x, top.y, format!("┌{}┐", "─".repeat(inner)), style);
        }
    }
    for row in rows {
        buf.set_string(row.x, row.y, format!("│{}│", " ".repeat(inner)), style);
    }
}

/// `text` centered in the one-row `area`, which is filled with `style`.
pub(in crate::renderer) fn draw_centered(buf: &mut Buffer, area: Rect, text: &str, style: Style) {
    buf.set_style(area, style);
    let text = truncate_record_info(text, usize::from(area.width));
    let width = u16::try_from(display_width(&text)).unwrap_or(u16::MAX);
    let x = area.x + area.width.saturating_sub(width) / 2;
    buf.set_string(x, area.y, text, style);
}

/// The info cell: the title on the left and the info on the right when
/// there is a title, otherwise the info centered, or on the right beside
/// tabs. The info shortens, then drops, before the title is cut.
fn draw_info<T>(buf: &mut Buffer, area: Rect, header: &PanelHeader<'_, T>, theme: &Theme) {
    let colors = &theme.colors;
    let room = usize::from(area.width);
    let Some(title) = header.title else {
        if let Some(info) = &header.info {
            let style = Style::default().fg(info.color);
            if header.tabs.layout.cells.is_empty() {
                let text = [&info.text, &info.short]
                    .into_iter()
                    .find(|text| display_width(text) + 2 <= room)
                    .unwrap_or(&info.short);
                draw_centered(buf, area, text, style);
            } else if let Some(text) = [&info.text, &info.short]
                .into_iter()
                .find(|text| display_width(text) + 2 <= room)
            {
                // Where an untabbed bar has it, a space in from the border.
                let width = u16::try_from(display_width(text) + 1).unwrap_or(u16::MAX);
                buf.set_string(area.x + area.width - width, area.y, text, style);
            }
        }
        return;
    };
    let title = truncate_record_info(&title.shown(), room.saturating_sub(2));
    let title_style = Style::default().fg(colors.text);
    buf.set_string(area.x + 1, area.y, &title, title_style);
    let left = display_width(&title) + 1;
    let Some(info) = &header.info else {
        return;
    };
    let fits = |text: &str| left + 1 + display_width(text) < room;
    let Some(text) = [&info.text, &info.short]
        .into_iter()
        .find(|text| fits(text))
    else {
        return;
    };
    let width = u16::try_from(display_width(text) + 1).unwrap_or(u16::MAX);
    buf.set_string(
        area.x + area.width - width,
        area.y,
        text,
        Style::default().fg(info.color),
    );
}
