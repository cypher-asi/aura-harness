//! The overview's frame, back to front: while it opens or closes, the
//! desktop in front as last painted, scaled from the whole area down to
//! its slot (zoom 0), and the row scaled with it so the slot it shrinks
//! into is where the desktop is (zoom 1); at rest a thumbnail (or a
//! numbered placeholder until there is one) per desktop with its number
//! under it, and the `+` card. Then, never scaled, the accent outline on
//! the desktop in front and the tab bar on top.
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
use super::{view, Overview};
use crate::geom::{rgba, Color, Rectangle};
use crate::grid::{Metrics, Palette};
use crate::scene::{Quad, Scene, Zoom};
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
    /// The slot the accent outline is on, between two while it glides
    pub at: f32,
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
            at: self.overview.glide_at(now),
        };
        let (overview, bar, live) = (&mut self.overview, &self.bar, self.painter.scene());
        let started_over = text::with(|text| overview.draw(&look, live, bar, text));
        self.overview.ids = ids;
        // The frame in front points at glyphs the atlas no longer has.
        self.dirty |= started_over;
    }
}

/// The thumbnails, by desktop id, as the row draws them: each laid out
/// at its slot, in the atlas's generation `generation`.
struct ThumbImages<'a> {
    thumbs: &'a Thumbs,
    size: (u32, u32),
    generation: u64,
}

impl ThumbImages<'_> {
    fn quad_at(&self, id: u64, (x, y): (f32, f32)) -> Option<Quad> {
        let at = (x.round() as i32, y.round() as i32);
        (self.thumbs).quad(id, self.size, at, u8::MAX, self.generation)
    }
}

impl Images for ThumbImages<'_> {
    fn quad(&mut self, id: u64, rect: zui::Rect) -> Option<Quad> {
        self.quad_at(id, (rect.x, rect.y))
    }
}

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
        let window = zui::Rect::new(0.0, 0.0, live.width as f32, live.height as f32);
        let colors = (&look.palette, &look.metrics);
        let mut images = ThumbImages {
            thumbs: &self.thumbs,
            size: self.row.thumb,
            generation: text.atlas().generation(),
        };
        let thumbed = |id: u64| images.quad_at(id, (0.0, 0.0)).is_some();
        let row_view = view::row(look, &self.row, self.hover, &thumbed);
        draw_with(&row_view, window, colors, (text, &mut images), &mut row);
        // At rest every quad is in one list, as it always was.
        let over_row = if zoom.is_some() { &mut top } else { &mut row };
        let hover = (&self.row, self.hover);
        let top_view = view::top(look, hover, self.anchor(look), window.w);
        // The tab bar, on the page as ever, over the live frame's.
        draw(&top_view, window, colors, text, over_row);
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

/// The backdrop behind the row: the page, toward the front tab's fill.
fn backdrop(palette: Palette) -> Color {
    palette.bg.mix(palette.selection, 0.6)
}
