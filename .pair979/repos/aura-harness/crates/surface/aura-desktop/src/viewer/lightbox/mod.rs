//! The image viewer shown as a lightbox over the whole window: the app
//! dimmed under a backdrop, the image as large as the window allows with
//! its shape kept and never enlarged, and one line under it naming it.
//!
//! The App keeps what is open, which image and the keys (`Dialog::Image`)
//! and hands the image over with the whole screen (`App::hosted_image`);
//! it draws nothing of the viewer on the grid. Here the backdrop and the
//! image fade in on a zui [`Presence`] moving on the fold's motion
//! ([`FOLD_MOTION`]) and out the same way when the App closes it, the
//! last image kept until the fade ends; a close while it opens turns the
//! fade round from where it got to. The picture is drawn texel for
//! pixel, so it fades rather than zooms. The shell closes the viewer on a
//! press off the image ([`Lightbox::holds`]).
//!
//! A step to another image never flashes the icon: the picture on screen
//! stays, with its caption, until the next one comes. Only a picture not
//! made [`LOADING_DELAY`] after the step shows the image icon; one that
//! can't be read shows it faint at once ([`stand_in`]).
//!
//! It is a zui component of the app: this module is its logic, [`view`]
//! its node tree and [`style`](super::style) its look.

pub mod style;
#[cfg(test)]
mod tests;
mod view;

use super::ImageViewer;
use crate::geom::{Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Picture};
use crate::text::TextSystem;
use aura_ui::design::FOLD_MOTION;
use aura_ui_terminal::view::chat::HostedImage;
use std::sync::Arc;
use std::time::{Duration, Instant};
use zui::motion::{Phase, Presence};

/// How long after a step the picture before stays in place of one not
/// made yet; past it the image icon says it loads.
pub const LOADING_DELAY: Duration = Duration::from_millis(300);
/// How dark the backdrop is over the app, fully open: black this opaque.
pub const BACKDROP_ALPHA: f32 = 0.72;
/// The room left round the image, in grid rows, on every side.
const MARGIN_ROWS: f32 = 2.0;
/// The caption's line, in grid rows, under the image.
const CAPTION_ROWS: f32 = 1.5;

/// The lightbox's state from frame to frame.
#[derive(Debug)]
pub struct Lightbox {
    presence: Presence,
    /// The image shown, or the last one while it fades out
    image: Option<HostedImage>,
    /// Where the image was drawn last frame, in the window
    drawn: Option<Rectangle>,
    /// When the frame being drawn is, as last shown
    now: Option<Instant>,
    /// When the image shown last changed: it opened or was stepped to
    since: Option<Instant>,
    /// The image and picture last painted, kept in place of the next
    /// image's picture until it comes or [`LOADING_DELAY`] passes
    held: Option<(HostedImage, Arc<Picture>)>,
}

impl Default for Lightbox {
    fn default() -> Self {
        Self {
            presence: Presence::hidden(FOLD_MOTION),
            image: None,
            drawn: None,
            now: None,
            since: None,
            held: None,
        }
    }
}

impl Lightbox {
    /// The App's image for the frame at `now`: one after none starts the
    /// opening, none after one the closing, the last image kept for it.
    pub fn show(&mut self, image: Option<HostedImage>, now: Instant) {
        match (image, self.is_open()) {
            (Some(image), open) => {
                if !open {
                    self.presence.show(now);
                    // A picture of an earlier opening never stands in.
                    self.held = None;
                    self.since = Some(now);
                } else if (self.image.as_ref()).is_none_or(|old| old.image.id != image.image.id) {
                    self.since = Some(now);
                }
                self.image = Some(image);
            }
            (None, true) => self.presence.hide(now),
            (None, false) => {}
        }
        self.now = Some(now);
        self.settle(now);
    }

    /// A closing over by `now` is done with.
    fn settle(&mut self, now: Instant) {
        if self.presence.phase(now) == Phase::Hidden {
            self.image = None;
            self.drawn = None;
            self.since = None;
            self.held = None;
        }
    }

    /// How long the image shown has waited for its picture by `now`.
    fn waited(&self, now: Instant) -> Duration {
        self.since
            .map_or(LOADING_DELAY, |since| now.saturating_duration_since(since))
    }

    /// Whether it is open or opening.
    pub fn is_open(&self) -> bool {
        self.presence.is_wanted()
    }

    /// How far open it is at `now`, 0 to 1.
    pub fn openness(&self, now: Instant) -> f32 {
        self.presence.visibility(now)
    }

    /// Whether it opens or closes at `now`, so frames are to keep coming.
    pub fn moving(&self, now: Instant) -> bool {
        matches!(self.presence.phase(now), Phase::Entering | Phase::Exiting)
    }

    /// The image on screen, opening, open or closing.
    pub const fn image(&self) -> Option<&HostedImage> {
        self.image.as_ref()
    }

    /// Whether `at`, in the window, is on the image as last drawn: a
    /// press there leaves it open, one anywhere else closes it.
    pub fn holds(&self, at: Point) -> bool {
        self.drawn.is_some_and(|drawn| drawn.contains(at))
    }

    /// Where the image was drawn last frame, in the window.
    #[cfg(test)]
    pub const fn drawn(&self) -> Option<Rectangle> {
        self.drawn
    }
}

/// The room the image may take in a window of `window`: inset by
/// [`MARGIN_ROWS`] on every side, the caption's line kept under it.
pub fn room(window: Size, metrics: Metrics) -> Rectangle {
    let margin = (metrics.cell.height * MARGIN_ROWS).round();
    let caption = (metrics.cell.height * CAPTION_ROWS).round();
    Rectangle::new(
        Point::new(margin, margin),
        Size::new(
            (window.width - 2.0 * margin).max(1.0).floor(),
            (window.height - 2.0 * margin - caption).max(1.0).floor(),
        ),
    )
}

/// Where an image of `pixels` goes in `area`: shrunk to fit with its
/// shape kept, never enlarged, centered, on whole pixels.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn fit(pixels: (u32, u32), area: Rectangle) -> Rectangle {
    let room = (area.width.max(1.0) as u32, area.height.max(1.0) as u32);
    let (w, h) = super::worker::fit_within(pixels, room);
    let (w, h) = (w as f32, h as f32);
    Rectangle::new(
        Point::new(
            (area.x + (area.width - w) / 2.0).round(),
            (area.y + (area.height - h) / 2.0).round(),
        ),
        Size::new(w, h),
    )
}

/// What a frame of the lightbox is painted with.
pub struct Frame<'a> {
    pub text: &'a mut TextSystem,
    pub metrics: Metrics,
    pub palette: Palette,
    /// The window, in pixels
    pub window: Size,
}

/// What a frame shows in the image's place.
#[derive(Debug)]
enum StandIn {
    /// The image's own picture
    Picture(Arc<Picture>),
    /// The image and picture painted before, while the next one is made
    Held(HostedImage, Arc<Picture>),
    /// The image icon, faint: the image can't be read
    Failed,
    /// The image icon: its picture is slow to come
    Loading,
    /// The backdrop alone: just opened, its picture on the way
    Nothing,
}

/// What stands in the image's place: its `picture` when made, the faint
/// icon at once when it `failed`, else the `held` picture (or nothing)
/// until it has `waited` [`LOADING_DELAY`], and the icon past it.
fn stand_in(
    picture: Option<Arc<Picture>>,
    failed: bool,
    held: Option<(HostedImage, Arc<Picture>)>,
    waited: Duration,
) -> StandIn {
    match (picture, held) {
        (Some(picture), _) => StandIn::Picture(picture),
        _ if failed => StandIn::Failed,
        _ if waited >= LOADING_DELAY => StandIn::Loading,
        (None, Some((image, picture))) => StandIn::Held(image, picture),
        (None, None) => StandIn::Nothing,
    }
}

impl ImageViewer {
    /// Paint `lightbox` into `out` over everything else: the backdrop,
    /// the picture faded as far as it is open, and the caption; the
    /// picture before while a step's picture is made, and the image icon
    /// only for one slow to come or that can't be read ([`stand_in`]).
    /// Returns the picture the frame draws from.
    pub fn paint_lightbox(
        &mut self,
        lightbox: &mut Lightbox,
        Frame {
            text,
            metrics,
            palette,
            window,
        }: Frame<'_>,
        out: &mut Layers,
    ) -> Option<Arc<Picture>> {
        let (Some(image), Some(now)) = (lightbox.image.clone(), lightbox.now) else {
            lightbox.drawn = None;
            return None;
        };
        let room = room(window, metrics);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let asked = (room.width as u32, room.height as u32);
        let picture = self.picture(&image, asked);
        let failed = self.has_failed(image.image.id);
        let shown = stand_in(picture, failed, lightbox.held.take(), lightbox.waited(now));
        let (shown, picture) = lightbox.keep(image, shown, room);
        let look = view::Look {
            shown: &shown,
            room,
            open: lightbox.openness(now),
            window,
            metrics,
        };
        let mut images = view::PictureImage(picture.clone());
        let area = zui::Rect::new(0.0, 0.0, window.width, window.height);
        let tools = (text, &mut images as &mut dyn crate::zui_paint::Images);
        crate::zui_paint::draw_with(&look.view(), area, (&palette, &metrics), tools, out);
        picture
    }
}

impl Lightbox {
    /// Keep where the picture `shown` in place of `image` goes in `room`,
    /// and the picture to hold through the next step. What the frame
    /// shows, and the picture it draws from.
    fn keep(
        &mut self,
        image: HostedImage,
        shown: StandIn,
        room: Rectangle,
    ) -> (view::Shown, Option<Arc<Picture>>) {
        self.drawn = None;
        let (image, picture) = match shown {
            StandIn::Picture(picture) => (image, picture),
            StandIn::Held(held, picture) => (held, picture),
            StandIn::Failed => {
                return (
                    view::Shown::Icon {
                        image,
                        failed: true,
                    },
                    None,
                )
            }
            StandIn::Loading => {
                return (
                    view::Shown::Icon {
                        image,
                        failed: false,
                    },
                    None,
                )
            }
            StandIn::Nothing => return (view::Shown::Nothing, None),
        };
        let drawn = fit((picture.width, picture.height), room);
        self.drawn = Some(drawn);
        self.held = Some((image.clone(), Arc::clone(&picture)));
        let shown = view::Shown::Picture {
            image,
            id: picture.id,
            drawn,
        };
        (shown, Some(picture))
    }
}

/// `shot.png · 2 of 3 · PNG · 1.20 MiB`, the caption's words.
pub fn caption_text(image: &HostedImage) -> String {
    let (at, count) = image.position;
    let place = (count > 1).then(|| format!(" \u{b7} {} of {count}", at + 1));
    format!(
        "{}{} \u{b7} {}",
        image.image.name,
        place.unwrap_or_default(),
        image.image.info()
    )
}
