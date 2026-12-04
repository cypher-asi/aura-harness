//! The tab bar as quads.

use super::{label_size, unit, Bar, Hit, Status, Title, BRAND, CONTROLS};
use crate::geom::{rgba, Color, Point, Rectangle};
use crate::grid::Palette;
use crate::scene::{fill, fill_round, Layers, Quad};
use crate::shapes::icon::{boxed_size, icon_in, line_width};
use crate::shapes::{self, LineCap, LineJoin, Outline};
use crate::text::{Align, Face, Label, ShapeKey, Shaping, TextSystem, LABEL_LINE_EM};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::Icon;
use unicode_width::UnicodeWidthStr;

/// The panels' close box cross among the shapes in the atlas: past the
/// last character.
const CROSS: u32 = 0x0011_0000;

/// What every section of the bar is drawn with.
struct Pen {
    palette: Palette,
    /// Stroke thickness, and the front tab's accent border's
    /// ([`line_width`], shared with the panel bars' channel tabs)
    line: f32,
    /// Advance of one label character
    unit: f32,
    /// How far the glyphs in the boxes reach from their middles
    arm: f32,
    plain: Label<'static>,
}

/// `icon` in the middle of the box `rect`.
fn boxed_icon(
    icon: Icon,
    rect: Rectangle,
    pen: &Pen,
    color: [u8; 4],
    (text, out): (&mut TextSystem, &mut Layers),
) {
    let size = boxed_size(rect, pen.line);
    icon_in(&mut out.under, text.atlas_mut(), icon, rect, size, color);
}

/// The middle of `rect`.
fn middle(rect: &Rectangle) -> Point {
    Point::new(rect.center_x(), rect.center_y())
}

/// The round accent dot in the top right corner of the tab at `rect`
/// that says one of its agents works: a sixth of the box's height across,
/// at least two strokes, a stroke in from the corner.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn busy_dot(out: &mut Vec<Quad>, rect: Rectangle, pen: &Pen) {
    let side = (rect.height / 6.0).round().max(2.0 * pen.line);
    let x = rect.x + rect.width - pen.line - side;
    let y = rect.y + pen.line;
    // Half of a few pixels: well inside a `u8`, and never negative.
    let radius = (side / 2.0) as u8;
    fill_round(out, x, y, side, side, pen.palette.accent, radius);
}

impl Bar {
    /// The bar's quads, from the top of the window.
    pub fn quads(&self, text: &mut TextSystem, out: &mut Layers) {
        let Some(model) = &self.model else {
            return;
        };
        let size = label_size(&model.metrics);
        let unit = unit(&model.metrics);
        let pen = Pen {
            palette: model.palette,
            line: line_width(&model.metrics),
            unit,
            arm: (unit * 0.55).round(),
            plain: Label {
                text: "",
                face: Face::mono(false),
                size,
                line_height: size * LABEL_LINE_EM,
                shaping: Shaping::Advanced,
                align: Align::Center,
                middle: true,
                color: [0; 4],
                on_row: false,
            },
        };
        let brand = Label {
            text: BRAND,
            align: Align::Left,
            color: rgba(pen.palette.fg),
            ..pen.plain
        };
        text.write(&mut out.over, &brand, self.layout.brand);
        self.tabs_quads(&pen, text, out);
        self.overview_quads(&pen, out);
        self.plus_quads(&pen, text, out);
        if let Some(title) = &self.layout.title {
            title_quads(&pen, title, text, out);
        }
        if let Some(status) = &self.layout.status {
            status_quads(&pen, status, text, out);
        }
        self.side_toggle_quads(&pen, text, out);
        self.controls_quads(&pen, text, out);
    }

    /// The tabs' boxes and labels: the one in front filled with the
    /// accent border along its bottom, as thick as the channel tabs'
    /// ([`line_width`]); no other tab has a border, under the pointer or
    /// not. A tab one of whose agents works shows a round accent dot in
    /// its top right corner instead, so it never reads as the one in front.
    fn tabs_quads(&self, pen: &Pen, text: &mut TextSystem, out: &mut Layers) {
        let Some(model) = &self.model else {
            return;
        };
        let palette = pen.palette;
        for (index, (rect, item)) in self.layout.tabs.iter().zip(&model.items).enumerate() {
            let ink = if index == model.front {
                let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
                fill(&mut out.under, x, y, w, h, palette.selection);
                fill(
                    &mut out.under,
                    x,
                    y + h - pen.line,
                    w,
                    pen.line,
                    palette.accent,
                );
                palette.fg
            } else {
                self.hover_fill(pen, (Hit::Tab(index), 0), *rect, out)
            };
            let label = Label {
                text: &item.label,
                color: rgba(ink),
                ..pen.plain
            };
            text.write(&mut out.over, &label, middle(rect));
            if item.busy {
                busy_dot(&mut out.under, *rect, pen);
            }
        }
    }

    /// Fill `rect` while `hit` is under the pointer, its corners rounded
    /// to `radius`, and give the ink of what is drawn in it: brighter
    /// then. The icon boxes are rounded to [`ICON_BUTTON_RADIUS`]; the
    /// numbered tabs stay square, like the filled one in front.
    fn hover_fill(
        &self,
        pen: &Pen,
        (hit, radius): (Hit, u8),
        rect: Rectangle,
        out: &mut Layers,
    ) -> Color {
        if self.hover != Some(hit) {
            return pen.palette.muted;
        }
        let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
        fill_round(&mut out.under, x, y, w, h, pen.palette.hover, radius);
        pen.palette.fg
    }

    /// The overview box: four outlined squares in a grid, filled as the
    /// front tab is while the overview is open.
    fn overview_quads(&self, pen: &Pen, out: &mut Layers) {
        let rect = self.layout.overview;
        let open = self.model.as_ref().is_some_and(|model| model.overview);
        let ink = if open {
            let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
            let fill = pen.palette.selection;
            fill_round(&mut out.under, x, y, w, h, fill, ICON_BUTTON_RADIUS);
            pen.palette.fg
        } else {
            self.hover_fill(pen, (Hit::Overview, ICON_BUTTON_RADIUS), rect, out)
        };
        grid_glyph(
            &mut out.under,
            rect,
            boxed_size(rect, pen.line),
            (ink, pen.line),
        );
    }

    /// The `+` box that opens a tab, with Carbon's plus.
    fn plus_quads(&self, pen: &Pen, text: &mut TextSystem, out: &mut Layers) {
        let rect = self.layout.plus;
        let ink = self.hover_fill(pen, (Hit::New, ICON_BUTTON_RADIUS), rect, out);
        boxed_icon(Icon::Add, rect, pen, rgba(ink), (text, out));
    }

    /// The menu box that hides or shows the right column.
    fn side_toggle_quads(&self, pen: &Pen, text: &mut TextSystem, out: &mut Layers) {
        let rect = self.layout.side_toggle;
        let ink = self.hover_fill(pen, (Hit::SideToggle, ICON_BUTTON_RADIUS), rect, out);
        boxed_icon(Icon::Menu, rect, pen, rgba(ink), (text, out));
    }

    /// The window's minimize, maximize and power boxes.
    fn controls_quads(&self, pen: &Pen, text: &mut TextSystem, out: &mut Layers) {
        let (line, arm) = (pen.line, pen.arm);
        for (rect, control) in self.layout.controls.iter().zip(CONTROLS) {
            let ink = self.hover_fill(pen, (control, ICON_BUTTON_RADIUS), *rect, out);
            let (cx, cy) = (rect.center_x().round(), rect.center_y().round());
            match control {
                Hit::Minimize => fill(
                    &mut out.under,
                    cx - arm,
                    cy + arm - line,
                    2.0 * arm + line,
                    line,
                    ink,
                ),
                Hit::Maximize => {
                    let side = 2.0 * arm + line;
                    let square = Rectangle {
                        x: cx - arm,
                        y: cy - arm,
                        width: side,
                        height: side,
                    };
                    outline(&mut out.under, square, ink, line);
                }
                Hit::Power => boxed_icon(Icon::Power, *rect, pen, rgba(ink), (text, out)),
                // Not window boxes: `CONTROLS` holds none of these.
                Hit::Tab(_) | Hit::Overview | Hit::New | Hit::SideToggle => {}
            }
        }
    }
}

/// The title's text, with no box around it.
fn title_quads(pen: &Pen, title: &Title, text: &mut TextSystem, out: &mut Layers) {
    let palette = pen.palette;
    if !title.text.is_empty() {
        let ink = palette.fg.mix(palette.muted, 0.4);
        let at = Point::new(title.center, title.rect.center_y());
        let label = Label {
            text: &title.text,
            color: rgba(ink),
            ..pen.plain
        };
        text.write(&mut out.over, &label, at);
    }
}

/// The status's runs, each in its color, one after another.
fn status_quads(pen: &Pen, status: &Status, text: &mut TextSystem, out: &mut Layers) {
    let mut at = status.at;
    for (run, color) in &status.runs {
        let label = Label {
            text: run,
            align: Align::Left,
            color: rgba(*color),
            ..pen.plain
        };
        text.write(&mut out.over, &label, at);
        at.x += run.width() as f32 * pen.unit;
    }
}

/// An `×` centered on `middle`, `arm` pixels to each end, strokes `line`
/// pixels thick: two strokes corner to corner. One drawing serves every
/// place with the same offset from whole pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn cross(text: &mut TextSystem, out: &mut Layers, middle: Point, size: (f32, f32), ink: Color) {
    let (arm, line) = size;
    let width = line * 1.25;
    let reach = 2.0 * arm;
    let pad = width.ceil() + 1.0;
    let corner = Point::new(middle.x - arm - pad, middle.y - arm - pad);
    let (left, top) = (corner.x.floor(), corner.y.floor());
    let (dx, dy) = (corner.x - left, corner.y - top);
    let key = ShapeKey {
        shape: CROSS,
        width: arm.to_bits(),
        height: line.to_bits(),
        phase: [shapes::phase(corner.x), shapes::phase(corner.y)],
    };
    let side = (reach + 2.0 * pad).ceil() as u32 + 1;
    let atlas = text.atlas_mut();
    shapes::stamp(
        &mut out.under,
        atlas,
        key,
        (left as i32, top as i32),
        (side, side),
        rgba(ink),
        |pen| {
            let (near, far) = (pad, pad + reach);
            for (from, to) in [(near, far), (far, near)] {
                let stroke = Outline::line(
                    Point::new(near + dx, from + dy),
                    Point::new(far + dx, to + dy),
                );
                pen.stroke(stroke, width, LineCap::Butt, LineJoin::Miter);
            }
        },
    );
}

/// Two by two outlined squares, about three quarters of `size` across
/// in all, in the middle of `rect`: the overview box's glyph.
fn grid_glyph(out: &mut Vec<Quad>, rect: Rectangle, size: f32, (ink, line): (Color, f32)) {
    let gap = (2.0 * line).max(2.0);
    let side = ((size * 0.75 - gap) / 2.0).round().max(2.0 * line + 1.0);
    let whole = 2.0 * side + gap;
    let left = (rect.center_x() - whole / 2.0).round();
    let top = (rect.center_y() - whole / 2.0).round();
    for (col, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let square = Rectangle {
            x: left + col * (side + gap),
            y: top + row * (side + gap),
            width: side,
            height: side,
        };
        outline(out, square, ink, line);
    }
}

/// A box outline `line` pixels thick, on whole pixels inside `rect`.
pub fn outline(out: &mut Vec<Quad>, rect: Rectangle, color: Color, line: f32) {
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    fill(out, x, y, w, line, color);
    fill(out, x, y + h - line, w, line, color);
    fill(out, x, y, line, h, color);
    fill(out, x + w - line, y, line, h, color);
}
