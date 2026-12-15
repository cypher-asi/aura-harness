//! The line bridge: ratatui [`Line`]s drawn through zui.
//!
//! The terminal's rows are built as styled lines by the app's row
//! builders (lists, documents, the chat). Their spans' looks are their
//! data's, so each line becomes a zui line of [`Run`]s
//! ([`zui::paint::Item::Runs`]) and the cell painter writes them
//! ([`super::cells`]). A list's rows are laid out in cells already, one a
//! row, so the bridge places each line on its row itself rather than
//! laying a tree out every frame: lists draw every row on every frame.
//!
//! What a span leaves unset stays as the cell has it, as ratatui leaves
//! it, and every colour paints back as the terminal colour it was
//! ([`TermColors::color`]), so the cells come out as they always did.

use super::cells;
use super::TermColors;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect as Area};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use zui::component::{Marks, Run};
use zui::paint::{DisplayList, Item};
use zui::style::{TextAlign, TextStyle};
use zui::{Color, Rect};

/// The runs of `line`, each span's look over the line's.
pub fn runs(line: &Line<'_>, colors: &mut TermColors) -> Vec<Run> {
    line.spans
        .iter()
        .map(|span| {
            let style = line.style.patch(span.style);
            Run {
                text: span.content.to_string(),
                color: style.fg.map(|fg| colors.color(fg)),
                backdrop: style.bg.map(|bg| colors.color(bg)),
                marks: marks(style.add_modifier),
                decoration: style.underline_color.map(|line| colors.color(line)),
            }
        })
        .collect()
}

/// The marks of a terminal's modifiers.
#[must_use]
pub fn marks(modifier: Modifier) -> Marks {
    Marks {
        bold: modifier.contains(Modifier::BOLD),
        italic: modifier.contains(Modifier::ITALIC),
        underline: modifier.contains(Modifier::UNDERLINED),
        dim: modifier.contains(Modifier::DIM),
        reversed: modifier.contains(Modifier::REVERSED),
        crossed_out: modifier.contains(Modifier::CROSSED_OUT),
    }
}

/// How a line sits across its row.
const fn align(line: &Line<'_>) -> TextAlign {
    match line.alignment {
        Some(Alignment::Center) => TextAlign::Center,
        Some(Alignment::Right) => TextAlign::End,
        None | Some(Alignment::Left) => TextAlign::Start,
    }
}

/// `lines`, one a row from the top of a box `width` cells wide, as a
/// display list.
pub fn list(lines: &[Line<'_>], width: u16, colors: &mut TermColors) -> DisplayList {
    let mut list = DisplayList::default();
    for (row, line) in (0..u16::MAX).zip(lines) {
        list.items.push(Item::Runs {
            rect: Rect::new(0.0, f32::from(row), f32::from(width), 1.0),
            runs: runs(line, colors),
            style: TextStyle::default(),
            align: align(line),
            color: Color::default(),
        });
    }
    list
}

/// Draw `lines` into `area` of `buf`, one a row from its top, cut to its
/// width, as a paragraph with no wrapping draws them.
pub fn draw(buf: &mut Buffer, area: Area, lines: &[Line<'_>]) {
    let mut colors = TermColors::default();
    let shown = lines.get(..usize::from(area.height)).unwrap_or(lines);
    let list = list(shown, area.width, &mut colors);
    cells::paint_in(&list, buf, area, &colors);
}

/// [`draw`] over `area` given `style` first, as a styled paragraph is:
/// its background on every cell, its colour on every row. The ground
/// covers what was there, as a box does.
pub fn draw_styled(buf: &mut Buffer, area: Area, lines: &[Line<'_>], style: Style) {
    let mut colors = TermColors::default();
    let mut ground = DisplayList::default();
    let whole = Rect::new(0.0, 0.0, f32::from(area.width), f32::from(area.height));
    if let Some(bg) = style.bg {
        ground.items.push(Item::Rect {
            rect: whole,
            fill: Some(colors.color(bg)),
            border: None,
            radius: 0.0,
            shadow: None,
        });
    }
    if let Some(fg) = style.fg {
        let color = colors.color(fg);
        for row in 0..area.height {
            ground.items.push(Item::Text {
                rect: Rect::new(0.0, f32::from(row), whole.w, 1.0),
                text: String::new(),
                style: TextStyle::default(),
                align: TextAlign::Start,
                color,
            });
        }
    }
    cells::paint_in(&ground, buf, area, &colors);
    draw(buf, area, lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color as TermColor;
    use ratatui::text::Span;
    use ratatui::widgets::{Paragraph, Widget};

    /// Every cell of `buf`: its symbol and look.
    fn cells_of(buf: &Buffer) -> Vec<(String, Style)> {
        buf.content
            .iter()
            .map(|cell| (cell.symbol().to_string(), cell.style()))
            .collect()
    }

    fn sample() -> Vec<Line<'static>> {
        vec![
            Line::from(vec![
                Span::raw("ab "),
                Span::styled("cd", Style::default().fg(TermColor::Gray)),
                Span::styled(
                    "ef",
                    Style::default()
                        .fg(TermColor::Rgb(0xcc, 0xcc, 0xcc))
                        .bg(TermColor::Indexed(7))
                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
                ),
            ])
            .style(Style::default().fg(TermColor::Reset)),
            Line::from("centred").alignment(Alignment::Center),
            Line::from("right").alignment(Alignment::Right),
            Line::from("much too long for the row it is on"),
        ]
    }

    #[test]
    fn lines_draw_as_a_paragraph_draws_them() {
        let area = Area::new(1, 1, 10, 3);
        let mut want = Buffer::empty(Area::new(0, 0, 12, 5));
        let mut got = want.clone();
        Paragraph::new(sample()).render(area, &mut want);
        draw(&mut got, area, &sample());
        assert_eq!(cells_of(&got), cells_of(&want));
    }

    #[test]
    fn a_styled_paragraphs_ground_goes_under_its_lines() {
        let area = Area::new(0, 0, 9, 2);
        let style = Style::default().bg(TermColor::Blue).fg(TermColor::Gray);
        let mut want = Buffer::empty(area);
        let mut got = want.clone();
        Paragraph::new(sample())
            .style(style)
            .render(area, &mut want);
        draw_styled(&mut got, area, &sample(), style);
        assert_eq!(cells_of(&got), cells_of(&want));
    }
}
