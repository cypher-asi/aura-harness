//! The painter: a zui display list as the window's quads.
//!
//! Text goes to the `over` layer and everything else to `under`, as the
//! window's own pieces split their quads (`scene::Layers`): every box
//! of a piece is painted before any of its glyphs. Images are drawn by
//! the caller's [`Images`], which knows what an id stands for (the
//! lightbox's picture, a desktop's thumbnail); icons by name are the
//! app's icons or the window's glyphs ([`super::glyphs`]).

use super::glyphs;
use crate::geom::{Color as WinColor, Point as WinPoint, Rectangle};
use crate::scene::{fill_round, Fill, Layers, Quad};
use crate::shapes::icon::icon_in;
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use aura_ui::zui_look::icon_named;
use zui::paint::{DisplayList, Item};
use zui::style::{Border, TextAlign, TextStyle};
use zui::{Color, Rect};

/// What the images of a display list are, by id.
pub trait Images {
    /// The quad drawing image `id` laid out at `rect`, if there is one.
    fn quad(&mut self, id: u64, rect: Rect) -> Option<Quad>;
}

/// No images: an image item draws nothing.
pub struct NoImages;

impl Images for NoImages {
    fn quad(&mut self, _: u64, _: Rect) -> Option<Quad> {
        None
    }
}

/// What a display list is painted with.
pub struct Canvas<'a> {
    pub text: &'a mut TextSystem,
    pub images: &'a mut dyn Images,
    /// The window's stroke width, which its glyphs are drawn with
    /// (`shapes::icon::line_width`)
    pub line: f32,
}

/// What painting has opened and not yet closed: a clip, or a layer, and
/// where each layer's quads under it start.
enum Open {
    Clip(Rect, (usize, usize)),
    Layer(zui::paint::Layer, (usize, usize)),
}

fn starts(out: &Layers) -> (usize, usize) {
    (out.under.len(), out.over.len())
}

/// Paint `list` into `out` on `canvas`.
pub fn paint(list: &DisplayList, canvas: &mut Canvas<'_>, out: &mut Layers) {
    let mut open: Vec<Open> = Vec::new();
    for item in &list.items {
        match item {
            Item::PushClip(rect) => open.push(Open::Clip(*rect, starts(out))),
            Item::PushLayer(layer) => open.push(Open::Layer(*layer, starts(out))),
            Item::PopClip | Item::PopLayer => match open.pop() {
                Some(Open::Clip(rect, (under, over))) => {
                    clip(&mut out.under, under, rect);
                    clip(&mut out.over, over, rect);
                }
                Some(Open::Layer(layer, (under, over))) => {
                    apply_layer(&mut out.under, under, &layer);
                    apply_layer(&mut out.over, over, &layer);
                }
                None => {}
            },
            item => draw(item, canvas, out),
        }
    }
}

/// Paint the boxes of `items` into `out`, in order, for a caller whose
/// list holds boxes alone and whose glyphs are written apart, as the
/// cell brush's backgrounds and lines are.
pub fn boxes(items: &[Item], out: &mut Vec<Quad>) {
    for item in items {
        if let Item::Rect {
            rect,
            fill,
            border,
            radius,
            ..
        } = item
        {
            draw_box(out, *rect, (*fill, *border), *radius);
        }
    }
}

/// Paint the boxes and icons of `items` into the one layer `out`, in
/// order, for a piece that keeps its own layers, as a canvas's icons
/// over its cards are.
pub fn shapes(items: &[Item], canvas: &mut Canvas<'_>, out: &mut Vec<Quad>) {
    for item in items {
        match item {
            Item::Icon { rect, name, color } => draw_icon(canvas, out, (*rect, name), *color),
            item => boxes(std::slice::from_ref(item), out),
        }
    }
}

pub(super) fn rectangle(rect: Rect) -> Rectangle {
    Rectangle::new(
        WinPoint::new(rect.x, rect.y),
        crate::geom::Size::new(rect.w, rect.h),
    )
}

pub(super) fn win_color(color: Color) -> WinColor {
    WinColor {
        a: f32::from(color.a) / 255.0,
        ..WinColor::from_rgb8(color.r, color.g, color.b)
    }
}

/// `value` rounded to a whole pixel.
#[allow(clippy::cast_possible_truncation)]
fn px(value: f32) -> i32 {
    // Saturating: a float past i32's range becomes its end.
    value.round() as i32
}

/// The window's face for a zui text style.
pub(super) fn face(style: &TextStyle) -> Face {
    let family = match style.family {
        zui::style::Family::Mono => Family::Mono,
        zui::style::Family::Sans => Family::Sans,
    };
    Face {
        family,
        bold: style.weight == zui::style::Weight::Bold,
        italic: false,
    }
}

/// One box, text, icon or image.
fn draw(item: &Item, canvas: &mut Canvas<'_>, out: &mut Layers) {
    match item {
        Item::Rect {
            rect,
            fill,
            border,
            radius,
            ..
        } => draw_box(&mut out.under, *rect, (*fill, *border), *radius),
        Item::Text {
            rect,
            text: words,
            style,
            align,
            color,
        } => {
            let (align, x) = match align {
                TextAlign::Start => (Align::Left, rect.x),
                TextAlign::Center => (Align::Center, rect.center().x),
                TextAlign::End => (Align::Right, rect.right()),
            };
            let label = Label {
                text: words,
                face: face(style),
                size: style.size,
                line_height: style.size * style.line,
                shaping: Shaping::Advanced,
                align,
                middle: true,
                color: color.to_array(),
                on_row: false,
            };
            (canvas.text).write(&mut out.over, &label, WinPoint::new(x, rect.center().y));
        }
        Item::Runs {
            rect,
            runs,
            style,
            align,
            color,
        } => draw_runs(canvas, out, (*rect, runs), (style, *align), *color),
        Item::Icon { rect, name, color } => {
            draw_icon(canvas, &mut out.under, (*rect, name), *color);
        }
        Item::Image { rect, id } => out.under.extend(canvas.images.quad(*id, *rect)),
        _ => {}
    }
}

/// A line of runs, each after the last, placed across `rect` by `align`:
/// each run's backdrop behind it, its words in its colour or `color`.
/// Its marks are the cells': the window's labels draw a run's bold.
fn draw_runs(
    canvas: &mut Canvas<'_>,
    out: &mut Layers,
    (rect, runs): (Rect, &[zui::component::Run]),
    (style, align): (&TextStyle, TextAlign),
    color: Color,
) {
    let widths: Vec<f32> = runs
        .iter()
        .map(|run| {
            let face = Face {
                bold: run.marks.bold || face(style).bold,
                ..face(style)
            };
            canvas.text.run_width(&run.text, face, style.size)
        })
        .collect();
    let total: f32 = widths.iter().sum();
    let mut x = match align {
        TextAlign::Start => rect.x,
        TextAlign::Center => rect.center().x - total / 2.0,
        TextAlign::End => rect.right() - total,
    };
    for (run, width) in runs.iter().zip(widths) {
        if let Some(backdrop) = run.backdrop {
            let at = Rect::new(x, rect.y, width, rect.h);
            draw_box(&mut out.under, at, (Some(backdrop), None), 0.0);
        }
        let label = Label {
            text: &run.text,
            face: Face {
                bold: run.marks.bold || face(style).bold,
                italic: run.marks.italic,
                ..face(style)
            },
            size: style.size,
            line_height: style.size * style.line,
            shaping: Shaping::Advanced,
            align: Align::Left,
            middle: true,
            color: run.color.unwrap_or(color).to_array(),
            on_row: false,
        };
        (canvas.text).write(&mut out.over, &label, WinPoint::new(x, rect.center().y));
        x += width;
    }
}

/// The icon or glyph `name` in the middle of `rect`, as big as `rect` is
/// across its shorter side.
fn draw_icon(canvas: &mut Canvas<'_>, out: &mut Vec<Quad>, (rect, name): (Rect, &str), ink: Color) {
    if let Some(icon) = icon_named(name) {
        let size = rect.w.min(rect.h);
        let atlas = canvas.text.atlas_mut();
        icon_in(out, atlas, icon, rectangle(rect), size, ink.to_array());
    } else {
        let pen = (win_color(ink), canvas.line);
        glyphs::draw((&mut *canvas.text, out), name, rectangle(rect), pen);
    }
}

/// A box's fill, then its border on whole pixels inside it.
fn draw_box(
    out: &mut Vec<Quad>,
    rect: Rect,
    (fill, border): (Option<Color>, Option<Border>),
    radius: f32,
) {
    let corner = u8::try_from(px(radius).clamp(0, 255)).unwrap_or(u8::MAX);
    if let Some(fill) = fill {
        fill_round(out, rect.x, rect.y, rect.w, rect.h, win_color(fill), corner);
    }
    if let Some(border) = border {
        let line = border.width.max(1.0);
        let sides = (rectangle(rect), border.sides);
        glyphs::outline_sides(out, sides, win_color(border.color), line);
    }
}

/// Cut the quads from `start` on to `rect`: down to its rows, and those
/// wholly beside it dropped; a solid quad is cut across too.
pub(super) fn clip(out: &mut Vec<Quad>, start: usize, rect: Rect) {
    let (left, right) = (px(rect.x), px(rect.right()));
    let (top, bottom) = (px(rect.y), px(rect.bottom()));
    let kept: Vec<Quad> = out
        .drain(start..)
        .filter_map(|quad| quad.clipped(top, bottom))
        .filter(|quad| quad.x < right && quad_right(quad) > left)
        .filter_map(|quad| cut_across(quad, left, right))
        .collect();
    out.extend(kept);
}

/// The first column right of `quad`.
const fn quad_right(quad: &Quad) -> i32 {
    quad.x.saturating_add_unsigned(quad.w)
}

/// A solid quad cut to the columns `left..right`; others as they are.
fn cut_across(mut quad: Quad, left: i32, right: i32) -> Option<Quad> {
    if quad.fill != Fill::Solid {
        return Some(quad);
    }
    let start = quad.x.max(left);
    let end = quad_right(&quad).min(right);
    (end > start).then(|| {
        quad.x = start;
        quad.w = end.abs_diff(start);
        quad
    })
}

/// Move the quads from `start` on by the layer's offset and fade them by
/// its opacity. A layer's scale is drawn by the scene's zooms
/// (`scene::Zoom`), not here.
pub(super) fn apply_layer(out: &mut [Quad], start: usize, layer: &zui::paint::Layer) {
    let (dx, dy) = (px(layer.offset.x), px(layer.offset.y));
    let opacity = layer.opacity.clamp(0.0, 1.0);
    for quad in out.iter_mut().skip(start) {
        quad.x = quad.x.saturating_add(dx);
        quad.y = quad.y.saturating_add(dy);
        let faded = px(f32::from(quad.color[3]) * opacity).clamp(0, 255);
        quad.color[3] = u8::try_from(faded).unwrap_or(u8::MAX);
    }
}
