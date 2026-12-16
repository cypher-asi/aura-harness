//! zui in the window: the app's zui theme in pixels, text measured by the
//! window's fonts, and the painter that turns a zui display list into the
//! window's quads ([`painter`]).
//!
//! The theme is the Aura theme (`zui::kit::aura`), the kit's rules over
//! the style guide's tokens, in the window's palette (through the Aura
//! palette's roles) and with its lengths in pixels from the font's cell:
//! the guide's spacing in columns and 3 px corners, its type at the
//! font's size, and the icon button's square
//! (`aura_ui::design::icon_button_side`). So a zui component draws at
//! the sizes and in the colours the window's own pieces do. Over those come the window's own components' tokens and
//! rules (the title bar, the lightbox, the overview), each from its
//! `style` module.

pub mod cells;
pub mod glyphs;
mod painter;
mod quads;

pub use painter::{boxes, paint, shapes, Canvas, Images, NoImages};
pub use quads::{centred_square, icon, rgba_box, rgba_quad, rgba_quads, rgba_rect};

use crate::geom::{rgba, Color as WinColor, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::tab_bar::label_size;
use crate::text::{TextSystem, LABEL_LINE_EM};
use aura_ui::design::{icon_button_side, IconSize};
use std::cell::RefCell;
use std::rc::Rc;
use zui::kit::aura;
use zui::layout::TextMeasure;
use zui::style::token::*;
use zui::style::{StyleSheet, TextStyle, TokenValue, Tokens};
use zui::{Color, Frame, Node, Rect, Size};

#[cfg(test)]
mod tests;

/// A window colour as zui takes it.
pub fn zui_color(color: WinColor) -> TokenValue {
    let [r, g, b, a] = rgba(color);
    TokenValue::Color(Color::rgba(r, g, b, a))
}

/// The palette's colours in the Aura palette's roles, which give each
/// its token (`zui::kit::aura::Palette::roles`).
fn colors(palette: &Palette) -> Tokens {
    let zui = |color: WinColor| {
        let [r, g, b, a] = rgba(color);
        Color::rgba(r, g, b, a)
    };
    aura::Palette {
        background: zui(palette.bg),
        surface: zui(palette.surface),
        hover: zui(palette.hover),
        selected: zui(palette.selection),
        line: zui(palette.faint),
        text_strong: zui(palette.fg),
        text: zui(palette.text),
        text_secondary: zui(palette.secondary),
        text_muted: zui(palette.muted),
        text_faint: zui(palette.faint),
        accent: zui(palette.accent),
        on_accent: zui(palette.on_accent),
        success: zui(palette.accent),
        warning: zui(palette.warning),
        error: zui(palette.error),
    }
    .tokens()
}

/// The lengths and type scale in pixels at `metrics`: the Aura theme's
/// spacing, corners and type at the font's cell, and the window's own
/// icon, button and line sizes.
fn lengths(metrics: &Metrics) -> Tokens {
    let cell = metrics.cell;
    let side = icon_button_side(cell.height);
    let line = crate::shapes::icon::line_width(metrics);
    let icon = IconSize::Large.pixels((cell.width, cell.height), (side, side, line));
    let mut tokens = aura::window_lengths(cell.width);
    tokens.extend(&aura::type_scale(&type_scale(metrics)));
    tokens.extend(
        &Tokens::new()
            .with(SIZE_ICON, TokenValue::Length(icon))
            .with(SIZE_ICON_BUTTON, TokenValue::Length(side))
            .with(SIZE_ROW, TokenValue::Length(side))
            .with(SIZE_INPUT, TokenValue::Length(side))
            .with(BORDER_WIDTH, TokenValue::Length(line)),
    );
    tokens
}

/// Aura's type scale at `metrics`: labels a step under the grid's font
/// (`tab_bar::label_size`), the grid's own size and line for body text,
/// and the chat's prose size and line.
fn type_scale(metrics: &Metrics) -> aura::TypeScale {
    let font = metrics.font_size;
    let prose = crate::theme::prose_size(font);
    aura::TypeScale {
        label: aura::TextSize {
            size: label_size(metrics),
            line: LABEL_LINE_EM,
        },
        ui: aura::TextSize {
            size: font,
            line: metrics.cell.height / font,
        },
        prose: aura::TextSize {
            size: prose,
            line: crate::theme::chat_line(font) / prose,
        },
    }
}

/// The window's own components' tokens and rules.
fn app(palette: &Palette, metrics: &Metrics) -> (Tokens, StyleSheet) {
    let mut tokens = crate::tab_bar::style::tokens(palette, metrics);
    tokens.extend(&crate::viewer::style::tokens(palette, metrics));
    tokens.extend(&crate::shell::overview_style::tokens(palette, metrics));
    tokens.extend(&crate::chrome::style::tokens(palette, metrics));
    let mut sheet = crate::tab_bar::style::rules();
    sheet.extend(&crate::viewer::style::rules());
    sheet.extend(&crate::shell::overview_style::rules());
    sheet.extend(&crate::chrome::style::rules());
    (tokens, sheet)
}

/// The window's zui theme for `palette` at `metrics`.
#[must_use]
pub fn theme(palette: &Palette, metrics: &Metrics) -> zui::Theme {
    let mut tokens = colors(palette);
    tokens.extend(&lengths(metrics));
    let (app_tokens, sheet) = app(palette, metrics);
    tokens.extend(&app_tokens);
    aura::theme().extend("window", &tokens, &sheet)
}

/// How many themes are kept: a frame paints with the window's palette
/// and, on an agent's header, the palette on its accent.
const KEPT_THEMES: usize = 4;

/// The theme for `palette` at `metrics`, made again only when neither
/// was painted with lately: the window paints with the same few themes
/// frame after frame.
pub fn themed(palette: &Palette, metrics: &Metrics) -> Rc<zui::Theme> {
    type Kept = Vec<(Palette, Metrics, Rc<zui::Theme>)>;
    thread_local! {
        static THEMES: RefCell<Kept> = const { RefCell::new(Vec::new()) };
    }
    THEMES.with_borrow_mut(|kept| {
        let found = kept
            .iter()
            .position(|(p, m, _)| p == palette && m == metrics);
        let entry = match found {
            Some(at) => kept.remove(at),
            None => (*palette, *metrics, Rc::new(theme(palette, metrics))),
        };
        let theme = Rc::clone(&entry.2);
        kept.insert(0, entry);
        kept.truncate(KEPT_THEMES);
        theme
    })
}

/// Render `root` in `area` with the window's theme for `look`, and paint
/// it into `out` with `images`. The frame says where its keyed nodes
/// went and what the pointer can hit.
pub fn draw_with(
    root: &Node,
    area: Rect,
    (palette, metrics): (&Palette, &Metrics),
    (text, images): (&mut TextSystem, &mut dyn Images),
    out: &mut Layers,
) -> Frame {
    let theme = themed(palette, metrics);
    let frame = zui::render(root, &theme, area, &PixelMeasure::new(text));
    let mut canvas = Canvas {
        text,
        images,
        line: crate::shapes::icon::line_width(metrics),
    };
    paint(&frame.list, &mut canvas, out);
    frame
}

/// [`draw_with`] with no images.
pub fn draw(
    root: &Node,
    area: Rect,
    look: (&Palette, &Metrics),
    text: &mut TextSystem,
    out: &mut Layers,
) -> Frame {
    draw_with(root, area, look, (text, &mut NoImages), out)
}

/// A box at `x`, `y`, `width` across and `height` down in `color`, its
/// corners rounded to `radius`, painted as a display list's box: what the
/// window's cell-drawn pieces (the grid's rows, the canvases) fill with.
pub fn solid(
    out: &mut Vec<crate::scene::Quad>,
    (x, y, width, height): (f32, f32, f32, f32),
    color: WinColor,
    radius: f32,
) {
    let [r, g, b, a] = rgba(color);
    let item = zui::paint::Item::Rect {
        rect: zui::Rect::new(x, y, width, height),
        fill: Some(zui::Color::rgba(r, g, b, a)),
        border: None,
        radius,
        shadow: None,
    };
    boxes(std::slice::from_ref(&item), out);
}

/// `square`, its left, top and side, from the corner of `outer`: both lie
/// on whole pixels, so what is drawn in it lands back on the same ones.
pub fn within(outer: Rectangle, square: (f32, f32, f32)) -> Rect {
    let (left, top, side) = square;
    Rect::new(left - outer.x, top - outer.y, side, side)
}

/// The square, in the window, an icon of the box `rect` is drawn in: as
/// large as the box allows with strokes `line` thick
/// (`shapes::icon::boxed_size`), in its middle on whole pixels.
pub fn icon_at(rect: Rectangle, line: f32) -> Rect {
    let size = crate::shapes::icon::boxed_size(rect, line).round().max(1.0);
    let left = (rect.x + (rect.width - size) / 2.0).round();
    let top = (rect.y + (rect.height - size) / 2.0).round();
    Rect::new(left, top, size, size)
}

/// The square, from the box's corner, an icon of the box `rect` is drawn
/// in: as large as the box allows with strokes `line` thick
/// (`shapes::icon::boxed_size`), in its middle on whole pixels.
pub fn icon_square(rect: Rectangle, line: f32) -> Rect {
    let at = icon_at(rect, line);
    within(rect, (at.x, at.y, at.w))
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

impl TextMeasure for PixelMeasure<'_> {
    fn text(&self, text: &str, style: &TextStyle) -> Size {
        let width = self.text.try_borrow_mut().map_or(0.0, |mut system| {
            system.run_width(text, painter::face(style), style.size)
        });
        Size::new(width, style.size * style.line)
    }
}
