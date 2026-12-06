//! A box in cells through zui: its cells covered, its outline and the
//! lines inside it, as one display list painted by the cell painter. The
//! widgets that drew a bordered ratatui `Block` round a paragraph draw
//! one of these.

use super::border::Stroke;
use super::{cells, lines, TermColors};
use crate::themes::BorderStyle;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use ratatui::style::Color as TermColor;
use ratatui::text::Line;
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
