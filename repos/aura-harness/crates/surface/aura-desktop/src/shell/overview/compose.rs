//! The overview's frame, back to front: while it opens or closes, the
//! desktop in front as last painted under a backdrop fading in; then a
//! thumbnail (or a numbered placeholder until there is one) per
//! desktop with its number under it, the `+` card, the accent outline
//! on the desktop in front, and the tab bar on top.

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
use crate::scene::{fill, fill_round, Layers, Scene};
use crate::shapes::icon::{boxed_size, icon_in, line_width};
use crate::tab_bar::{self, quads::outline, Bar};
use crate::text::{self, Align, Face, Label, Shaping, TextSystem, LABEL_LINE_EM};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::Icon;
use std::time::Instant;

/// What a frame of the overview is drawn from, besides the overview.
struct Look<'a> {
    metrics: Metrics,
    palette: Palette,
    /// The part of the window under the tab bar
    area: Rectangle,
    /// The desktops' ids, left to right
    ids: &'a [u64],
    front: usize,
    /// How far open, 0 to 1
    open: f32,
    /// The slot the accent outline is on, between two while it glides
    at: f32,
}

impl Shell {
    /// Draw the overview's frame at `now` into its scene.
    pub(super) fn compose_overview(&mut self, now: Instant) {
        let ids: Vec<u64> = self.tabs.iter().map(|tab| tab.id).collect();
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
        // The frame in front points at glyphs the atlas no longer has.
        self.dirty |= started_over;
    }
}

impl Overview {
    /// Draw the frame `look` describes over `live`, the desktop in front
    /// as last painted, with `bar` on top. Whether the atlas started over
    /// as the thumbnails went in.
    fn draw(&mut self, look: &Look<'_>, live: &Scene, bar: &Bar, text: &mut TextSystem) -> bool {
        let started_over = self.thumbs.upload(text.atlas_mut(), self.row.thumb);
        let mut out = Layers::default();
        let backdrop = backdrop(look.palette);
        let scene = &mut self.scene;
        scene.begin(live.width, live.height, rgba(backdrop));
        let fading = look.open < 1.0;
        if fading {
            scene.background = live.background;
            scene.picture.clone_from(&live.picture);
            scene.quads.extend_from_slice(&live.quads);
            let mut veil = backdrop;
            veil.a = look.open;
            let area = look.area;
            fill(
                &mut scene.quads,
                area.x,
                area.y,
                area.width,
                area.height,
                veil,
            );
        }
        self.thumbnails(&mut out, look, text);
        new_card(
            &mut out,
            &self.row,
            self.hover == Some(Spot::New),
            look,
            text,
        );
        self.outlines(&mut out, look);
        // The tab bar, on the page as ever, over the live frame's.
        let bar_height = tab_bar::height(&look.metrics);
        fill(
            &mut out.under,
            0.0,
            0.0,
            live.width as f32,
            bar_height,
            look.palette.bg,
        );
        bar.quads(text, &mut out);
        let scene = &mut self.scene;
        scene.quads.extend_from_slice(&out.under);
        scene.quads.extend_from_slice(&out.over);
        started_over
    }

    /// A thumbnail per desktop, or its placeholder, and its number.
    fn thumbnails(&self, out: &mut Layers, look: &Look<'_>, text: &mut TextSystem) {
        let alpha = (look.open * 255.0).round() as u8;
        let generation = text.atlas().generation();
        for (index, (slot, id)) in self.row.slots.iter().zip(look.ids).enumerate() {
            let at = (slot.x.round() as i32, slot.y.round() as i32);
            match self.thumbs.quad(*id, self.row.thumb, at, alpha, generation) {
                Some(quad) => out.under.push(quad),
                None => placeholder(out, *slot, (index, look), text),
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
        let Some(first) = self.row.slots.first() else {
            return;
        };
        let slot = Rectangle {
            x: first.x + look.at * self.row.pitch,
            ..*first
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
    let label = (index + 1).to_string();
    let size = (tab_bar::label_size(&look.metrics) * 2.0).round();
    write(
        out,
        text,
        (&label, size),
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
    let label = (index + 1).to_string();
    let at = Point::new(
        slot.center_x(),
        slot.y + slot.height + row.label / 2.0 + 2.0,
    );
    let size = tab_bar::label_size(&look.metrics);
    write(out, text, (&label, size), at, faded(ink, look.open));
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
