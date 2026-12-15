//! The overview: the window zoomed out to a row of every desktop (every
//! tab of the tab bar), as an OS's activities view shows its workspaces.
//! `docs/desktop-overview.md` has the whole design; in short:
//!
//! - The box left of the tab bar's `+` opens and closes it ([`Hit::Overview`](crate::tab_bar::Hit)),
//!   and so does Esc or Enter once open.
//! - One row of thumbnails, centred under the tab bar ([`layout`]), a
//!   narrower `+` card at its end that adds a desktop. The desktop in
//!   front is drawn [`FRONT_SCALE`](layout::FRONT_SCALE) times the size of
//!   the others, with no outline round it. The row scrolls to keep it in
//!   view when it doesn't fit.
//! - The selection *is* the tab in front: arrows, Home and End, a swipe
//!   or the wheel, and dragging the row switch desktops at once, with the
//!   overview left open; the large size glides to the new one, the two
//!   desktops trading size, on the fold's motion ([`FOLD_MOTION`], 150 ms
//!   eased out, quick to answer a key held down). A click on a thumbnail
//!   (or a digit) switches and closes.
//! - Opening and closing are a zui [`Presence`] on [`ZOOM_MOTION`]:
//!   350 ms, cubic ease-in-out, the same both ways. Opening scales the
//!   live desktop down from the whole area into its slot while the row
//!   of the others scales in around it and fades in, which is the zoom;
//!   closing scales the desktop picked back up out of the slot it is
//!   drawn in. It is slower than the fold, about what an OS's overview
//!   takes, because the whole window moves: eased in and out, it starts
//!   and lands gently rather than snapping away on its first frame.
//!   Turning round midway goes back from where it got to.
//!
//! It is cheap because nothing is drawn at full size per frame. Each
//! thumbnail is a small picture kept in the atlas ([`cache`]), shrunk
//! from a frame's quads on the CPU ([`thumb`]) and drawn as one quad.
//! The desktop in front is shrunk from the frame the window painted
//! anyway, at most every [`FRONT_EVERY`]; one behind is rendered and
//! painted offscreen ([`shot`]), one a frame, once the overview has
//! opened, and again only when its UI changed, at most every
//! [`BACK_EVERY`]. A frame of the open overview is the backdrop, a quad
//! per thumbnail, the labels and the tab bar; the two desktops a glide
//! is between are their thumbnails scaled by the GPU. A frame of the
//! zoom is the live desktop's quads as painted and the row's, scaled by
//! the GPU from two [`Zoom`](crate::scene::Zoom)s of the scene
//! ([`compose`]): no quad is laid out, shaped or shrunk for it.
//!
//! It is a zui component of the app: this module and [`layout`] are its
//! logic, [`view`] its node trees and [`style`] its look; [`compose`]
//! puts the scene together from what they paint.

mod cache;
mod compose;
mod input;
mod layout;
mod shot;
pub(crate) mod style;
mod thumb;
mod view;

#[cfg(test)]
mod tests;

use super::Shell;
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Layers, Scene};
use aura_ui::design::FOLD_MOTION;
use layout::{Row, Spot};
use std::time::{Duration, Instant};
use zui::motion::{Easing, MotionSpec, Phase, Presence};
use zui::Transition;

/// The zoom's motion, opening and closing alike: 350 ms on cubic
/// ease-in-out. See the module's docs for why.
pub(super) const ZOOM_MOTION: MotionSpec =
    MotionSpec::new(Duration::from_millis(350), Easing::CubicInOut);

/// Most often the thumbnail of the desktop in front is shrunk again
/// while it changes.
const FRONT_EVERY: Duration = Duration::from_millis(100);
/// Most often a desktop behind is rendered offscreen again while it
/// changes.
const BACK_EVERY: Duration = Duration::from_secs(1);

/// A press of the left button in the overview.
#[derive(Debug, Clone, Copy)]
struct Press {
    from: Point,
    /// What it went down on
    spot: Option<Spot>,
    /// Pixels pulled sideways and not yet spent on a step
    pulled: f32,
    last: f32,
    /// It went far enough to drag rather than click
    moved: bool,
}

/// The overview's state, its thumbnails and the scene it draws.
pub struct Overview {
    /// Its opening and closing
    presence: Presence,
    /// Whether it is on screen: open, or closing until [`Self::settle`]
    /// finds the closing over
    visible: bool,
    /// The desktop drawn large, gliding from one desktop to another: its
    /// index, fractional on the way
    glide: Transition<f32>,
    row: Row,
    /// The pointer, in the window, while it is under the tab bar
    pointer: Option<Point>,
    hover: Option<Spot>,
    press: Option<Press>,
    /// Touchpad pixels of a swipe not yet spent on a step
    swiped: f32,
    /// Until when the rest of a swipe that stepped is let go by
    swipe_spent: Option<Instant>,
    thumbs: cache::Thumbs,
    shot: shot::Shot,
    scene: Scene,
    /// The desktops' ids, gathered again each frame into the same room
    ids: Vec<u64>,
    /// How each desktop's slot shows it, chosen each frame into the
    /// same room
    shown: Vec<view::Shown>,
    /// The row's quads and those over it, built each frame into the
    /// same room
    row_layers: Layers,
    top_layers: Layers,
    /// Whether the overview wants a frame though the window is not
    /// dirty: it moves, or a thumbnail is due
    pub(super) moving: bool,
}

impl Default for Overview {
    fn default() -> Self {
        Self {
            presence: Presence::hidden(ZOOM_MOTION),
            visible: false,
            glide: Transition::settled(0.0, FOLD_MOTION),
            row: Row::default(),
            pointer: None,
            hover: None,
            press: None,
            swiped: 0.0,
            swipe_spent: None,
            thumbs: cache::Thumbs::default(),
            shot: shot::Shot::default(),
            scene: Scene::default(),
            ids: Vec::new(),
            shown: Vec::new(),
            row_layers: Layers::default(),
            top_layers: Layers::default(),
            moving: false,
        }
    }
}

impl Overview {
    /// Whether it is open or opening, and takes the keys and the pointer.
    pub fn is_open(&self) -> bool {
        self.presence.is_wanted()
    }

    /// Whether it is on screen, closing included.
    pub const fn shown(&self) -> bool {
        self.visible
    }

    /// How far open it is at `now`, 0 to 1.
    fn openness(&self, now: Instant) -> f32 {
        self.presence.visibility(now)
    }

    /// Whether it is all the way open at `now`.
    fn is_at_rest_open(&self, now: Instant) -> bool {
        self.presence.phase(now) == Phase::Shown
    }

    /// Off the screen once a closing is done.
    fn settle(&mut self, now: Instant) {
        self.visible = self.presence.is_visible(now);
    }

    fn animating(&self, now: Instant) -> bool {
        matches!(self.presence.phase(now), Phase::Entering | Phase::Exiting)
            || self.glide.running(now)
    }

    /// The slot the desktop drawn large is in at `now`, fractional while
    /// it glides from one to another.
    fn glide_at(&self, now: Instant) -> f32 {
        self.glide.value(now)
    }

    /// The sizes of the thumbnails of a desktop behind the front one and
    /// of the desktop in front, as the row is laid out.
    const fn thumb_sizes(&self) -> cache::Sizes {
        (self.row.thumb, self.row.front_thumb)
    }
}

impl Shell {
    /// The overview box was pressed: open the overview, or close it.
    pub(super) fn toggle_overview(&mut self, now: Instant) {
        if self.overview.is_open() {
            self.close_overview(now);
        } else {
            self.open_overview(now);
        }
    }

    /// Zoom out to every desktop; back out from where it got to when it
    /// was closing.
    pub(super) fn open_overview(&mut self, now: Instant) {
        let front = self.tabs.front_index();
        let overview = &mut self.overview;
        overview.presence.show(now);
        overview.visible = true;
        #[allow(clippy::cast_precision_loss)]
        overview.glide.jump(front as f32);
        overview.press = None;
        overview.swiped = 0.0;
        overview.moving = true;
        // The tab bar fills the overview box.
        self.dirty = true;
    }

    /// Zoom back in to the desktop in front; back in from where it got
    /// to when it was opening.
    pub(super) fn close_overview(&mut self, now: Instant) {
        if self.overview.is_open() {
            self.overview.presence.hide(now);
            self.overview.press = None;
            self.overview.hover = None;
            self.overview.moving = true;
            self.dirty = true;
        }
    }

    /// The frame while the overview is on screen: the desktop in front
    /// rendered only when it changed, its thumbnail and those behind it
    /// brought up to date, and the row drawn over them.
    pub(super) fn overview_frame(&mut self, now: Instant) -> &Scene {
        self.overview.settle(now);
        let repaint = self.dirty || self.motion || self.glide.moved || self.cells.is_empty();
        if repaint || !self.overview.shown() {
            self.frame_front(now);
        }
        if !self.overview.shown() {
            return self.painter.scene();
        }
        self.follow_front(now);
        self.lay_out_overview(now);
        self.take_thumbnails(now, repaint);
        self.compose_overview(now);
        self.overview.moving = self.overview.animating(now) || self.thumbnail_due(now);
        &self.overview.scene
    }

    /// Glide the large size to the tab in front when it changed, however
    /// it was brought forward: here, from the tab bar or by a shortcut.
    /// While closing the row holds still, so the desktop picked grows out
    /// of the slot it is drawn in and every other desktop keeps the
    /// picture it shows.
    fn follow_front(&mut self, now: Instant) {
        if !self.overview.is_open() {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let front = self.tabs.front_index() as f32;
        let glide = &mut self.overview.glide;
        if (glide.target() - front).abs() > f32::EPSILON {
            glide.retarget(front, now);
        }
    }

    /// The row for the window as it is, the desktop gliding in front
    /// drawn large; laid out again only when that changed.
    fn lay_out_overview(&mut self, now: Instant) {
        let area = self.overview_area();
        let label = (crate::tab_bar::box_height(&self.metrics) * 1.2).round();
        let at = self.overview.glide_at(now);
        let count = self.tabs.iter().count();
        self.overview.row.lay_out(area, count, at, label);
    }

    /// The part of the window under the tab bar, where the row is.
    fn overview_area(&self) -> Rectangle {
        let bar = crate::tab_bar::height(&self.metrics);
        let size = self.grid_area();
        Rectangle::new(Point::new(0.0, bar), Size::new(size.width, size.height))
    }

    /// Bring thumbnails up to date: the front one's, at both sizes, from
    /// the frame just painted when that was `repainted` and it is due,
    /// and one behind it once the overview is open. While closing the
    /// front's are left alone: the live desktop stands in for them, and
    /// the large one is the picture of the desktop the row still shows
    /// large.
    fn take_thumbnails(&mut self, now: Instant, repainted: bool) {
        let mut ids = std::mem::take(&mut self.overview.ids);
        ids.clear();
        ids.extend(self.tabs.iter().map(|tab| tab.id));
        self.overview.thumbs.retain(&ids);
        self.overview.ids = ids;
        let sizes = self.overview.thumb_sizes();
        let crop = self.overview_crop();
        let front = self.tabs.front().id;
        let open = self.overview.is_open();
        let thumbs = &mut self.overview.thumbs;
        if repainted {
            thumbs.mark_front_stale();
        }
        if open && thumbs.front_due(front, sizes, now) {
            thumbs.shrink_front(front, self.painter.scene(), (crop, sizes), now);
        }
        if self.overview.is_at_rest_open(now) {
            if let Some(index) = self.next_shot(now) {
                self.shoot(index, now);
            }
        }
    }

    /// The part of a frame a thumbnail shows: all of it under the bar.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn overview_crop(&self) -> thumb::Crop {
        let area = self.overview_area();
        thumb::Crop {
            x: 0,
            y: area.y.round() as i32,
            width: area.width.max(1.0).round() as u32,
            height: area.height.max(1.0).round() as u32,
        }
    }

    /// The desktop behind the front one whose thumbnail is due, if any:
    /// one with none at this size, else one that changed and was last
    /// shot [`BACK_EVERY`] ago.
    fn next_shot(&self, now: Instant) -> Option<usize> {
        let size = self.overview.row.thumb;
        let front = self.tabs.front_index();
        let thumbs = &self.overview.thumbs;
        let behind = || {
            self.tabs
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != front)
        };
        behind()
            .find(|(_, tab)| !thumbs.fits(tab.id, size))
            .or_else(|| {
                behind().find(|(_, tab)| {
                    tab.tui.redraw_pending() && thumbs.shot_since(tab.id, now) >= BACK_EVERY
                })
            })
            .map(|(index, _)| index)
    }

    /// Whether a thumbnail is due by `now`, so the overview wants a frame
    /// though nothing else moves.
    pub(super) fn thumbnail_due(&self, now: Instant) -> bool {
        if !self.overview.shown() {
            return false;
        }
        let front = self.tabs.front().id;
        let overview = &self.overview;
        let front_due = overview
            .thumbs
            .front_due(front, overview.thumb_sizes(), now)
            || overview.thumbs.front_stale();
        (overview.is_open() && front_due)
            || (overview.is_at_rest_open(now) && self.next_shot(now).is_some())
    }
}
