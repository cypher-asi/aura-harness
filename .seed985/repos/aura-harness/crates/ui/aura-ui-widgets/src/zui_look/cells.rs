//! The cell painter: a zui display list drawn into a ratatui buffer, one
//! unit a cell. A filled box covers what was in its cells, as a box
//! covers what is under it on a screen, and its border
//! as box-drawing lines merged into the cells ([`super::border`]); text
//! colours its row of the box and writes its cells; a line of runs
//! writes each run in the look its data gives it, leaving what a run
//! does not set as the cell has it; icons write their glyph. Clips cut
//! what follows; a layer moves what it holds by its offset, rounded to
//! cells, and hides it once faded below half, as a terminal can't fade.
//! A box with a radius has round corners (`╭`); a border 2 wide is a
//! heavy line. Shadows are a pixel front end's.

use super::border::{self, Stroke};
use super::TermColors;
use aura_ui::icon::Icon;
use aura_ui::zui_look::icon_named;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use ratatui::style::{Color as TermColor, Modifier, Style};
use unicode_width::UnicodeWidthStr;
use zui::component::{Marks, Run};
use zui::paint::{DisplayList, Item};
use zui::style::{Border, TextAlign};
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

/// A layer's opacity in cells, over content drawn already: each cell of
/// `area` in the colours `blend` makes of its own, as a fading layer is
/// drawn toward the ground under it.
pub fn fade(buf: &mut Buffer, area: Area, blend: impl Fn(TermColor) -> TermColor) {
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.fg = blend(cell.fg);
                cell.bg = blend(cell.bg);
            }
        }
    }
}

/// Draw one box, text, line of runs or icon.
fn draw(item: &Item, cx: Context, buf: &mut Buffer, colors: &TermColors) {
    match item {
        Item::Rect {
            rect,
            fill,
            border,
            radius,
            ..
        } => draw_box(buf, cx, (*rect, *fill, *border, *radius), colors),
        Item::Text {
            rect,
            text,
            color,
            align,
            ..
        } => {
            let style = Style::default().fg(colors.term(*color));
            color_row(buf, cx, *rect, style);
            write(buf, cx, (aligned(*rect, text, *align), text), style);
        }
        Item::Runs {
            rect, runs, align, ..
        } => write_runs(buf, cx, (*rect, runs, *align), colors),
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

/// A box's fill, covering its cells, then its border.
fn draw_box(
    buf: &mut Buffer,
    cx: Context,
    (rect, fill, line, radius): (Rect, Option<zui::Color>, Option<Border>, f32),
    colors: &TermColors,
) {
    let at = to_area(rect, cx.offset, cx.area);
    if let Some(fill) = fill {
        if let Some(cut) = at.intersect(cx.clip) {
            let bg = colors.term(fill);
            let cut = area_of(cut).intersection(buf.area);
            for y in cut.top()..cut.bottom() {
                for x in cut.left()..cut.right() {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.reset();
                        cell.bg = bg;
                    }
                }
            }
        }
    }
    if let Some(line) = line {
        let stroke = if line.width >= 2.0 {
            Stroke::Heavy
        } else if radius > 0.0 {
            Stroke::Rounded
        } else {
            Stroke::Light
        };
        border::draw(
            buf,
            (area_of(at), area_of(cx.clip)),
            (line.sides, stroke),
            colors.term(line.color),
        );
    }
}

/// Where `text` starts in `rect` when it sits there by `align`: whole
/// cells in from the left, never left of it.
#[allow(clippy::cast_precision_loss)]
fn aligned(rect: Rect, text: &str, align: TextAlign) -> Rect {
    let spare = (rect.w - text.width() as f32).max(0.0);
    let shift = match align {
        TextAlign::Start => 0.0,
        TextAlign::Center => (spare / 2.0).floor(),
        TextAlign::End => spare,
    };
    Rect {
        x: rect.x + shift,
        w: rect.w - shift,
        ..rect
    }
}

/// The row `rect`'s text goes on, on the buffer.
fn text_row(rect: Rect, cx: Context) -> Option<(Rect, f32)> {
    let at = to_area(rect, cx.offset, cx.area);
    let row = (at.y + (at.h - 1.0).max(0.0) / 2.0).floor();
    (row >= cx.clip.y && row < cx.clip.bottom()).then_some((at, row))
}

/// Give the cells of `rect`'s text row `style`: a label owns its cells,
/// the blank ones around its words too.
fn color_row(buf: &mut Buffer, cx: Context, rect: Rect, style: Style) {
    let Some((at, row)) = text_row(rect, cx) else {
        return;
    };
    let start = at.x.max(cx.clip.x);
    let end = at.right().min(cx.clip.right());
    if end > start {
        buf.set_style(
            Area::new(cells(start), cells(row), cells(end - start), 1),
            style,
        );
    }
}

/// Write `text` from the left of `rect`, on its middle row, inside the
/// clip.
fn write(buf: &mut Buffer, cx: Context, (rect, text): (Rect, &str), style: Style) {
    let Some((at, row)) = text_row(rect, cx) else {
        return;
    };
    let start = at.x.max(cx.clip.x);
    let skip = cells(start - at.x);
    let room = cells(cx.clip.right().min(at.right()) - start);
    if room == 0 {
        return;
    }
    let shown: String = text.chars().skip(usize::from(skip)).collect();
    buf.set_stringn(cells(start), cells(row), shown, usize::from(room), style);
}

/// Write a line of runs, each after the last, placed across `rect` by
/// `align` as a terminal paragraph places a line: centred on the middle
/// of the row, rounded down on both sides.
fn write_runs(
    buf: &mut Buffer,
    cx: Context,
    (rect, runs, align): (Rect, &[Run], TextAlign),
    colors: &TermColors,
) {
    let width: usize = runs.iter().map(|run| run.text.width()).sum();
    let width = f32::from(u16::try_from(width).unwrap_or(u16::MAX));
    let room = rect.w.max(0.0);
    let shift = match align {
        TextAlign::Start => 0.0,
        TextAlign::Center => ((room / 2.0).floor() - (width / 2.0).floor()).max(0.0),
        TextAlign::End => (room - width).max(0.0),
    };
    let mut x = rect.x + shift;
    for run in runs {
        let end = rect.right();
        if x >= end {
            break;
        }
        let at = Rect {
            x,
            w: end - x,
            ..rect
        };
        write(buf, cx, (at, &run.text), style_of(run, colors));
        x += f32::from(u16::try_from(run.text.width()).unwrap_or(u16::MAX));
    }
}

/// The style a run writes its cells with: only what it sets.
fn style_of(run: &Run, colors: &TermColors) -> Style {
    let mut style = Style::default().add_modifier(modifier(run.marks));
    if let Some(color) = run.color {
        style = style.fg(colors.term(color));
    }
    if let Some(backdrop) = run.backdrop {
        style = style.bg(colors.term(backdrop));
    }
    if let Some(line) = run.decoration {
        style = style.underline_color(colors.term(line));
    }
    style
}

/// The terminal's modifiers for `marks`.
#[must_use]
pub fn modifier(marks: Marks) -> Modifier {
    let mut out = Modifier::empty();
    for (on, bit) in [
        (marks.bold, Modifier::BOLD),
        (marks.italic, Modifier::ITALIC),
        (marks.underline, Modifier::UNDERLINED),
        (marks.dim, Modifier::DIM),
        (marks.reversed, Modifier::REVERSED),
        (marks.crossed_out, Modifier::CROSSED_OUT),
    ] {
        if on {
            out |= bit;
        }
    }
    out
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
