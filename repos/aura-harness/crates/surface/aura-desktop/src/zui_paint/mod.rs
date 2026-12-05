//! zui in the window: the app's zui theme in pixels, text measured by the
//! window's fonts, and the painter that turns a zui display list into the
//! window's quads.
//!
//! The theme is the kit's rules over the design system's tokens
//! (`aura_ui::zui_look`), with the window's palette and its lengths in
//! pixels from the font's cell: the icon button's square
//! (`aura_ui::design::icon_button_side`), its corners
//! (`ICON_BUTTON_RADIUS`), a cell's width for a cell of room. So a zui
//! component draws at the sizes and in the colours the window's own
//! pieces do.

use crate::geom::{rgba, Color as WinColor, Point as WinPoint, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::{fill_round, Fill, Quad};
use crate::shapes::icon::icon_in;
use crate::tab_bar::label_size;
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem, LABEL_LINE_EM};
use aura_ui::design::{icon_button_side, IconSize, ICON_BUTTON_RADIUS};
use aura_ui::zui_look::icon_named;
use std::cell::RefCell;
use zui::layout::TextMeasure;
use zui::paint::{DisplayList, Item};
use zui::style::token::*;
use zui::style::{Border, TextStyle, TokenValue, Tokens};
use zui::{Color, Rect, Size};

#[cfg(test)]
mod tests;

/// A window colour as zui takes it.
fn zui_color(color: WinColor) -> TokenValue {
    let [r, g, b, a] = rgba(color);
    TokenValue::Color(Color::rgba(r, g, b, a))
}

/// The palette's colour roles.
fn colors(palette: &Palette) -> Tokens {
    Tokens::new()
        .with(COLOR_BACKGROUND, zui_color(palette.bg))
        .with(COLOR_SURFACE, zui_color(palette.selection))
        .with(COLOR_SURFACE_HOVER, zui_color(palette.hover))
        .with(COLOR_TEXT, zui_color(palette.text))
        .with(COLOR_TEXT_MUTED, zui_color(palette.muted))
        .with(COLOR_TEXT_FAINT, zui_color(palette.faint))
        .with(COLOR_ACCENT, zui_color(palette.accent))
        .with(COLOR_ON_ACCENT, zui_color(palette.on_accent))
        .with(COLOR_BORDER, zui_color(palette.faint))
        .with(COLOR_SUCCESS, zui_color(palette.accent))
        .with(COLOR_SELECTION, zui_color(palette.accent))
        .with(COLOR_ON_SELECTION, zui_color(palette.on_text_selection))
}

/// The lengths and type scale in pixels at `metrics`.
fn lengths(metrics: &Metrics) -> Tokens {
    let cell = metrics.cell;
    let side = icon_button_side(cell.height);
    let line = crate::shapes::icon::line_width(metrics);
    let icon = IconSize::Large.pixels((cell.width, cell.height), (side, side, line));
    let label = TokenValue::Type(TextStyle {
        size: label_size(metrics),
        line: LABEL_LINE_EM,
        ..TextStyle::default()
    });
    Tokens::new()
        .with(SPACE_XS, TokenValue::Length(0.0))
        .with(SPACE_S, TokenValue::Length(cell.width))
        .with(SPACE_M, TokenValue::Length(cell.width * 2.0))
        .with(SPACE_L, TokenValue::Length(cell.width * 4.0))
        .with(SIZE_ICON, TokenValue::Length(icon))
        .with(SIZE_ICON_BUTTON, TokenValue::Length(side))
        .with(SIZE_ROW, TokenValue::Length(side))
        .with(SIZE_INPUT, TokenValue::Length(side))
        .with(
            RADIUS_BUTTON,
            TokenValue::Length(f32::from(ICON_BUTTON_RADIUS)),
        )
        .with(
            RADIUS_CARD,
            TokenValue::Length(f32::from(ICON_BUTTON_RADIUS)),
        )
        .with(BORDER_WIDTH, TokenValue::Length(line))
        .with(TYPE_BODY, label)
        .with(TYPE_LABEL, label)
        .with(TYPE_CODE, label)
}

/// The window's zui theme for `palette` at `metrics`.
#[must_use]
pub fn theme(palette: &Palette, metrics: &Metrics) -> zui::Theme {
    let mut tokens = aura_ui::zui_look::tokens();
    tokens.extend(&colors(palette));
    tokens.extend(&lengths(metrics));
    zui_kit::theme::theme().extend("window", &tokens, &zui::StyleSheet::new())
}

/// Text measured with the window's fonts.
pub struct PixelMeasure<'a> {
    text: RefCell<&'a mut TextSystem>,
}

impl<'a> PixelMeasure<'a> {
    /// Measuring with `text`.
    pub fn new(text: &'a mut TextSystem) -> Self {
        Self {
            text: RefCell::new(text),
        }
    }
}

/// The window's face for a zui text style.
fn face(style: &TextStyle) -> Face {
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

impl TextMeasure for PixelMeasure<'_> {
    fn text(&self, text: &str, style: &TextStyle) -> Size {
        let width = self.text.try_borrow_mut().map_or(0.0, |mut system| {
            system.run_width(text, face(style), style.size)
        });
        Size::new(width, style.size * style.line)
    }
}

/// What painting has opened and not yet closed: a clip, or a layer, and
/// the first quad under it.
enum Open {
    Clip(Rect, usize),
    Layer(zui::paint::Layer, usize),
}

/// Paint `list` into `out` with the window's fonts and icons.
pub fn paint(list: &DisplayList, text: &mut TextSystem, out: &mut Vec<Quad>) {
    let mut open: Vec<Open> = Vec::new();
    for item in &list.items {
        match item {
            Item::PushClip(rect) => open.push(Open::Clip(*rect, out.len())),
            Item::PushLayer(layer) => open.push(Open::Layer(*layer, out.len())),
            Item::PopClip | Item::PopLayer => match open.pop() {
                Some(Open::Clip(rect, start)) => clip(out, start, rect),
                Some(Open::Layer(layer, start)) => apply_layer(out, start, &layer),
                None => {}
            },
            item => draw(item, text, out),
        }
    }
}

fn rectangle(rect: Rect) -> Rectangle {
    Rectangle::new(
        WinPoint::new(rect.x, rect.y),
        crate::geom::Size::new(rect.w, rect.h),
    )
}

fn win_color(color: Color) -> WinColor {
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

/// One box, text or icon.
fn draw(item: &Item, text: &mut TextSystem, out: &mut Vec<Quad>) {
    match item {
        Item::Rect {
            rect,
            fill,
            border,
            radius,
            ..
        } => draw_box(out, *rect, (*fill, *border), *radius),
        Item::Text {
            rect,
            text: words,
            style,
            color,
        } => {
            let label = Label {
                text: words,
                face: face(style),
                size: style.size,
                line_height: style.size * style.line,
                shaping: Shaping::Advanced,
                align: Align::Left,
                middle: true,
                color: color.to_array(),
                on_row: false,
            };
            text.write(out, &label, WinPoint::new(rect.x, rect.center().y));
        }
        Item::Icon { rect, name, color } => {
            if let Some(icon) = icon_named(name) {
                let size = rect.w.min(rect.h);
                icon_in(
                    out,
                    text.atlas_mut(),
                    icon,
                    rectangle(*rect),
                    size,
                    color.to_array(),
                );
            }
        }
        _ => {}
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
        crate::tab_bar::quads::outline(out, rectangle(rect), win_color(border.color), line);
    }
}

/// Cut the quads from `start` on to `rect`: down to its rows, and those
/// wholly beside it dropped; a solid quad is cut across too.
fn clip(out: &mut Vec<Quad>, start: usize, rect: Rect) {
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
fn apply_layer(out: &mut [Quad], start: usize, layer: &zui::paint::Layer) {
    let (dx, dy) = (px(layer.offset.x), px(layer.offset.y));
    let opacity = layer.opacity.clamp(0.0, 1.0);
    for quad in out.iter_mut().skip(start) {
        quad.x = quad.x.saturating_add(dx);
        quad.y = quad.y.saturating_add(dy);
        let faded = px(f32::from(quad.color[3]) * opacity).clamp(0, 255);
        quad.color[3] = u8::try_from(faded).unwrap_or(u8::MAX);
    }
}
