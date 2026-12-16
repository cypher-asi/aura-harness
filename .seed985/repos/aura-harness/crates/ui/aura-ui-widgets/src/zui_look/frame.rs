//! A box in cells through zui: its cells covered, its outline and the
//! lines inside it, as one display list painted by the cell painter. The
//! widgets that drew a bordered ratatui `Block` round a paragraph draw
//! one of these.

use super::border::Stroke;
use super::{cells, lines, TermColors};
use crate::themes::BorderStyle;
use ratatui::buffer::Buffer;
use ratatui::layout::{Alignment, Rect as Area};
use ratatui::style::Color as TermColor;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;
use zui::paint::{DisplayList, Item};
use zui::style::{Border, Sides};
use zui::Rect;

/// A box's outline in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outline {
    pub color: TermColor,
    pub stroke: Stroke,
}

impl Outline {
    /// The outline a theme's border style draws, in `color`. A double
    /// line is drawn as a light one: zui's borders are one line.
    #[must_use]
    pub const fn of(style: BorderStyle, color: TermColor) -> Self {
        let stroke = match style {
            BorderStyle::Heavy => Stroke::Heavy,
            BorderStyle::Rounded => Stroke::Rounded,
            BorderStyle::Plain | BorderStyle::Ascii | BorderStyle::Double => Stroke::Light,
        };
        Self { color, stroke }
    }

    /// A light outline in `color`.
    #[must_use]
    pub const fn light(color: TermColor) -> Self {
        Self {
            color,
            stroke: Stroke::Light,
        }
    }
}

/// A box over `area`: what it covers and its outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoxLook {
    /// Its outline; `None` keeps the border's cells blank
    pub outline: Option<Outline>,
    /// Whether it covers what was in its cells, as a cleared area is
    pub covers: bool,
}

/// Inside the border round `area`.
#[must_use]
pub const fn inner(area: Area) -> Area {
    Area {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    }
}

/// Cover `area` with the terminal's own ground, as a cleared area is: a
/// box with no outline, over what was there.
pub fn clear(buf: &mut Buffer, area: Area) {
    let look = BoxLook {
        outline: None,
        covers: true,
    };
    draw_box(buf, area, look, &[]);
}

/// Draw the box `look` over `area` with `shown` inside its border, one a
/// row from the top; return where they went.
pub fn draw_box(buf: &mut Buffer, area: Area, look: BoxLook, shown: &[Line<'_>]) -> Area {
    let mut colors = TermColors::default();
    let whole = Rect::new(0.0, 0.0, f32::from(area.width), f32::from(area.height));
    let fill = look.covers.then(|| colors.color(TermColor::Reset));
    let border = look.outline.map(|outline| Border {
        width: if outline.stroke == Stroke::Heavy {
            2.0
        } else {
            1.0
        },
        color: colors.color(outline.color),
        sides: Sides::ALL,
    });
    let radius = match look.outline {
        Some(Outline {
            stroke: Stroke::Rounded,
            ..
        }) => 1.0,
        _ => 0.0,
    };
    let mut list = DisplayList::default();
    if fill.is_some() || border.is_some() {
        list.items.push(Item::Rect {
            rect: whole,
            fill,
            border,
            radius,
            shadow: None,
        });
    }
    cells::paint_in(&list, buf, area, &colors);
    let inside = inner(area);
    lines::draw(buf, inside, shown);
    inside
}

/// Words on a box's border, placed as a terminal's bordered block places
/// its titles: one from the left end of the top border, and one at the
/// right end of the top border and of the bottom one, each inside the
/// corners.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Titles<'a> {
    /// From the left end of the top border, such as a dialog's title
    pub top: Option<Line<'a>>,
    /// At the right end of the top border, such as a dialog's meta
    pub top_end: Option<Line<'a>>,
    /// At the right end of the bottom border, such as a menu's key hint
    pub bottom_end: Option<Line<'a>>,
}

/// [`draw_box`] with `titles` on its border, over the outline. A title
/// at the left end too wide for the border is cut at its end, one at the
/// right end at its start.
pub fn draw_titled(
    buf: &mut Buffer,
    area: Area,
    (look, titles): (BoxLook, &Titles<'_>),
    shown: &[Line<'_>],
) -> Area {
    let inside = draw_box(buf, area, look, shown);
    if area.height == 0 {
        return inside;
    }
    let across = |y| Area::new(area.x.saturating_add(1), y, area.width.saturating_sub(2), 1);
    let top = across(area.y);
    if let Some(title) = &titles.top {
        put_start(buf, top, title);
    }
    if let Some(title) = &titles.top_end {
        put_end(buf, top, title);
    }
    if let Some(title) = &titles.bottom_end {
        put_end(buf, across(area.bottom() - 1), title);
    }
    inside
}

/// `title` from the left of the row `room`.
fn put_start(buf: &mut Buffer, room: Area, title: &Line<'_>) {
    let width = u16::try_from(title.width()).unwrap_or(u16::MAX);
    let at = Area {
        width: width.min(room.width),
        ..room
    };
    let title = title.clone().alignment(Alignment::Left);
    lines::draw(buf, at, std::slice::from_ref(&title));
}

/// `title` ending at the right of the row `room`, its start cut while it
/// is wider.
fn put_end(buf: &mut Buffer, room: Area, title: &Line<'_>) {
    let width = title.width();
    let room_width = usize::from(room.width);
    let shown = if width > room_width {
        skip_columns(title, width - room_width)
    } else {
        title.clone()
    };
    let shown_width = u16::try_from(shown.width()).unwrap_or(u16::MAX);
    let at = Area {
        x: room.right().saturating_sub(shown_width).max(room.x),
        width: shown_width.min(room.width),
        ..room
    };
    let shown = shown.alignment(Alignment::Left);
    lines::draw(buf, at, std::slice::from_ref(&shown));
}

/// `line` with its first `skip` columns left out.
fn skip_columns<'a>(line: &Line<'a>, mut skip: usize) -> Line<'a> {
    let mut spans = Vec::with_capacity(line.spans.len());
    for span in &line.spans {
        let kept: String = span
            .content
            .chars()
            .filter(|ch| {
                if skip == 0 {
                    return true;
                }
                skip = skip.saturating_sub(ch.width().unwrap_or(0));
                false
            })
            .collect();
        if !kept.is_empty() {
            spans.push(Span::styled(kept, span.style));
        }
    }
    Line::from(spans).style(line.style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;
    use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Widget};

    #[test]
    fn a_box_draws_as_a_bordered_paragraph_does() {
        let area = Area::new(1, 0, 8, 3);
        for (style, kind) in [
            (BorderStyle::Plain, BorderType::Plain),
            (BorderStyle::Rounded, BorderType::Rounded),
            (BorderStyle::Heavy, BorderType::Thick),
        ] {
            let mut want = Buffer::empty(Area::new(0, 0, 10, 3));
            let mut got = want.clone();
            let block = Block::bordered()
                .border_type(kind)
                .border_style(TermColor::Gray);
            Clear.render(area, &mut want);
            Paragraph::new("hello").block(block).render(area, &mut want);
            let look = BoxLook {
                outline: Some(Outline::of(style, TermColor::Gray)),
                covers: true,
            };
            draw_box(&mut got, area, look, &[Line::from("hello")]);
            assert_eq!(got, want, "{style:?}");
        }
    }

    /// What a bordered block with `titles` draws over `area` of a
    /// buffer `width` wide, and what [`draw_titled`] does.
    fn both(area: Area, width: u16, titles: &Titles<'static>) -> (Buffer, Buffer) {
        let mut want = Buffer::empty(Area::new(0, 0, width, area.bottom()));
        let mut got = want.clone();
        let gray = TermColor::Gray;
        let mut block = Block::bordered().border_style(gray);
        if let Some(top) = &titles.top {
            block = block.title(top.clone());
        }
        if let Some(end) = &titles.top_end {
            block = block.title(end.clone().right_aligned());
        }
        if let Some(end) = &titles.bottom_end {
            block = block.title_bottom(end.clone().right_aligned());
        }
        Clear.render(area, &mut want);
        Paragraph::new("hello").block(block).render(area, &mut want);
        let look = BoxLook {
            outline: Some(Outline::light(gray)),
            covers: true,
        };
        draw_titled(&mut got, area, (look, titles), &[Line::from("hello")]);
        (got, want)
    }

    fn styled(text: &str, color: TermColor) -> Line<'static> {
        Line::from(Span::styled(text.to_string(), Style::default().fg(color)))
    }

    #[test]
    fn titles_sit_on_the_border_as_a_blocks_do() {
        let titles = Titles {
            top: Some(styled(" TITLE ", TermColor::White)),
            top_end: Some(Line::from(vec![
                Span::styled(" 1 of 3 ", Style::default().fg(TermColor::DarkGray)),
                Span::styled("─────", Style::default().fg(TermColor::Gray)),
            ])),
            bottom_end: Some(styled(" Esc close ", TermColor::DarkGray)),
        };
        let (got, want) = both(Area::new(1, 1, 30, 4), 32, &titles);
        assert_eq!(got, want);
    }

    #[test]
    fn titles_too_wide_are_cut_as_a_blocks_are() {
        let titles = Titles {
            top: Some(styled(" A TITLE MUCH TOO LONG ", TermColor::White)),
            top_end: None,
            bottom_end: Some(styled(" a hint much too long ", TermColor::DarkGray)),
        };
        let (got, want) = both(Area::new(0, 0, 12, 3), 12, &titles);
        assert_eq!(got, want);
    }
}
