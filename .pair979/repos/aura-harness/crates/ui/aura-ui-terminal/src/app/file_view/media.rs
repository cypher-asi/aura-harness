//! Media files in the file view: which files are video, audio, images or
//! 3D models, and what can be said of one without reading it whole.
//!
//! Invariants:
//! - A file is media only when its extension is on the list and its
//!   first bytes are that format's signature (`aura_core_types::media`),
//!   so a program or a script given a video's name is never handed to
//!   the system's player.
//! - Only the head of a file is read ([`SNIFF_BYTES`]), and for MP4 and
//!   QuickTime the `moov` box (`mp4`), so a clip of any size opens at
//!   once and is never held in memory.

use super::mp4;
use aura_core_types::attachments::format_size;
pub use aura_core_types::media::{MediaFormat, MediaKind};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// Bytes read from the start of a file to check its signature.
const SNIFF_BYTES: usize = 64;

const _: () = assert!(MediaFormat::SIGNATURE_BYTES <= SNIFF_BYTES);

/// What a click, Enter or `o` does with a file of `kind`.
#[must_use]
pub const fn action(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video | MediaKind::Audio => "play it in the system player",
        MediaKind::Image | MediaKind::Model => "open it in the system viewer",
    }
}

/// A media file as the file view shows it: what it is and how big,
/// without its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaFile {
    /// Its format, checked against its first bytes
    pub format: MediaFormat,
    /// Its size on disk
    pub bytes: u64,
    /// Width and height in pixels, when its header says
    pub frame: Option<(u32, u32)>,
    /// How long it plays, when its header says
    pub duration: Option<Duration>,
}

impl MediaFile {
    /// What it is.
    #[must_use]
    pub const fn kind(&self) -> MediaKind {
        self.format.kind()
    }

    /// The card's first line: `Video · MP4 · 1280×720 · 0:08 · 7.89 MiB`.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut parts = vec![
            self.kind().label().to_string(),
            self.format.label().to_string(),
        ];
        if let Some((width, height)) = self.frame {
            parts.push(format!("{width}\u{d7}{height}"));
        }
        if let Some(duration) = self.duration {
            parts.push(clock(duration));
        }
        parts.push(format_size(self.bytes));
        parts.join(" \u{b7} ")
    }
}

/// `path`, `bytes` long, as media: `None` when its extension is no media
/// format's or its first bytes are not that format's signature.
pub(super) fn probe(path: &Path, bytes: u64) -> Option<MediaFile> {
    let format = MediaFormat::of_path(path)?;
    let mut file = File::open(path).ok()?;
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    (&mut file)
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    if !format.matches(&head) {
        return None;
    }
    let (frame, duration) = match format {
        MediaFormat::Mp4 | MediaFormat::QuickTime | MediaFormat::M4a => {
            mp4::probe(&mut file, bytes).map_or((None, None), |info| (info.frame, info.duration))
        }
        MediaFormat::Png | MediaFormat::Jpeg | MediaFormat::Gif | MediaFormat::WebP => {
            (image_frame(path), None)
        }
        _ => (None, None),
    };
    Some(MediaFile {
        format,
        bytes,
        frame,
        duration,
    })
}

/// An image's width and height, from its header alone.
fn image_frame(path: &Path) -> Option<(u32, u32)> {
    image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// `duration` as a clock: `0:08`, `12:34`, `1:02:03`.
pub(super) fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs() + u64::from(duration.subsec_millis() >= 500);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
