//! The image viewer's image, painted by the window at the screen's own
//! pixels (`docs/design-system.md`, Image viewer).
//!
//! The App draws the viewer's modal on the grid (its border, title,
//! close button and arrows) and leaves the body blank, handing over the
//! image ([`HostedImage`]). Here the body's cells become a box of pixels,
//! a worker reads the image's original, decodes it once and fits it to
//! the box with Lanczos3, never enlarging it, and the frame draws it as
//! one [`Fill::Picture`] quad from a texture of its own
//! ([`crate::scene::Picture`]), centered. Until it comes the image icon
//! stands in its place; an image that can't be read keeps the icon,
//! faint.

#[cfg(test)]
mod tests;
mod worker;

use crate::geom::{rgba, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers, Motion, Picture, Quad};
use crate::text::TextSystem;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::HostedImage;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use worker::{Answer, Request};

/// The viewer's picture and the worker making it.
#[derive(Default)]
pub struct ImageViewer {
    worker: Option<(Sender<Request>, Receiver<Answer>)>,
    /// The image and box last asked for and not answered yet
    asked: Option<(u64, (u32, u32))>,
    /// The picture of an image fitted to a box, as answered
    shown: Option<(u64, (u32, u32), Arc<Picture>)>,
    /// An image that could not be read
    failed: Option<u64>,
}

impl ImageViewer {
    /// Whether a picture is being made, so a frame should come.
    pub const fn waiting(&self) -> bool {
        self.asked.is_some()
    }

    /// Block until the picture asked for is answered, leaving it for the
    /// next frame to take, so a test chooses the frame it lands on.
    #[cfg(test)]
    pub fn wait_ready(&mut self) {
        while let Some(asked) = self.asked {
            let Some((_, answers)) = &self.worker else {
                return;
            };
            let Ok(answer) = answers.recv() else {
                return;
            };
            if (answer.id, answer.size) == asked {
                self.settle(answer);
            }
        }
    }

    /// The answer to what was last asked: the picture, or the image that
    /// could not be read.
    fn settle(&mut self, answer: Answer) {
        self.asked = None;
        match answer.picture {
            Some(picture) => self.shown = Some((answer.id, answer.size, picture)),
            None => self.failed = Some(answer.id),
        }
    }

    /// Take what the worker answered since the last frame.
    fn take_ready(&mut self) {
        let Some((_, answers)) = &self.worker else {
            return;
        };
        let answers: Vec<Answer> = answers.try_iter().collect();
        for answer in answers {
            if self.asked == Some((answer.id, answer.size)) {
                self.settle(answer);
            }
        }
    }

    /// The picture of `image` fitted to `size` pixels: asked for when it
    /// is not made yet, and until then the one of the same image at
    /// another size, if any.
    pub fn picture(&mut self, image: &HostedImage, size: (u32, u32)) -> Option<Arc<Picture>> {
        self.take_ready();
        let id = image.image.id;
        if self.failed == Some(id) {
            return None;
        }
        let same = self.shown.as_ref().filter(|(of, ..)| *of == id);
        if let Some((_, at, picture)) = same {
            if *at == size {
                return Some(Arc::clone(picture));
            }
        }
        if self.asked != Some((id, size)) {
            let request = Request {
                id,
                source: image.image.source.clone(),
                size,
            };
            let (requests, _) = self.worker.get_or_insert_with(worker::start);
            if requests.send(request).is_ok() {
                self.asked = Some((id, size));
            }
        }
        same.map(|(.., picture)| Arc::clone(picture))
    }

    /// Paint `image` in the body of the viewer, whose top-left cell is at
    /// `grid`, into `out`: the picture centered, or the image icon until
    /// it comes. Returns the picture the frame draws from.
    pub fn paint(
        &mut self,
        image: &HostedImage,
        (text, metrics, palette): (&mut TextSystem, Metrics, Palette),
        grid: Point,
        out: &mut Layers,
    ) -> Option<Arc<Picture>> {
        let body = body_pixels(image, metrics, grid);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let size = (body.width.max(1.0) as u32, body.height.max(1.0) as u32);
        let picture = self.picture(image, size);
        match &picture {
            Some(picture) => out.over.push(picture_quad(picture, body)),
            None => {
                let color = if self.failed == Some(image.image.id) {
                    palette.faint
                } else {
                    palette.muted
                };
                let side = (metrics.cell.height * 3.0).round();
                let atlas = text.atlas_mut();
                crate::shapes::icon::icon_in(
                    &mut out.over,
                    atlas,
                    Icon::Image,
                    body,
                    side,
                    rgba(color),
                );
            }
        }
        picture
    }
}

/// The viewer's body, from its cells, in the window's pixels.
fn body_pixels(image: &HostedImage, metrics: Metrics, grid: Point) -> Rectangle {
    let cell = metrics.cell;
    let body = image.body;
    let at = Point::new(
        (grid.x + f32::from(body.x) * cell.width).round(),
        (grid.y + f32::from(body.y) * cell.height).round(),
    );
    let size = Size::new(
        (f32::from(body.width) * cell.width).floor(),
        (f32::from(body.height) * cell.height).floor(),
    );
    Rectangle::new(at, size)
}

/// The quad that draws `picture` whole, centered in `body`, texel for
/// pixel.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn picture_quad(picture: &Picture, body: Rectangle) -> Quad {
    let x = body.x + (body.width - picture.width as f32) / 2.0;
    let y = body.y + (body.height - picture.height as f32) / 2.0;
    Quad {
        x: x.round() as i32,
        y: y.round() as i32,
        w: picture.width,
        h: picture.height,
        color: [255; 4],
        fill: Fill::Picture,
        u: 0,
        v: 0,
        radius: 0,
        motion: Motion::Still,
    }
}
