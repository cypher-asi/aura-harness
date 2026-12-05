//! The overview's frame, back to front: while it opens or closes, the
//! desktop in front as last painted, scaled from the whole area down to
//! its slot (zoom 0), and the row scaled with it so the slot it shrinks
//! into is where the desktop is (zoom 1); at rest a thumbnail (or a
//! numbered placeholder until there is one) per desktop with its number
//! under it, and the `+` card. Then, never scaled, the accent outline on
//! the desktop in front and the tab bar on top.
//!
//! The zooms are numbers of the scene ([`Zoom`]), not quads: a frame of
//! the motion copies the live desktop's quads as they are, and the GPU
//! scales them.

// Pixel positions become quad corners and alphas.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use super::super::Shell;
use super::layout::{Row, Spot};
use super::Overview;
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{fill, fill_round, Layers, Quad, Scene, Zoom};
use crate::shapes::icon::{boxed_size, icon_in, line_width};
use crate::tab_bar::{self, quads::outline, Bar};
use crate::text::{self, Align, Face, Label, Shaping, TextSystem, LABEL_LINE_EM};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::Icon;
use std::time::Instant;

/// What a frame of the overview is drawn from, besides the overview.
pub(super) struct Look<'a> {
    pub metrics: Metrics,
    pub palette: Palette,
    /// The part of the window under the tab bar
    pub area: Rectangle,
    /// The desktops' ids, left to right
    pub ids: &'a [u64],
    pub front: usize,
    /// How far open, 0 to 1
    pub open: f32,
    /// The slot the accent outline is on, between two while it glides
    pub at: f32,
}

impl Look<'_> {
    /// Whether the desktops are drawn scaled: while opening or closing.
    fn zoomed(&self) -> bool {
        self.open < 1.0
    }
}

impl Shell {
    /// Draw the overview's frame at `now` into its scene.
    pub(super) fn compose_overview(&mut self, now: Instant) {
        let mut ids = std::mem::take(&mut self.overview.ids);
        ids.clear();
        ids.extend(self.tabs.iter().map(|tab| tab.id));
        let look = Look {
            metrics: self.metrics,
            palette: self.palette,
            area: self.overview_area(),
            ids: &ids,
            front: self.tabs.front_index(),
            open: self.overview.openness(now),
            at: self.overview.glide.at(now),
        };
        let (overview, bar, live) = (&mut self.overview, &self.bar, self.painter.scene());
        let started_over = text::with(|text| overview.draw(&look, live, bar, text));
        self.overview.ids = ids;
        // The frame in front points at glyphs the atlas no longer has.
        self.dirty |= started_over;
    }
}

impl Overview {
    /// Draw the frame `look` describes over `live`, the desktop in front
    /// as last painted, with `bar` on top. Whether the atlas started over
    /// as the thumbnails went in.
    pub(super) fn draw(&mut self, look: &Look<'_>, live: &Scene, bar: &Bar, text: &mut TextSystem) -> bool {
        let started_over = self.thumbs.upload(text.atlas_mut(), self.row.thumb);
        let mut row = std::mem::take(&mut self.row_layers);
        let mut top = std::mem::take(&mut self.top_layers);
        row.clear();
        top.clear();
        self.scene
            .begin(live.width, live.height, rgba(backdrop(look.palette)));
        let zoom = self.zoom_of(look);
        if let Some(to) = zoom {
            self.live_zoom(look.area, to, live);
        }
        self.thumbnails(&mut row, look, text);
        new_card(
            &mut row,
            &self.row,
            self.hover == Some(Spot::New),
            look,
            text,
        );
        // At rest every quad is in one list, as it always was.
        let over_row = if zoom.is_some() { &mut top } else { &mut row };
        self.outlines(over_row, look);
        // The tab bar, on the page as ever, over the live frame's.
        let bar_height = tab_bar::height(&look.metrics);
        fill(
            &mut over_row.under,
            0.0,
            0.0,
            live.width as f32,
            bar_height,
            look.palette.bg,
        );
        bar.quads(text, over_row);
        let row_zoom = zoom.zip(self.anchor(look));
        let scene = &mut self.scene;
        let first = scene.quads.len();
        scene.quads.extend_from_slice(&row.under);
        scene.quads.extend_from_slice(&row.over);
        if let Some((to, anchor)) = row_zoom {
            let run = first..scene.quads.len();
            scene.zooms[1] = Some(Zoom::new(run, anchor, to, look.area));
        }
        scene.quads.extend_from_slice(&top.under);
        scene.quads.extend_from_slice(&top.over);
        (self.row_layers, self.top_layers) = (row, top);
        started_over
    }

    /// The front desktop's slot at the outline's place in the row.
    fn anchor(&self, look: &Look<'_>) -> Option<Rectangle> {
        let first = self.row.slots.first()?;
        Some(Rectangle {
            x: first.x + look.at * self.row.pitch,
            ..*first
        })
    }

    /// While opening or closing, where the desktop in front is drawn:
    /// `open` of the way from the whole area to its slot, on fractions
    /// of a pixel so it moves smoothly.
    fn zoom_of(&self, look: &Look<'_>) -> Option<Rectangle> {
        let anchor = self.anchor(look)?;
        look.zoomed()
            .then(|| mix_rect(look.area, anchor, look.open.clamp(0.0, 1.0)))
    }

    /// The desktop in front as last painted, its page and its quads,
    /// drawn from `area` into `to` and cut to it.
    fn live_zoom(&mut self, area: Rectangle, to: Rectangle, live: &Scene) {
        let scene = &mut self.scene;
        scene.picture.clone_from(&live.picture);
        let first = scene.quads.len();
        let (width, height) = (live.width as f32, live.height as f32);
        // The page is the live frame's clear color, not a quad.
        scene
            .quads
            .extend(Quad::solid(0.0, 0.0, width, height, live.background));
        scene.quads.extend_from_slice(&live.quads);
        scene.zooms[0] = Some(Zoom::new(first..scene.quads.len(), area, to, to));
    }

    /// A thumbnail per desktop, or its placeholder, and its number. While
    /// zoomed the desktop in front is the live one instead.
    fn thumbnails(&self, out: &mut Layers, look: &Look<'_>, text: &mut TextSystem) {
        let alpha = (look.open * 255.0).round() as u8;
        let generation = text.atlas().generation();
        for (index, (slot, id)) in self.row.slots.iter().zip(look.ids).enumerate() {
            if !(look.zoomed() && index == look.front) {
                let at = (slot.x.round() as i32, slot.y.round() as i32);
                match self.thumbs.quad(*id, self.row.thumb, at, alpha, generation) {
                    Some(quad) => out.under.push(quad),
                    None => placeholder(out, *slot, (index, look), text),
                }
            }
            number(out, *slot, &self.row, (index, look), text);
        }
    }

    /// The accent outline round the desktop in front, from the whole
    /// area while closed to its slot while open, and a faint one round
    /// the desktop under the pointer.
    fn outlines(&self, out: &mut Layers, look: &Look<'_>) {
        let line = line_width(&look.metrics);
        let ring = (2.0 * line).max(2.0);
        if let Some(Spot::Desktop(index)) = self.hover.filter(|_| look.open >= 1.0) {
            if let Some(slot) = self.row.slots.get(index).filter(|_| index != look.front) {
                outline(
                    &mut out.under,
                    grow(*slot, ring + line),
                    look.palette.muted,
                    line,
                );
            }
        }
        let Some(slot) = self.anchor(look) else {
            return;
        };
        let target = grow(slot, ring + line);
        let rect = mix_rect(look.area, target, look.open);
        outline(&mut out.under, snap(rect), look.palette.accent, ring);
    }
}

/// The backdrop behind the row: the page, toward the front tab's fill.
fn backdrop(palette: Palette) -> Color {
    palette.bg.mix(palette.selection, 0.6)
}

/// A desktop with no thumbnail yet: a card of the page's color with its
/// number large in the middle.
fn placeholder(
    out: &mut Layers,
    slot: Rectangle,
    (index, look): (usize, &Look<'_>),
    text: &mut TextSystem,
) {
    let palette = look.palette;
    let (x, y, w, h) = (slot.x, slot.y, slot.width, slot.height);
    fill_round(
        &mut out.under,
        x,
        y,
        w,
        h,
        faded(palette.bg, look.open),
        ICON_BUTTON_RADIUS,
    );
    let mut digits = [0; 20];
    let label = decimal(index + 1, &mut digits);
    let size = (tab_bar::label_size(&look.metrics) * 2.0).round();
    write(
        out,
        text,
        (label, size),
        Point::new(slot.center_x(), slot.center_y()),
        faded(palette.muted, look.open),
    );
}

/// The desktop's number under its slot: the front one's in the page's
/// ink, the others muted.
fn number(
    out: &mut Layers,
    slot: Rectangle,
    row: &Row,
    (index, look): (usize, &Look<'_>),
    text: &mut TextSystem,
) {
    let palette = look.palette;
    let ink = if index == look.front {
        palette.fg
    } else {
        palette.muted
    };
    let mut digits = [0; 20];
    let label = decimal(index + 1, &mut digits);
    let at = Point::new(
        slot.center_x(),
        slot.y + slot.height + row.label / 2.0 + 2.0,
    );
    let size = tab_bar::label_size(&look.metrics);
    write(out, text, (label, size), at, faded(ink, look.open));
}

/// The `+` card that adds a desktop, lit while the pointer is over it.
fn new_card(out: &mut Layers, row: &Row, lit: bool, look: &Look<'_>, text: &mut TextSystem) {
    let palette = look.palette;
    let rect = row.new;
    let card = if lit { palette.hover } else { palette.bg };
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    fill_round(
        &mut out.under,
        x,
        y,
        w,
        h,
        faded(card, look.open),
        ICON_BUTTON_RADIUS,
    );
    let ink = faded(if lit { palette.fg } else { palette.muted }, look.open);
    let line = line_width(&look.metrics);
    let size = boxed_size(rect, line);
    icon_in(
        &mut out.under,
        text.atlas_mut(),
        Icon::Add,
        rect,
        size,
        rgba(ink),
    );
}

/// `label` at `size`, centred on `at`, in `ink`.
fn write(
    out: &mut Layers,
    text: &mut TextSystem,
    (label, size): (&str, f32),
    at: Point,
    ink: Color,
) {
    let label = Label {
        text: label,
        face: Face::mono(false),
        size,
        line_height: size * LABEL_LINE_EM,
        shaping: Shaping::Advanced,
        align: Align::Center,
        middle: true,
        color: rgba(ink),
        on_row: false,
    };
    text.write(&mut out.over, &label, at);
}

/// `color` as opaque as the overview is open.
fn faded(mut color: Color, open: f32) -> Color {
    color.a *= open.clamp(0.0, 1.0);
    color
}

/// `rect` grown by `by` on every side.
fn grow(rect: Rectangle, by: f32) -> Rectangle {
    Rectangle::new(
        Point::new(rect.x - by, rect.y - by),
        Size::new(rect.width + 2.0 * by, rect.height + 2.0 * by),
    )
}

/// The rectangle `t` of the way from `from` to `to`.
fn mix_rect(from: Rectangle, to: Rectangle, t: f32) -> Rectangle {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rectangle {
        x: mix(from.x, to.x),
        y: mix(from.y, to.y),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
    }
}

/// `rect` on whole pixels.
fn snap(rect: Rectangle) -> Rectangle {
    let (left, top) = (rect.x.round(), rect.y.round());
    Rectangle {
        x: left,
        y: top,
        width: (rect.x + rect.width).round() - left,
        height: (rect.y + rect.height).round() - top,
    }
}

/// `n` in decimal, written into the end of `digits`, which a `usize`
/// always fits.
fn decimal(n: usize, digits: &mut [u8; 20]) -> &str {
    let mut at = digits.len();
    let mut left = n;
    loop {
        at -= 1;
        digits[at] = b'0' + (left % 10) as u8;
        left /= 10;
        if left == 0 {
            break;
        }
    }
    std::str::from_utf8(&digits[at..]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::decimal;

    #[test]
    fn numbers_are_written_in_decimal_without_allocating() {
        let mut digits = [0; 20];
        assert_eq!(decimal(0, &mut digits), "0");
        assert_eq!(decimal(7, &mut digits), "7");
        assert_eq!(decimal(10, &mut digits), "10");
        assert_eq!(decimal(usize::MAX, &mut digits), usize::MAX.to_string());
    }
}
