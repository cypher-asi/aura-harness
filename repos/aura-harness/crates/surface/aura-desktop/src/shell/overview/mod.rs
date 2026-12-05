//! The overview: the window zoomed out to a row of every desktop (every
//! tab of the tab bar), as an OS's activities view shows its workspaces.
//! `docs/desktop-overview.md` has the whole design; in short:
//!
//! - The box left of the tab bar's `+` opens and closes it ([`Hit::Overview`](crate::tab_bar::Hit)),
//!   and so does Esc or Enter once open.
//! - One row of thumbnails, centred under the tab bar ([`layout`]), a
//!   narrower `+` card at its end that adds a desktop. The desktop in
//!   front is outlined in the accent. The row scrolls to keep it in view
//!   when it doesn't fit.
//! - The selection *is* the tab in front: arrows, Home and End, a swipe
//!   or the wheel, and dragging the row switch desktops at once, with the
//!   overview left open; the outline glides to the new one. A click on a
//!   thumbnail (or a digit) switches and closes.
//! - Opening, closing and the glide are the design system's
//!   [`FoldMotion`]: 150 ms, eased out. Opening scales the live desktop
//!   down from the whole area into its slot while the row of the others
//!   scales in around it and fades in, which is the zoom; closing scales
//!   the desktop picked back up. Turning round midway goes back from
//!   where it got to.
//!
//! It is cheap because nothing is drawn at full size per frame. Each
//! thumbnail is a small picture kept in the atlas ([`cache`]), shrunk
//! from a frame's quads on the CPU ([`thumb`]) and drawn as one quad.
//! The desktop in front is shrunk from the frame the window painted
//! anyway, at most every [`FRONT_EVERY`]; one behind is rendered and
//! painted offscreen ([`shot`]), one a frame, once the overview has
//! opened, and again only when its UI changed, at most every
//! [`BACK_EVERY`]. A frame of the open overview is the backdrop, a quad
//! per thumbnail, the outlines, labels and the tab bar. A frame of the
//! zoom is the live desktop's quads as painted and the row's, scaled by
//! the GPU from two [`Zoom`](crate::scene::Zoom)s of the scene
//! ([`compose`]): no quad is laid out, shaped or shrunk for it.

mod cache;
mod compose;
mod input;
mod layout;
mod shot;
mod thumb;

#[cfg(test)]
mod tests;

use super::Shell;
use crate::geom::{Point, Rectangle, Size};
use crate::scene::{Layers, Scene};
use aura_ui::design::FoldMotion;
use layout::{Row, Spot};
use std::time::{Duration, Instant};

/// Most often the thumbnail of the desktop in front is shrunk again
/// while it changes.
const FRONT_EVERY: Duration = Duration::from_millis(100);
/// Most often a desktop behind is rendered offscreen again while it
/// changes.
const BACK_EVERY: Duration = Duration::from_secs(1);

/// Where the overview is between closed and open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Closed,
    Opening(FoldMotion),
    Open,
    Closing(FoldMotion),
}

/// The accent outline's slot, gliding from one desktop to another.
#[derive(Debug, Clone, Copy, Default)]
struct Glide {
    from: f32,
    to: usize,
    motion: Option<FoldMotion>,
}

impl Glide {
    /// The slot the outline is on at `now`, between two while it moves.
    fn at(&self, now: Instant) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let to = self.to as f32;
        self.motion
            .map_or(to, |motion| motion.between(self.from, to, now))
    }

    fn running(&self, now: Instant) -> bool {
        self.motion.is_some_and(|motion| motion.running(now))
    }
}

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
#[derive(Default)]
pub struct Overview {
    phase: Phase,
    glide: Glide,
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
    /// The row's quads and those over it, built each frame into the
    /// same room
    row_layers: Layers,
    top_layers: Layers,
    /// Whether the overview wants a frame though the window is not
    /// dirty: it moves, or a thumbnail is due
    pub(super) moving: bool,
}

impl Overview {
    /// Whether it is open or opening, and takes the keys and the pointer.
    pub const fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Opening(_) | Phase::Open)
    }

    /// Whether it is on screen, closing included.
    pub const fn shown(&self) -> bool {
        !matches!(self.phase, Phase::Closed)
    }

    /// How far open it is at `now`, 0 to 1.
    fn openness(&self, now: Instant) -> f32 {
        match self.phase {
            Phase::Closed => 0.0,
            Phase::Opening(motion) => motion.progress(now),
            Phase::Open => 1.0,
            Phase::Closing(motion) => 1.0 - motion.progress(now),
        }
    }

    /// Move on to open or closed once the motion is done.
    fn settle(&mut self, now: Instant) {
        self.phase = match self.phase {
            Phase::Opening(motion) if !motion.running(now) => Phase::Open,
            Phase::Closing(motion) if !motion.running(now) => Phase::Closed,
            phase => phase,
        };
    }

    fn animating(&self, now: Instant) -> bool {
        matches!(self.phase, Phase::Opening(_) | Phase::Closing(_)) || self.glide.running(now)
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
        overview.phase = match overview.phase {
            Phase::Closing(motion) => Phase::Opening(motion.reversed(now)),
            _ => Phase::Opening(FoldMotion::starting(now)),
        };
        #[allow(clippy::cast_precision_loss)]
        let from = front as f32;
        overview.glide = Glide {
            from,
            to: front,
            motion: None,
        };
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
            self.overview.phase = match self.overview.phase {
                Phase::Opening(motion) => Phase::Closing(motion.reversed(now)),
                _ => Phase::Closing(FoldMotion::starting(now)),
            };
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

    /// Glide the outline to the tab in front when it changed, however it
    /// was brought forward: here, from the tab bar or by a shortcut.
    /// While closing it moves there at once, so the desktop picked grows
    /// out of its own slot.
    fn follow_front(&mut self, now: Instant) {
        let front = self.tabs.front_index();
        let closing = matches!(self.overview.phase, Phase::Closing(_));
        let glide = &mut self.overview.glide;
        if glide.to != front {
            #[allow(clippy::cast_precision_loss)]
            let from = if closing { front as f32 } else { glide.at(now) };
            *glide = Glide {
                from,
                to: front,
                motion: (!closing).then(|| FoldMotion::starting(now)),
            };
        }
    }

    /// The row for the window as it is, scrolled to the outline; laid
    /// out again only when that changed.
    fn lay_out_overview(&mut self, now: Instant) {
        let area = self.overview_area();
        let label = (crate::tab_bar::box_height(&self.metrics) * 1.2).round();
        let at = self.overview.glide.at(now);
        let count = self.tabs.iter().count();
        self.overview.row.lay_out(area, count, at, label);
    }

    /// The part of the window under the tab bar, where the row is.
    fn overview_area(&self) -> Rectangle {
        let bar = crate::tab_bar::height(&self.metrics);
        let size = self.grid_area();
        Rectangle::new(Point::new(0.0, bar), Size::new(size.width, size.height))
    }

    /// Bring thumbnails up to date: the front one from the frame just
    /// painted when that was `repainted` and it is due, and one behind
    /// it once the overview is open.
    fn take_thumbnails(&mut self, now: Instant, repainted: bool) {
        let mut ids = std::mem::take(&mut self.overview.ids);
        ids.clear();
        ids.extend(self.tabs.iter().map(|tab| tab.id));
        self.overview.thumbs.retain(&ids);
        self.overview.ids = ids;
        let size = self.overview.row.thumb;
        let crop = self.overview_crop();
        let front = self.tabs.front().id;
        let thumbs = &mut self.overview.thumbs;
        if repainted {
            thumbs.mark_front_stale();
        }
        if thumbs.front_due(front, size, now) {
            thumbs.shrink_front(front, self.painter.scene(), (crop, size), now);
        }
        if self.overview.phase == Phase::Open {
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
        let thumbs = &self.overview.thumbs;
        thumbs.front_due(front, self.overview.row.thumb, now)
            || thumbs.front_stale()
            || (self.overview.phase == Phase::Open && self.next_shot(now).is_some())
    }
}
