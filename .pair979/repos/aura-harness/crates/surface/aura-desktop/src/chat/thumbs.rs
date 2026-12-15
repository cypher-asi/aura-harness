//! Thumbnails of the images sent in the chat, decoded off the window's
//! thread.
//!
//! An image is asked for by its [`AttachmentKey`] and the box it is
//! shown in; a worker thread decodes and scales it to fit, and the
//! painter takes what is ready each frame ([`Thumbs::take_ready`]). The
//! pixels are kept, newest used last, within [`MOST_BYTES`], so a chat
//! scrolled back and forth decodes each image once; the atlas they are
//! drawn from is filled from these when it starts over.

use aura_ui_terminal::view::chat::AttachmentKey;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

/// Most bytes of decoded thumbnails kept.
pub const MOST_BYTES: usize = 24 * 1024 * 1024;

/// A thumbnail decoded and scaled to fit its box.
#[derive(Debug, Clone)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    /// RGBA, not premultiplied
    pub rgba: Arc<[u8]>,
}

/// What the worker is asked: an image's key, its bytes and the box.
type Request = (u64, Arc<[u8]>, (u32, u32));
/// What it answers: the key and the thumbnail, `None` when the bytes
/// were not an image it could read.
type Answer = (u64, Option<Thumb>);

/// The thumbnails decoded and being decoded.
#[derive(Default)]
pub struct Thumbs {
    worker: Option<(Sender<Request>, Receiver<Answer>)>,
    /// Keys asked for and not answered yet
    asked: rustc_hash::FxHashSet<u64>,
    /// Decoded thumbnails, the least recently used first
    kept: VecDeque<(u64, Option<Thumb>)>,
    bytes: usize,
    /// Answers taken off the worker's channel and not yet handed to the
    /// painter
    ready: Vec<Answer>,
    /// Each image's pixel size as its header says, by its key's hash;
    /// `None` for bytes that are no image read. A few bytes an image
    /// sent, so they are kept for the session.
    sizes: rustc_hash::FxHashMap<u64, Option<(u32, u32)>>,
}

impl Thumbs {
    /// The pixel size of the image `key`, read from the header of
    /// `bytes` the first time it is asked, without decoding the pixels,
    /// so a thumbnail's box is known before the thumbnail is.
    pub fn dimensions(&mut self, key: &AttachmentKey, bytes: &[u8]) -> Option<(u32, u32)> {
        *self
            .sizes
            .entry(crate::text::hash_of(key))
            .or_insert_with(|| header_size(bytes))
    }

    /// The thumbnail of the image `key` fitting `size`, from `bytes`;
    /// `None` until it is decoded, and asked for then.
    pub fn get(
        &mut self,
        key: &AttachmentKey,
        bytes: &Arc<[u8]>,
        size: (u32, u32),
    ) -> Option<Thumb> {
        self.get_by(crate::text::hash_of(&(key, size)), size, || {
            Arc::clone(bytes)
        })
    }

    /// The thumbnail `id` fitting `size`, from the bytes `bytes` gives,
    /// asked for only when it is neither decoded nor being decoded.
    pub fn get_by(
        &mut self,
        id: u64,
        size: (u32, u32),
        bytes: impl FnOnce() -> Arc<[u8]>,
    ) -> Option<Thumb> {
        if let Some(at) = self.kept.iter().position(|(kept, _)| *kept == id) {
            let entry = self.kept.remove(at)?;
            let thumb = entry.1.clone();
            self.kept.push_back(entry);
            return thumb;
        }
        if self.asked.insert(id) {
            let (requests, _) = self.worker.get_or_insert_with(start);
            if requests.send((id, bytes(), size)).is_err() {
                self.asked.remove(&id);
            }
        }
        None
    }

    /// Whether thumbnails are being decoded, so a frame should come.
    pub fn waiting(&self) -> bool {
        !self.asked.is_empty()
    }

    /// Take the thumbnails decoded since the last call; whether any image
    /// came.
    pub fn take_ready(&mut self) -> bool {
        if let Some((_, answers)) = &self.worker {
            self.ready.extend(answers.try_iter());
        }
        let mut came = false;
        for (id, thumb) in self.ready.drain(..) {
            self.asked.remove(&id);
            self.bytes += thumb.as_ref().map_or(0, |t| t.rgba.len());
            // Bytes that were no image change nothing painted.
            came |= thumb.is_some();
            self.kept.push_back((id, thumb));
        }
        while self.bytes > MOST_BYTES {
            let Some((_, gone)) = self.kept.pop_front() else {
                break;
            };
            self.bytes -= gone.map_or(0, |t| t.rgba.len());
        }
        came
    }

    /// Block until every thumbnail asked for is decoded, leaving the
    /// answers for the next [`Self::take_ready`], so a test chooses the
    /// frame they land on. Returns early if the worker is gone.
    #[cfg(test)]
    pub fn wait_decoded(&mut self) {
        let Some((_, answers)) = &self.worker else {
            return;
        };
        while self.ready.len() < self.asked.len() {
            let Ok(answer) = answers.recv() else {
                return;
            };
            self.ready.push(answer);
        }
    }

    /// Bytes of thumbnails kept.
    #[cfg(test)]
    pub const fn bytes(&self) -> usize {
        self.bytes
    }
}

/// Start the worker thread.
fn start() -> (Sender<Request>, Receiver<Answer>) {
    let (requests, asked) = mpsc::channel::<Request>();
    let (answer, answers) = mpsc::channel();
    let started = std::thread::Builder::new()
        .name("aura-thumbnails".to_string())
        .spawn(move || {
            for (id, bytes, size) in asked {
                if answer.send((id, decode(&bytes, size))).is_err() {
                    return;
                }
            }
        });
    if let Err(error) = started {
        tracing::warn!(%error, "the thumbnail thread could not start");
    }
    (requests, answers)
}

/// The pixel size `bytes`' header gives, if they are an image read.
fn header_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.into_dimensions().ok()
}

/// `bytes` decoded and scaled to fit `(width, height)`.
pub fn decode(bytes: &[u8], (width, height): (u32, u32)) -> Option<Thumb> {
    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.thumbnail(width.max(1), height.max(1)).to_rgba8();
    Some(Thumb {
        width: rgba.width(),
        height: rgba.height(),
        rgba: Arc::from(rgba.into_raw()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Arc<[u8]> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 10, 10, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        Arc::from(bytes.into_inner())
    }

    fn key(name: &str) -> AttachmentKey {
        AttachmentKey {
            upload_id: None,
            name: name.to_string(),
        }
    }

    fn wait(thumbs: &mut Thumbs) {
        thumbs.wait_decoded();
        thumbs.take_ready();
        assert!(!thumbs.waiting(), "no thumbnail came");
    }

    #[test]
    fn an_image_is_decoded_off_the_thread_and_fits_its_box() {
        let mut thumbs = Thumbs::default();
        let bytes = png(400, 200);
        assert!(thumbs.get(&key("a.png"), &bytes, (120, 90)).is_none());
        assert!(thumbs.waiting());
        wait(&mut thumbs);
        let thumb = thumbs.get(&key("a.png"), &bytes, (120, 90)).unwrap();
        assert_eq!((thumb.width, thumb.height), (120, 60));
        assert_eq!(thumb.rgba.len(), 120 * 60 * 4);
    }

    #[test]
    fn an_images_size_is_read_from_its_header_once() {
        let mut thumbs = Thumbs::default();
        let bytes = png(400, 200);
        assert_eq!(thumbs.dimensions(&key("a.png"), &bytes), Some((400, 200)));
        assert!(!thumbs.waiting(), "nothing decoded for it");
        let other = png(10, 10);
        assert_eq!(
            thumbs.dimensions(&key("a.png"), &other),
            Some((400, 200)),
            "kept by its key"
        );
        assert_eq!(thumbs.dimensions(&key("x.png"), &[0_u8; 8]), None);
    }

    #[test]
    fn bytes_that_are_no_image_give_no_thumbnail_and_are_not_asked_again() {
        let mut thumbs = Thumbs::default();
        let bytes: Arc<[u8]> = Arc::from(vec![0_u8; 8]);
        assert!(thumbs.get(&key("x.png"), &bytes, (10, 10)).is_none());
        wait(&mut thumbs);
        assert!(thumbs.get(&key("x.png"), &bytes, (10, 10)).is_none());
        assert!(!thumbs.waiting());
    }

    #[test]
    fn the_thumbnails_kept_stay_within_the_cap() {
        let mut thumbs = Thumbs::default();
        let bytes = png(1024, 1024);
        // Each is 4 MiB: seven of them are over the cap.
        for i in 0..7 {
            thumbs.get(&key(&format!("{i}.png")), &bytes, (1024, 1024));
            wait(&mut thumbs);
        }
        assert!(thumbs.bytes() <= MOST_BYTES, "{}", thumbs.bytes());
        assert!(thumbs.bytes() > 0);
    }
}
