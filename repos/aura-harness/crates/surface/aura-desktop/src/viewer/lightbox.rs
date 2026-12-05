//! The image viewer shown as a lightbox over the whole window: the app
//! dimmed under a backdrop, the image as large as the window allows with
//! its shape kept and never enlarged, and one line under it naming it.
//!
//! The App keeps what is open, which image and the keys (`Dialog::Image`)
//! and hands the image over with the whole screen (`App::hosted_image`);
//! it draws nothing of the viewer on the grid. Here the backdrop and the
//! image fade in over the one fold motion ([`FoldMotion`], as the overview
//! fades its backdrop) and out the same way when the App closes it, the
//! last image kept until the fade ends. The picture is drawn texel for
//! pixel, so it fades rather than zooms. The shell closes the viewer on a
//! press off the image ([`Lightbox::holds`]).
//!
//! A step to another image never flashes the icon: the picture on screen
//! stays, with its caption, until the next one comes. Only a picture not
//! made [`LOADING_DELAY`] after the step shows the image icon; one that
//! can't be read shows it faint at once ([`stand_in`]).

#[cfg(test)]
#[path = "lightbox_tests.rs"]
mod tests;

use super::{picture_quad, ImageViewer};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Picture, Quad};
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use aura_ui::design::FoldMotion;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::HostedImage;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long after a step the picture before stays in place of one not
/// made yet; past it the image icon says it loads.
pub const LOADING_DELAY: Duration = Duration::from_millis(300);
/// How dark the backdrop is over the app, fully open: black this opaque.
pub const BACKDROP_ALPHA: f32 = 0.72;
/// The room left round the image, in grid rows, on every side.
const MARGIN_ROWS: f32 = 2.0;
/// The caption's line, in grid rows, under the image.
const CAPTION_ROWS: f32 = 1.5;

/// Where the lightbox is in opening or closing.
#[derive(Debug, Clone, Copy, Default)]
enum Phase {
    #[default]
    Closed,
    Opening(FoldMotion),
    Open,
    Closing(FoldMotion),
}

/// The lightbox's state from frame to frame.
#[derive(Debug, Default)]
pub struct Lightbox {
    phase: Phase,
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

impl Lightbox {
    /// The App's image for the frame at `now`: one after none starts the
    /// opening, none after one the closing, the last image kept for it.
    pub fn show(&mut self, image: Option<HostedImage>, now: Instant) {
        match (image, self.is_open()) {
            (Some(image), open) => {
                if !open {
                    self.phase = Phase::Opening(FoldMotion::starting(now));
                    // A picture of an earlier opening never stands in.
                    self.held = None;
                    self.since = Some(now);
                } else if (self.image.as_ref()).is_none_or(|old| old.image.id != image.image.id) {
                    self.since = Some(now);
                }
                self.image = Some(image);
            }
            (None, true) => self.phase = Phase::Closing(FoldMotion::starting(now)),
            (None, false) => {}
        }
        self.now = Some(now);
        self.settle(now);
    }

    /// An opening or closing over by `now` is done with.
    fn settle(&mut self, now: Instant) {
        match self.phase {
            Phase::Opening(motion) if !motion.running(now) => self.phase = Phase::Open,
            Phase::Closing(motion) if !motion.running(now) => {
                self.phase = Phase::Closed;
                self.image = None;
                self.drawn = None;
                self.since = None;
                self.held = None;
            }
            _ => {}
        }
    }

    /// How long the image shown has waited for its picture by `now`.
    fn waited(&self, now: Instant) -> Duration {
        self.since
            .map_or(LOADING_DELAY, |since| now.saturating_duration_since(since))
    }

    /// Whether it is open or opening.
    pub const fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Opening(_) | Phase::Open)
    }

    /// How far open it is at `now`, 0 to 1.
    pub fn openness(&self, now: Instant) -> f32 {
        match self.phase {
            Phase::Closed => 0.0,
            Phase::Opening(motion) => motion.progress(now),
            Phase::Open => 1.0,
            Phase::Closing(motion) => 1.0 - motion.progress(now),
        }
    }

    /// Whether it opens or closes at `now`, so frames are to keep coming.
    pub fn moving(&self, now: Instant) -> bool {
        match self.phase {
            Phase::Opening(motion) | Phase::Closing(motion) => motion.running(now),
            Phase::Closed | Phase::Open => false,
        }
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

/// An alpha of 0 to 1 as a byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn alpha_byte(alpha: f32) -> u8 {
    (alpha.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// `color` as opaque as the lightbox is open.
fn faded(mut color: Color, open: f32) -> Color {
    color.a *= open.clamp(0.0, 1.0);
    color
}

/// What a frame of the lightbox is painted with.
pub struct Frame<'a> {
    pub text: &'a mut TextSystem,
    pub metrics: Metrics,
    pub palette: Palette,
    /// The window, in pixels
    pub window: Size,
}

/// The text system, metrics and palette a frame writes with.
type Pen<'a> = (&'a mut TextSystem, Metrics, Palette);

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
        let open = lightbox.openness(now);
        let backdrop = [0, 0, 0, alpha_byte(BACKDROP_ALPHA * open)];
        out.under
            .extend(Quad::solid(0.0, 0.0, window.width, window.height, backdrop));
        let room = room(window, metrics);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let asked = (room.width as u32, room.height as u32);
        let picture = self.picture(&image, asked);
        let failed = self.has_failed(image.image.id);
        let shown = stand_in(picture, failed, lightbox.held.take(), lightbox.waited(now));
        let pen = (text, metrics, palette);
        paint_stand_in(lightbox, image, shown, pen, (room, open), out)
    }
}

/// Paint `shown` in place of `image` in `room`, faded as far as it is
/// `open`, and keep in `lightbox` where a picture went and the one to
/// hold through the next step. Returns the picture drawn.
fn paint_stand_in(
    lightbox: &mut Lightbox,
    image: HostedImage,
    shown: StandIn,
    pen: Pen<'_>,
    place: (Rectangle, f32),
    out: &mut Layers,
) -> Option<Arc<Picture>> {
    lightbox.drawn = None;
    let (image, picture) = match shown {
        StandIn::Picture(picture) => (image, picture),
        StandIn::Held(held, picture) => (held, picture),
        StandIn::Failed => {
            paint_waiting(&image, true, pen, place, out);
            return None;
        }
        StandIn::Loading => {
            paint_waiting(&image, false, pen, place, out);
            return None;
        }
        StandIn::Nothing => return None,
    };
    lightbox.drawn = Some(paint_picture(&image, &picture, pen, place, out));
    lightbox.held = Some((image, Arc::clone(&picture)));
    Some(picture)
}

/// `picture` of `image` centered in `room` as one quad, faded as far as
/// the lightbox is `open`, its caption under it; where it went.
fn paint_picture(
    image: &HostedImage,
    picture: &Picture,
    pen: Pen<'_>,
    (room, open): (Rectangle, f32),
    out: &mut Layers,
) -> Rectangle {
    let mut quad = picture_quad(picture, room);
    quad.color[3] = alpha_byte(open);
    out.over.push(quad);
    let shown = fit((picture.width, picture.height), room);
    caption(image, shown, pen, open, out);
    shown
}

/// The image icon in the middle of `room` for a picture slow to come,
/// faint for an image that `failed` to read, and `image`'s caption.
fn paint_waiting(
    image: &HostedImage,
    failed: bool,
    (text, metrics, palette): Pen<'_>,
    (room, open): (Rectangle, f32),
    out: &mut Layers,
) {
    let color = if failed { palette.faint } else { palette.muted };
    let side = (metrics.cell.height * 3.0).round();
    let at = Rectangle::new(
        Point::new(room.center_x() - side / 2.0, room.center_y() - side / 2.0),
        Size::new(side, side),
    );
    crate::shapes::icon::icon_in(
        &mut out.over,
        text.atlas_mut(),
        Icon::Image,
        at,
        side,
        rgba(faded(color, open)),
    );
    caption(image, at, (text, metrics, palette), open, out);
}

/// The line under the image at `shown`: its name, its place when the
/// gallery has more than one, its type and size.
fn caption(
    image: &HostedImage,
    shown: Rectangle,
    (text, metrics, palette): Pen<'_>,
    open: f32,
    out: &mut Layers,
) {
    let line = caption_text(image);
    let size = metrics.font_size;
    let label = Label {
        text: &line,
        face: Face {
            family: Family::Sans,
            bold: false,
            italic: false,
        },
        size,
        line_height: metrics.cell.height,
        shaping: Shaping::Advanced,
        align: Align::Center,
        middle: true,
        color: rgba(faded(palette.muted, open)),
        on_row: false,
    };
    let below = shown.y + shown.height + (metrics.cell.height * CAPTION_ROWS / 2.0).round();
    text.write(&mut out.over, &label, Point::new(shown.center_x(), below));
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
