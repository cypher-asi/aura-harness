//! The overview's frame, back to front: while it opens or closes, the
//! desktop in front as last painted, scaled from the whole area down to
//! its slot (zoom 0), and the row scaled with it so the slot it shrinks
//! into is where the desktop is (zoom 1); at rest a thumbnail (or a
//! numbered placeholder until there is one) per desktop with its number
//! under it, and the `+` card. Then, never scaled, the hover ring and
//! the tab bar on top.
//!
//! A slot shows its desktop's thumbnail as one quad when the thumbnail
//! is the slot's size. The two slots the large size glides between are
//! sizes no thumbnail is kept at: at rest the zooms are free, so each of
//! those is its thumbnail scaled into the slot on a zoom of its own
//! (the larger one when it has it). A slot with nothing to show at its
//! size otherwise, as during the zoom, shows its placeholder.
//!
//! The row and what is over it are the overview's views ([`view`]),
//! painted through zui; here they are put in the scene. The zooms are
//! numbers of the scene ([`Zoom`]), not quads: a frame of the motion
//! copies the live desktop's quads as they are, and the GPU scales them.

// Pixel positions become quad corners.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use super::super::Shell;
use super::cache::Thumbs;
use super::view::{self, Shown};
use super::Overview;
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Quad, Scene, Zoom, MOST_ZOOMS};
use crate::tab_bar::Bar;
use crate::text::{self, TextSystem};
use crate::zui_paint::{draw, draw_with, Images};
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
}

impl Look<'_> {
    /// Whether the desktops are drawn scaled: while opening or closing.
    pub fn zoomed(&self) -> bool {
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
        };
        let (overview, bar, live) = (&mut self.overview, &self.bar, self.painter.scene());
        let started_over = text::with(|text| overview.draw(&look, live, bar, text));
        self.overview.ids = ids;
        // The frame in front points at glyphs the atlas no longer has.
        self.dirty |= started_over;
    }
}

/// The thumbnails, by desktop id, as the row draws them: each at its
/// slot, at the slot's size, in the atlas's generation `generation`.
struct ThumbImages<'a> {
    thumbs: &'a Thumbs,
    generation: u64,
}

impl Images for ThumbImages<'_> {
    fn quad(&mut self, id: u64, rect: zui::Rect) -> Option<Quad> {
        let size = (rect.w.round() as u32, rect.h.round() as u32);
        let at = (rect.x.round() as i32, rect.y.round() as i32);
        self.thumbs.quad(id, size, at, self.generation)
    }
}

/// A thumbnail scaled into its slot: the quad, at the slot's corner at
/// its own size, and the slot.
type Scaled = (Quad, Rectangle);

impl Overview {
    /// Draw the frame `look` describes over `live`, the desktop in front
    /// as last painted, with `bar` on top. Whether the atlas started over
    /// as the thumbnails went in.
    pub(super) fn draw(
        &mut self,
        look: &Look<'_>,
        live: &Scene,
        bar: &Bar,
        text: &mut TextSystem,
    ) -> bool {
        let sizes = (self.row.thumb, self.row.front_thumb);
        let started_over = self.thumbs.upload(text.atlas_mut(), sizes);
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
        let generation = text.atlas().generation();
        let scaled = self.choose_shown(look, generation);
        let window = zui::Rect::new(0.0, 0.0, live.width as f32, live.height as f32);
        let colors = (&look.palette, &look.metrics);
        let mut images = ThumbImages {
            thumbs: &self.thumbs,
            generation,
        };
        let row_view = view::row(look, &self.row, self.hover, &self.shown);
        draw_with(&row_view, window, colors, (text, &mut images), &mut row);
        let top_view = view::top(look, (&self.row, self.hover), window.w);
        // The tab bar, on the page as ever, over the live frame's.
        draw(&top_view, window, colors, text, &mut top);
        bar.quads(text, &mut top);
        let row_zoom = zoom.zip(self.row.anchor(look.front));
        let scene = &mut self.scene;
        let first = scene.quads.len();
        scene.quads.extend_from_slice(&row.under);
        scene.quads.extend_from_slice(&row.over);
        if let Some((to, anchor)) = row_zoom {
            let run = first..scene.quads.len();
            scene.zooms[1] = Some(Zoom::new(run, anchor, to, look.area));
        }
        for (zoom, (quad, slot)) in scene.zooms.iter_mut().zip(scaled) {
            *zoom = Some(scale_into(&mut scene.quads, quad, slot));
        }
        scene.quads.extend_from_slice(&top.under);
        scene.quads.extend_from_slice(&top.over);
        (self.row_layers, self.top_layers) = (row, top);
        started_over
    }

    /// How each desktop's slot shows it, into [`Overview::shown`], and
    /// the thumbnails to scale into theirs: at most one a zoom, and only
    /// while nothing else is zoomed.
    fn choose_shown(&mut self, look: &Look<'_>, generation: u64) -> Vec<Scaled> {
        let mut scaled = Vec::new();
        self.shown.clear();
        for (slot, id) in self.row.slots.iter().zip(look.ids) {
            let size = (slot.width as u32, slot.height as u32);
            let at = (slot.x as i32, slot.y as i32);
            let shown = if self.thumbs.quad(*id, size, at, generation).is_some() {
                Shown::Thumbnail
            } else if let Some(quad) = self
                .thumbs
                .scalable(*id, generation)
                .filter(|_| !look.zoomed() && scaled.len() < MOST_ZOOMS)
            {
                scaled.push((
                    Quad {
                        x: at.0,
                        y: at.1,
                        ..quad
                    },
                    *slot,
                ));
                Shown::Scaled
            } else {
                Shown::Placeholder
            };
            self.shown.push(shown);
        }
        scaled
    }

    /// While opening or closing, where the desktop in front is drawn:
    /// `open` of the way from the whole area to its slot, on fractions
    /// of a pixel so it moves smoothly.
    fn zoom_of(&self, look: &Look<'_>) -> Option<Rectangle> {
        let anchor = self.row.anchor(look.front)?;
        look.zoomed()
            .then(|| view::mix_rect(look.area, anchor, look.open.clamp(0.0, 1.0)))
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
}

/// Put `quad`, a thumbnail at its own size, in `quads`, and the zoom
/// that draws it into `slot`, cut to it.
fn scale_into(quads: &mut Vec<Quad>, quad: Quad, slot: Rectangle) -> Zoom {
    let first = quads.len();
    quads.push(quad);
    let laid = Rectangle::new(
        Point::new(quad.x as f32, quad.y as f32),
        Size::new(quad.w as f32, quad.h as f32),
    );
    Zoom::new(first..first + 1, laid, slot, slot)
}

/// The backdrop behind the row: the page, toward the front tab's fill.
pub(super) fn backdrop(palette: Palette) -> Color {
    palette.bg.mix(palette.selection, 0.6)
}
