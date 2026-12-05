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

#[cfg(test)]
#[path = "lightbox_tests.rs"]
mod tests;

use super::{picture_quad, ImageViewer};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use aura_ui::design::FoldMotion;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::HostedImage;
use std::sync::Arc;
use std::time::Instant;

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
}

impl Lightbox {
    /// The App's image for the frame at `now`: one after none starts the
    /// opening, none after one the closing, the last image kept for it.
    pub fn show(&mut self, image: Option<HostedImage>, now: Instant) {
        match (image, self.is_open()) {
            (Some(image), open) => {
                if !open {
                    self.phase = Phase::Opening(FoldMotion::starting(now));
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
            }
            _ => {}
        }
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

impl ImageViewer {
    /// Paint `lightbox` into `out` over everything else: the backdrop,
    /// the picture faded as far as it is open, or the image icon until
    /// the picture comes, and the caption. Returns the picture the frame
    /// draws from.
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
    ) -> Option<Arc<crate::scene::Picture>> {
        let (Some(image), Some(now)) = (lightbox.image.clone(), lightbox.now) else {
            lightbox.drawn = None;
            return None;
        };
        let open = lightbox.openness(now);
        let size = window;
        let backdrop = [0, 0, 0, alpha_byte(BACKDROP_ALPHA * open)];
        out.under
            .extend(Quad::solid(0.0, 0.0, size.width, size.height, backdrop));
        let room = room(size, metrics);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let asked = (room.width as u32, room.height as u32);
        let picture = self.picture(&image, asked);
        let shown = match &picture {
            Some(picture) => {
                let mut quad = picture_quad(picture, room);
                quad.color[3] = alpha_byte(open);
                out.over.push(quad);
                fit((picture.width, picture.height), room)
            }
            None => {
                let pen = (&mut *text, metrics, palette);
                self.paint_waiting(&image, pen, (room, open), out)
            }
        };
        lightbox.drawn = picture.is_some().then_some(shown);
        caption(&image, shown, (text, metrics, palette), open, out);
        picture
    }

    /// The image icon in the middle of `room` until the picture comes,
    /// faint for an image that can't be read; where it went.
    fn paint_waiting(
        &self,
        image: &HostedImage,
        (text, metrics, palette): (&mut TextSystem, Metrics, Palette),
        (room, open): (Rectangle, f32),
        out: &mut Layers,
    ) -> Rectangle {
        let color = if self.failed == Some(image.image.id) {
            palette.faint
        } else {
            palette.muted
        };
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
        at
    }
}

/// The line under the image at `shown`: its name, its place when the
/// gallery has more than one, its type and size.
fn caption(
    image: &HostedImage,
    shown: Rectangle,
    (text, metrics, palette): (&mut TextSystem, Metrics, Palette),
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
