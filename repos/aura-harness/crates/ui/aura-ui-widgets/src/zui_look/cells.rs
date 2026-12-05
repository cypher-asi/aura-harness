//! The cell painter: a zui display list drawn into a ratatui buffer, one
//! unit a cell. Boxes fill their cells' background, text and icons write
//! their cells; clips cut what follows; a layer moves what it holds by
//! its offset, rounded to cells, and hides it once faded below half, as a
//! terminal can't fade. Borders, radii and shadows are a pixel front
//! end's: a box border in the terminal is drawn by the widget around it.

use super::TermColors;
use aura_ui::icon::Icon;
use aura_ui::zui_look::icon_named;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use ratatui::style::Style;
use zui::paint::{DisplayList, Item};
use zui::{Point, Rect};

/// Where painting is: what shows, the clip and the offset.
#[derive(Debug, Clone, Copy)]
struct Context {
    /// Where the list's origin and its room are on the buffer
    area: Area,
    clip: Rect,
    offset: Point,
    hidden: bool,
}

/// Draw `list` into `buf`, its origin at the buffer area's top-left,
/// with `colors`' terminal colours.
pub fn paint(list: &DisplayList, buf: &mut Buffer, colors: &TermColors) {
    paint_in(list, buf, buf.area, colors);
}

/// Draw `list` into the cells of `area` of `buf`, its origin at the
/// area's top-left and cut to it: a body inside a frame drawn otherwise.
pub fn paint_in(list: &DisplayList, buf: &mut Buffer, area: Area, colors: &TermColors) {
    let area = area.intersection(buf.area);
    let mut cx = Context {
        area,
        clip: rect_of(area),
        offset: Point::default(),
        hidden: false,
    };
    let mut stack: Vec<Context> = Vec::new();
    for item in &list.items {
        match item {
            Item::PushClip(rect) => {
                stack.push(cx);
                let cut = to_area(*rect, cx.offset, area);
                cx.clip = cx.clip.intersect(cut).unwrap_or_default();
            }
            Item::PushLayer(layer) => {
                stack.push(cx);
                cx.offset = cx.offset.offset(layer.offset);
                cx.hidden |= layer.opacity < 0.5;
            }
            Item::PopClip | Item::PopLayer => cx = stack.pop().unwrap_or(cx),
            item if !cx.hidden => draw(item, cx, buf, colors),
            _ => {}
        }
    }
}

/// Draw one box, text or icon.
fn draw(item: &Item, cx: Context, buf: &mut Buffer, colors: &TermColors) {
    let area = cx.area;
    match item {
        Item::Rect {
            rect,
            fill: Some(fill),
            ..
        } => {
            let Some(cut) = to_area(*rect, cx.offset, area).intersect(cx.clip) else {
                return;
            };
            buf.set_style(area_of(cut), Style::default().bg(colors.term(*fill)));
        }
        Item::Text {
            rect,
            text,
            color,
            align,
            ..
        } => write(
            buf,
            cx,
            (aligned(*rect, text, *align), text),
            Style::default().fg(colors.term(*color)),
        ),
        Item::Icon { rect, name, color } => {
            let glyph = icon_named(name).map_or("?", |icon: Icon| icon.fallback());
            write(
                buf,
                cx,
                (*rect, glyph),
                Style::default().fg(colors.term(*color)),
            );
        }
        _ => {}
    }
}

/// Where `text` starts in `rect` when it sits there by `align`: whole
/// cells in from the left, never left of it.
#[allow(clippy::cast_precision_loss)]
fn aligned(rect: Rect, text: &str, align: zui::style::TextAlign) -> Rect {
    let spare = (rect.w - unicode_width::UnicodeWidthStr::width(text) as f32).max(0.0);
    let shift = match align {
        zui::style::TextAlign::Start => 0.0,
        zui::style::TextAlign::Center => (spare / 2.0).floor(),
        zui::style::TextAlign::End => spare,
    };
    Rect {
        x: rect.x + shift,
        w: rect.w - shift,
        ..rect
    }
}

/// Write `text` from the left of `rect`, on its middle row, inside the
/// clip.
fn write(buf: &mut Buffer, cx: Context, (rect, text): (Rect, &str), style: Style) {
    let at = to_area(rect, cx.offset, cx.area);
    let row = (at.y + (at.h - 1.0).max(0.0) / 2.0).floor();
    if row < cx.clip.y || row >= cx.clip.bottom() {
        return;
    }
    let start = at.x.max(cx.clip.x);
    let skip = cells(start - at.x);
    let room = cells(cx.clip.right().min(at.right()) - start);
    if room == 0 {
        return;
    }
    let shown: String = text.chars().skip(usize::from(skip)).collect();
    buf.set_stringn(cells(start), cells(row), shown, usize::from(room), style);
}

/// `rect` moved by `offset` and the area's origin, in cells.
fn to_area(rect: Rect, offset: Point, area: Area) -> Rect {
    let origin = Point::new(f32::from(area.x), f32::from(area.y));
    let moved = rect.translate(offset).translate(origin);
    Rect::new(
        moved.x.round(),
        moved.y.round(),
        moved.w.round(),
        moved.h.round(),
    )
}

fn rect_of(area: Area) -> Rect {
    Rect::new(
        f32::from(area.x),
        f32::from(area.y),
        f32::from(area.width),
        f32::from(area.height),
    )
}

fn area_of(rect: Rect) -> Area {
    Area::new(cells(rect.x), cells(rect.y), cells(rect.w), cells(rect.h))
}

/// A whole number of cells, clamped to what a buffer holds.
fn cells(value: f32) -> u16 {
    let clamped = value.round().clamp(0.0, f32::from(u16::MAX));
    // In 0..=u16::MAX after the clamp, so the cast keeps the value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = clamped as u16;
    cells
}
