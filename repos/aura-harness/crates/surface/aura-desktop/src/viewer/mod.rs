//! The image viewer's image, painted by the window at the screen's own
//! pixels as a lightbox over the whole window (`docs/design-system.md`,
//! Image viewer).
//!
//! With the chat hosted the App draws nothing of the viewer on the grid
//! and hands the image over with the whole screen ([`HostedImage`]). A
//! worker reads the image's original, decodes it once and fits it to the
//! window's room with Lanczos3, never enlarging it, and the frame draws
//! it as one [`Fill::Picture`] quad from a texture of its own
//! ([`crate::scene::Picture`]), centered over the app dimmed
//! ([`lightbox`]). The last [`KEPT_PICTURES`] pictures are kept, so a
//! step back to an image just seen shows it at once. Until a step's
//! picture comes the lightbox keeps the one before; only a load slower
//! than [`lightbox::LOADING_DELAY`] shows the image icon, and an image
//! that can't be read shows it faint at once.

#[cfg(test)]
mod golden_tests;
mod lightbox;
#[cfg(test)]
mod stepping_tests;
#[cfg(test)]
mod tests;
mod worker;

#[cfg(test)]
pub use lightbox::{fit, room};
pub use lightbox::{style, Frame, Lightbox};

use crate::geom::Rectangle;
use crate::scene::{Fill, Motion, Picture, Quad};
use aura_ui_terminal::view::chat::HostedImage;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use worker::{Answer, Request};

/// How many pictures are kept: the image on screen and the two before
/// it, one size of each, so a step back needs no decode.
const KEPT_PICTURES: usize = 3;

/// A picture made of image `id` fitted to `size` pixels.
struct Kept {
    id: u64,
    size: (u32, u32),
    picture: Arc<Picture>,
}

/// The viewer's pictures and the worker making them.
#[derive(Default)]
pub struct ImageViewer {
    worker: Option<(Sender<Request>, Receiver<Answer>)>,
    /// The image and box last asked for and not answered yet
    asked: Option<(u64, (u32, u32))>,
    /// The pictures answered, newest or last shown first, one per image
    kept: VecDeque<Kept>,
    /// An image that could not be read
    failed: Option<u64>,
}

impl ImageViewer {
    /// A viewer whose worker is the other end of `requests` and
    /// `answers`, so a test answers by hand.
    #[cfg(test)]
    fn with_worker(requests: Sender<Request>, answers: Receiver<Answer>) -> Self {
        Self {
            worker: Some((requests, answers)),
            ..Self::default()
        }
    }

    /// Whether a picture is being made, so a frame should come.
    pub const fn waiting(&self) -> bool {
        self.asked.is_some()
    }

    /// Whether image `id` could not be read.
    pub fn has_failed(&self, id: u64) -> bool {
        self.failed == Some(id)
    }

    /// Block until the picture asked for is answered, leaving it for the
    /// next frame to take, so a test chooses the frame it lands on.
    #[cfg(test)]
    pub fn wait_ready(&mut self) {
        while self.asked.is_some() {
            let Some((_, answers)) = &self.worker else {
                return;
            };
            let Ok(answer) = answers.recv() else {
                return;
            };
            self.settle(answer);
        }
    }

    /// Keep `answer`: its picture, even of an image stepped past, or,
    /// for the one last asked, that it could not be read.
    fn settle(&mut self, answer: Answer) {
        let last_asked = self.asked == Some((answer.id, answer.size));
        if last_asked {
            self.asked = None;
        }
        match answer.picture {
            Some(picture) => self.keep(Kept {
                id: answer.id,
                size: answer.size,
                picture,
            }),
            None if last_asked => self.failed = Some(answer.id),
            None => {}
        }
    }

    /// Put `kept` first, in place of any other picture of its image,
    /// dropping the oldest past [`KEPT_PICTURES`].
    fn keep(&mut self, kept: Kept) {
        self.kept.retain(|old| old.id != kept.id);
        self.kept.push_front(kept);
        self.kept.truncate(KEPT_PICTURES);
    }

    /// Take what the worker answered since the last frame.
    fn take_ready(&mut self) {
        let Some((_, answers)) = &self.worker else {
            return;
        };
        let answers: Vec<Answer> = answers.try_iter().collect();
        for answer in answers {
            self.settle(answer);
        }
    }

    /// The picture of `image` fitted to `size` pixels: asked for when it
    /// is not made yet, and until then the one of the same image at
    /// another size, if any.
    pub fn picture(&mut self, image: &HostedImage, size: (u32, u32)) -> Option<Arc<Picture>> {
        self.take_ready();
        let id = image.image.id;
        if self.has_failed(id) {
            return None;
        }
        let at = self.kept.iter().position(|kept| kept.id == id);
        // The image shown moves first, so the ones stepped past go first.
        let same = at.and_then(|at| self.kept.remove(at));
        let same = same.map(|kept| {
            let picture = Arc::clone(&kept.picture);
            let exact = kept.size == size;
            self.kept.push_front(kept);
            (picture, exact)
        });
        if let Some((picture, true)) = same {
            return Some(picture);
        }
        self.ask(image, size);
        same.map(|(picture, _)| picture)
    }

    /// Ask the worker for `image` fitted to `size`, unless it is asked.
    fn ask(&mut self, image: &HostedImage, size: (u32, u32)) {
        let id = image.image.id;
        if self.asked == Some((id, size)) {
            return;
        }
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
