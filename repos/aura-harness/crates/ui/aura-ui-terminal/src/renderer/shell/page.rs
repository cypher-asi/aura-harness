//! A page of Profile or Settings: its rows, a label and a value each,
//! drawn from the top of the main panel's body, scrolled so the picked
//! row shows.
//!
//! - A heading is in muted capitals, with a blank row above it unless it
//!   is the page's first.
//! - A fact's label is muted and its value in the text gray.
//! - A control's label is in the list's first tier; its value takes its
//!   tone (the accent for a setting that is on).
//! - The picked control is filled with `selection`, in `on_selection`; a
//!   hovered one with `surface_hover`.

use crate::app::follow_selection;
use crate::app::shell::{PageRow, RowKind};
use crate::components::Value;
use crate::renderer::chrome::PAD_SIDE;
use crate::renderer::text::display_width;
use crate::Theme;
use ratatui::{buffer::Buffer, layout::Rect, style::Color, style::Style};

/// Narrowest label column.
const MIN_LABEL: usize = 12;

/// How the page is drawn: the picked row, the hovered one, the theme.
pub(super) struct Look<'t> {
    pub(super) picked: Option<usize>,
    pub(super) hovered: Option<usize>,
    pub(super) theme: &'t Theme,
}

/// The page's lines: a row's index, or `None` for the blank before a
/// heading.
fn lines(rows: &[PageRow]) -> Vec<Option<usize>> {
    let mut out = Vec::with_capacity(rows.len() + 4);
    for (index, row) in rows.iter().enumerate() {
        if row.kind == RowKind::Heading && index > 0 {
            out.push(None);
        }
        out.push(Some(index));
    }
    out
}

/// The label column's width for `rows` in a page `width` columns wide.
fn label_width(rows: &[PageRow], width: usize) -> usize {
    let widest = rows
        .iter()
        .filter(|row| row.kind != RowKind::Heading)
        .map(|row| display_width(&row.label))
        .max()
        .unwrap_or(0);
    (widest + 2).max(MIN_LABEL).min(width / 2)
}

/// The color of a value drawn in `tone`.
const fn tone_color(tone: Value, theme: &Theme) -> Color {
    match tone {
        Value::Plain => theme.colors.text,
        Value::Quiet => theme.colors.muted,
        Value::Flag => theme.colors.success,
        Value::Error => theme.colors.error,
    }
}

/// The label's and the value's styles for `row`, and the row's fill.
fn row_styles(row: &PageRow, index: usize, look: &Look<'_>) -> (Style, Style, Option<Color>) {
    let colors = &look.theme.colors;
    if look.picked == Some(index) && row.action().is_some() {
        let on = Style::default()
            .fg(colors.on_selection)
            .bg(colors.selection);
        return (on, on, Some(colors.selection));
    }
    let fill = (look.hovered == Some(index)).then_some(colors.surface_hover);
    let with_fill = |style: Style| fill.map_or(style, |bg| style.bg(bg));
    let label = match row.kind {
        RowKind::Heading | RowKind::Info => colors.muted,
        RowKind::Control(_) => colors.list_primary,
    };
    let value = Style::default().fg(tone_color(row.tone, look.theme));
    (
        with_fill(Style::default().fg(label)),
        with_fill(value),
        fill,
    )
}

/// Draw `rows` into `body`; returns where each control went.
pub(super) fn render(
    buffer: &mut Buffer,
    body: Rect,
    rows: &[PageRow],
    look: &Look<'_>,
) -> Vec<(Rect, usize)> {
    let top = body.y.saturating_add(1);
    let visible = usize::from(body.bottom().saturating_sub(top));
    let lines = lines(rows);
    let picked_line = look
        .picked
        .and_then(|row| lines.iter().position(|&line| line == Some(row)))
        .unwrap_or(0);
    let scroll = follow_selection(0, picked_line, visible, lines.len());
    let text_x = body.x + PAD_SIDE.min(body.width);
    let text_width = usize::from(body.width.saturating_sub(2 * PAD_SIDE));
    let label_w = label_width(rows, text_width);
    let mut spots = Vec::new();
    for (offset, line) in lines.iter().skip(scroll).take(visible).enumerate() {
        let Some(index) = *line else { continue };
        let y = top + u16::try_from(offset).unwrap_or(u16::MAX);
        let row = &rows[index];
        let area = Rect::new(body.x, y, body.width, 1);
        let (label, value, fill) = row_styles(row, index, look);
        if let Some(bg) = fill {
            buffer.set_style(area, Style::default().bg(bg));
        }
        buffer.set_stringn(text_x, y, &row.label, label_w.min(text_width), label);
        let value_x = text_x + u16::try_from(label_w).unwrap_or(0);
        let room = text_width.saturating_sub(label_w);
        buffer.set_stringn(value_x, y, &row.value, room, value);
        if row.action().is_some() {
            spots.push((area, index));
        }
    }
    spots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::RowAction;

    #[test]
    fn a_heading_after_the_first_gets_a_blank_line_above_it() {
        let rows = [
            PageRow::heading("Theme"),
            PageRow::control("Mode", "night", RowAction::Night),
            PageRow::heading("Main panel"),
            PageRow::info("Border lines", "on"),
        ];
        assert_eq!(lines(&rows), [Some(0), Some(1), None, Some(2), Some(3)]);
    }

    #[test]
    fn the_picked_row_scrolls_into_view_and_is_filled() {
        let theme = Theme::cyber();
        let rows: Vec<PageRow> = (0..20)
            .map(|n| PageRow::control(&format!("row {n}"), "x", RowAction::Bell))
            .collect();
        let body = Rect::new(0, 0, 30, 6);
        let mut buffer = Buffer::empty(body);
        let look = Look {
            picked: Some(15),
            hovered: None,
            theme: &theme,
        };
        let spots = render(&mut buffer, body, &rows, &look);
        assert_eq!(spots.last().map(|&(_, index)| index), Some(15));
        let (area, _) = spots[spots.len() - 1];
        let cell = &buffer[(area.x, area.y)];
        assert_eq!(cell.bg, theme.colors.selection);
    }
}
