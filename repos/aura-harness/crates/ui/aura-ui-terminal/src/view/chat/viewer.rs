//! The image viewer's images, for a front end that draws the image
//! itself (the desktop paints the original at the screen's pixels).
//!
//! The App keeps the gallery, its keys and its clicks; while the viewer
//! is on top and the chat is hosted it hands over the cells to draw the
//! image in ([`HostedImage`]), and decodes nothing itself.

use aura_core_types::attachments::format_size;
use ratatui::layout::Rect;
use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

/// Most bytes read of an image for the viewer: more than any attachment
/// may be, less than a file that could stall a read.
pub const MOST_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Where an image's best copy is: the app's original first, then the
/// bytes the chat holds (a message not stored yet, or an image waiting
/// in the input).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageSource {
    /// The original in the app's upload store
    pub path: Option<PathBuf>,
    /// The bytes in memory: the original for a message just sent or an
    /// image in the input, a thumbnail for a chat read back
    pub bytes: Option<Arc<[u8]>>,
}

impl ImageSource {
    /// Whether there is anything to read.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.path.is_none() && self.bytes.is_none()
    }

    /// The best bytes there are: the file when it reads, within
    /// [`MOST_IMAGE_BYTES`], else the bytes in memory. Reads a file: call
    /// it off a window's thread.
    #[must_use]
    pub fn read(&self) -> Option<Arc<[u8]>> {
        self.path
            .as_deref()
            .and_then(read_bounded)
            .map(Arc::from)
            .or_else(|| self.bytes.clone())
    }
}

/// The bytes of `path`, when it is a file no larger than
/// [`MOST_IMAGE_BYTES`].
fn read_bounded(path: &std::path::Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(MOST_IMAGE_BYTES + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 <= MOST_IMAGE_BYTES).then_some(data)
}

/// One image of the viewer's gallery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GalleryImage {
    /// Tells it from the gallery's others, and stays while it is open
    pub id: u64,
    /// Its stored name
    pub name: String,
    pub media_type: String,
    /// Size of the original in bytes
    pub bytes: u64,
    pub source: ImageSource,
}

impl GalleryImage {
    /// `PNG · 1.20 MiB`, what the viewer's bottom border says of it.
    #[must_use]
    pub fn info(&self) -> String {
        let kind = self
            .media_type
            .strip_prefix("image/")
            .unwrap_or("image")
            .to_uppercase();
        format!("{kind} \u{b7} {}", format_size(self.bytes))
    }
}

/// The image the viewer shows, for a front end that draws it: the area
/// it may use, the whole screen, to show it fitted and centered, never
/// enlarged past its pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostedImage {
    /// The cells the front end may draw it over: the whole screen, which
    /// the grid leaves as it is under the image
    pub body: Rect,
    pub image: GalleryImage,
    /// Its place in the gallery, from 0, and how many there are
    pub position: (usize, usize),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_read_first_and_the_bytes_are_the_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        std::fs::write(&path, b"original").unwrap();
        let bytes: Arc<[u8]> = Arc::from(&b"thumb"[..]);
        let both = ImageSource {
            path: Some(path),
            bytes: Some(Arc::clone(&bytes)),
        };
        assert_eq!(both.read().as_deref(), Some(&b"original"[..]));
        let gone = ImageSource {
            path: Some(dir.path().join("gone.png")),
            bytes: Some(bytes),
        };
        assert_eq!(gone.read().as_deref(), Some(&b"thumb"[..]));
        assert_eq!(ImageSource::default().read(), None);
        assert!(ImageSource::default().is_empty());
    }
}
