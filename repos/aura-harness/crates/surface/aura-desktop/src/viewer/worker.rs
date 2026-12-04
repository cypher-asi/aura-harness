//! The image viewer's worker: reads an image's best copy, decodes it once
//! and fits it to the box it is shown in, off the window's thread.

use crate::scene::Picture;
use aura_ui_terminal::view::chat::ImageSource;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader, Limits};
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

/// Largest side an image may have to be decoded at all.
const MOST_SIDE: u32 = 16_384;

/// Most bytes the decoder may allocate for one image.
const MOST_ALLOC: u64 = 1024 * 1024 * 1024;

/// Ids of the pictures made, so the GPU sends each one's pixels once.
static NEXT_PICTURE: AtomicU64 = AtomicU64::new(1);

/// What the worker is asked: show image `id`, read from `source`, fitted
/// to `size` pixels.
pub(super) struct Request {
    pub id: u64,
    pub source: ImageSource,
    pub size: (u32, u32),
}

/// What it answers: the image and the size asked, and the picture, or
/// `None` when the image could not be read or decoded.
pub(super) struct Answer {
    pub id: u64,
    pub size: (u32, u32),
    pub picture: Option<Arc<Picture>>,
}

/// The largest size of an image `(width, height)` that fits `(into_w,
/// into_h)` keeping its aspect ratio, never larger than the image: a
/// small image is shown at its own size, never enlarged into blur.
pub(super) fn fit_within((width, height): (u32, u32), (into_w, into_h): (u32, u32)) -> (u32, u32) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (max_w, max_h) = (u64::from(into_w.max(1)), u64::from(into_h.max(1)));
    if w <= max_w && h <= max_h {
        return (width.max(1), height.max(1));
    }
    // Width-limited unless that makes it too tall; rounded to nearest.
    let (fw, fh) = if w * max_h >= h * max_w {
        (max_w, ((h * max_w + w / 2) / w).clamp(1, max_h))
    } else {
        (((w * max_h + h / 2) / h).clamp(1, max_w), max_h)
    };
    (
        u32::try_from(fw).unwrap_or(1),
        u32::try_from(fh).unwrap_or(1),
    )
}

/// `bytes` decoded, within [`MOST_SIDE`] and [`MOST_ALLOC`].
pub(super) fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(MOST_ALLOC);
    reader.limits(limits);
    reader.decode().ok()
}

/// `image` fitted to `size` ([`fit_within`]), with Lanczos3 when it is
/// made smaller, as a picture of its own.
pub(super) fn picture_of(image: &DynamicImage, size: (u32, u32)) -> Picture {
    let (w, h) = fit_within((image.width(), image.height()), size);
    let rgba = if (w, h) == (image.width(), image.height()) {
        image.to_rgba8()
    } else {
        image::imageops::resize(&image.to_rgba8(), w, h, FilterType::Lanczos3)
    };
    Picture {
        id: NEXT_PICTURE.fetch_add(1, Ordering::Relaxed),
        width: rgba.width(),
        height: rgba.height(),
        rgba: Arc::from(rgba.into_raw()),
    }
}

/// Start the worker thread. It keeps the last image decoded, so a resize
/// fits it again without reading it again.
pub(super) fn start() -> (Sender<Request>, Receiver<Answer>) {
    let (requests, asked) = mpsc::channel::<Request>();
    let (answer, answers) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("aura-image-viewer".to_string())
        .spawn(move || {
            let mut kept: Option<(u64, DynamicImage)> = None;
            while let Ok(mut request) = asked.recv() {
                // Only the newest request matters: an arrow held down
                // asks for many.
                while let Ok(newer) = asked.try_recv() {
                    request = newer;
                }
                if kept.as_ref().is_none_or(|(id, _)| *id != request.id) {
                    let image = request.source.read().and_then(|bytes| decode(&bytes));
                    kept = image.map(|image| (request.id, image));
                }
                let picture = (kept.as_ref())
                    .filter(|(id, _)| *id == request.id)
                    .map(|(_, image)| Arc::new(picture_of(image, request.size)));
                let reply = Answer {
                    id: request.id,
                    size: request.size,
                    picture,
                };
                if answer.send(reply).is_err() {
                    return;
                }
            }
        });
    if let Err(error) = started {
        tracing::warn!(%error, "the image viewer's thread could not start");
    }
    (requests, answers)
}
