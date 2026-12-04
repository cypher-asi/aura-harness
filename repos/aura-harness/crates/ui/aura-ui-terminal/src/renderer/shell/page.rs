//! A page of Profile or Settings: its rows, a label and a value each,
//! drawn from the top of the main panel's body, scrolled so the picked
//! row shows.
//!
//! ```text
//!     WHEN A LONG TURN ENDS                 a heading
//!     Terminal bell         on              a setting
//!    ▓Sign out▓                             a command, a Small button
//! ```
//!
//! - A heading is the design system's [`ListHeading`]: one row, in
//!   capitals in the heading gray, its label at `NAME_COLUMN`, with no
//!   blank row above or below it.
//! - Labels start at `NAME_COLUMN` too, under the headings' labels, as
//!   item names do. A fact's label is muted and its value in the text
//!   gray; a setting's label is in the list's first tier and its value
//!   takes its tone (the accent for a setting that is on).
//! - A command (sign in or out, the account's details) is a Small
//!   [`Button`] reading its label, its text still at `NAME_COLUMN`; the
//!   pointer lights the button alone, and only the button takes a click.
//! - The picked control is filled border to border with `selection`, in
//!   `on_selection`; a hovered setting with `surface_hover`.

use crate::app::follow_selection;
use crate::app::shell::{PageRow, RowKind};
use crate::components::{Button, ButtonContent, ListHeading, Value};
use crate::design::{ButtonSize, NAME_COLUMN};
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

/// Where a row's text goes across the body.
struct Columns {
    /// Where labels start: the body's `NAME_COLUMN`
    text_x: u16,
    /// Columns from `text_x` to the right padding
    text_width: usize,
    /// Columns of the label column
    label_width: usize,
}

impl Columns {
    fn of(body: Rect, rows: &[PageRow]) -> Self {
        let lead = u16::try_from(NAME_COLUMN)
            .unwrap_or(u16::MAX)
            .min(body.width);
        let text_width = usize::from(body.width.saturating_sub(lead + PAD_SIDE));
        Self {
            text_x: body.x + lead,
            text_width,
            label_width: label_width(rows, text_width),
        }
    }

    /// Where values start.
    fn value_x(&self) -> u16 {
        self.text_x + u16::try_from(self.label_width).unwrap_or(0)
    }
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

/// Whether `row` is a command, drawn as a button.
fn is_command(row: &PageRow) -> bool {
    row.action().is_some_and(|action| action.is_command())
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
    let hovered = look.hovered == Some(index) && !is_command(row);
    let fill = hovered.then_some(colors.surface_hover);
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

/// Draw `row`, a heading, across `area`.
fn draw_heading(buffer: &mut Buffer, area: Rect, row: &PageRow, theme: &Theme) {
    let line = ListHeading::plain(row.label.as_str()).title(usize::from(area.width), theme);
    buffer.set_line(area.x, area.y, &line, area.width);
}

/// Draw `row`, a command, as a Small button whose text starts at the
/// label column; returns the button's columns, where it takes a click.
fn draw_command(
    buffer: &mut Buffer,
    (area, index): (Rect, usize),
    row: &PageRow,
    columns: &Columns,
    look: &Look<'_>,
) -> Rect {
    let button = Button::new(ButtonContent::Label(row.label.clone()), ButtonSize::Small)
        .with_hover(look.hovered == Some(index));
    let pad = u16::try_from(ButtonSize::Small.padding()).unwrap_or(0);
    let x = columns.text_x.saturating_sub(pad).max(area.x);
    let room = area.right().saturating_sub(x);
    let width = u16::try_from(button.width()).unwrap_or(u16::MAX).min(room);
    let spot = Rect::new(x, area.y, width, 1);
    if look.picked == Some(index) {
        draw_row(buffer, area, row, columns, row_styles(row, index, look));
    } else {
        let style = button.style(look.theme);
        buffer.set_stringn(x, area.y, button.text(false), usize::from(width), style);
        let (_, value, _) = row_styles(row, index, look);
        let room = columns.text_width.saturating_sub(columns.label_width);
        buffer.set_stringn(columns.value_x(), area.y, &row.value, room, value);
    }
    spot
}

/// Draw `row`'s label and value across `area` in `styles`.
fn draw_row(
    buffer: &mut Buffer,
    area: Rect,
    row: &PageRow,
    columns: &Columns,
    (label, value, fill): (Style, Style, Option<Color>),
) {
    if let Some(bg) = fill {
        buffer.set_style(area, Style::default().bg(bg));
    }
    let label_room = columns.label_width.min(columns.text_width);
    buffer.set_stringn(columns.text_x, area.y, &row.label, label_room, label);
    let room = columns.text_width.saturating_sub(columns.label_width);
    buffer.set_stringn(columns.value_x(), area.y, &row.value, room, value);
}

/// Draw `rows` into `body`; returns where each control takes a click.
pub(super) fn render(
    buffer: &mut Buffer,
    body: Rect,
    rows: &[PageRow],
    look: &Look<'_>,
) -> Vec<(Rect, usize)> {
    let top = body.y.saturating_add(1);
    let visible = usize::from(body.bottom().saturating_sub(top));
    let picked = look.picked.unwrap_or(0);
    let scroll = follow_selection(0, picked, visible, rows.len());
    let columns = Columns::of(body, rows);
    let mut spots = Vec::new();
    for (offset, (index, row)) in rows
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible)
        .enumerate()
    {
        let y = top + u16::try_from(offset).unwrap_or(u16::MAX);
        let area = Rect::new(body.x, y, body.width, 1);
        if row.kind == RowKind::Heading {
            draw_heading(buffer, area, row, look.theme);
        } else if is_command(row) {
            let spot = draw_command(buffer, (area, index), row, &columns, look);
            spots.push((spot, index));
        } else {
            draw_row(buffer, area, row, &columns, row_styles(row, index, look));
            if row.action().is_some() {
                spots.push((area, index));
            }
        }
    }
    spots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::shell::RowAction;

    /// The text of `buffer`'s row `y`.
    fn row_text(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    fn draw(rows: &[PageRow], look: &Look<'_>) -> (Buffer, Vec<(Rect, usize)>) {
        let body = Rect::new(0, 0, 40, 10);
        let mut buffer = Buffer::empty(body);
        let spots = render(&mut buffer, body, rows, look);
        (buffer, spots)
    }

    #[test]
    fn headings_are_list_headings_with_no_blank_row_and_line_up_with_labels() {
        let theme = Theme::cyber();
        let rows = [
            PageRow::heading("Theme"),
            PageRow::control("Mode", "night", RowAction::Night),
            PageRow::heading("Main panel"),
            PageRow::info("Border lines", "on"),
        ];
        let look = Look {
            picked: None,
            hovered: None,
            theme: &theme,
        };
        let (buffer, _) = draw(&rows, &look);
        let start = u16::try_from(NAME_COLUMN).unwrap();
        // One row each, the first under the body's top blank row.
        let shown: Vec<String> = (1..5).map(|y| row_text(&buffer, y)).collect();
        assert!(shown[0].starts_with("    THEME"), "{shown:?}");
        assert!(shown[1].starts_with("    Mode"), "{shown:?}");
        assert!(shown[2].starts_with("    MAIN PANEL"), "{shown:?}");
        assert!(shown[3].starts_with("    Border lines"), "{shown:?}");
        let heading = &buffer[(start, 1)];
        assert_eq!(heading.fg, theme.colors.list_secondary);
        assert_eq!(heading.symbol(), "T");
    }

    #[test]
    fn a_command_is_a_small_button_lit_alone_and_clicked_alone() {
        let theme = Theme::cyber();
        let rows = [
            PageRow::heading("Actions"),
            PageRow::control("Sign out", "", RowAction::SignOut),
            PageRow::control("Bell", "on", RowAction::Bell),
        ];
        let start = u16::try_from(NAME_COLUMN).unwrap();
        let look = Look {
            picked: None,
            hovered: Some(1),
            theme: &theme,
        };
        let (buffer, spots) = draw(&rows, &look);
        let button = Button::new(ButtonContent::Label("Sign out".into()), ButtonSize::Small);
        let width = u16::try_from(button.width()).unwrap();
        // The button's padding sits left of the label column, so its
        // text starts where every label does.
        let spot = Rect::new(start - 1, 2, width, 1);
        assert_eq!(spots[0], (spot, 1));
        assert!(row_text(&buffer, 2).starts_with("    Sign out "));
        let lit = crate::design::button_hover(&theme).bg.unwrap();
        for x in 0..buffer.area.width {
            let lit_here = buffer[(x, 2)].bg == lit;
            assert_eq!(lit_here, spot.left() <= x && x < spot.right(), "column {x}");
        }
        // A setting still takes the whole row.
        assert_eq!(spots[1], (Rect::new(0, 3, 40, 1), 2));

        // At rest the button is the muted gray on no fill.
        let rest = Look {
            hovered: None,
            ..look
        };
        let (buffer, _) = draw(&rows, &rest);
        assert_eq!(buffer[(start, 2)].fg, theme.colors.muted);
        assert_eq!(buffer[(start, 2)].bg, Color::Reset);
    }

    #[test]
    fn a_picked_command_fills_its_row_like_every_picked_row() {
        let theme = Theme::cyber();
        let rows = [PageRow::control(
            "Sign in",
            "email and password",
            RowAction::SignIn,
        )];
        let look = Look {
            picked: Some(0),
            hovered: None,
            theme: &theme,
        };
        let (buffer, _) = draw(&rows, &look);
        for x in 0..buffer.area.width {
            assert_eq!(buffer[(x, 1)].bg, theme.colors.selection, "column {x}");
        }
        assert!(row_text(&buffer, 1).starts_with("    Sign in"));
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
