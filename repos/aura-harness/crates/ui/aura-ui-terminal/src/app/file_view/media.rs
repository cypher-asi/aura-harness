//! Media files in the file view: which files are video, audio, images or
//! 3D models, and what can be said of one without reading it whole.
//!
//! Invariants:
//! - A file is media only when its extension is on the list
//!   ([`MediaFormat::from_extension`]) and its first bytes are that
//!   format's signature ([`MediaFormat::matches`]), so a program or a
//!   script given a video's name is never handed to the system's player.
//! - Only the head of a file is read ([`SNIFF_BYTES`]), and for MP4 and
//!   QuickTime the `moov` box (`mp4`), so a clip of any size opens at
//!   once and is never held in memory.

use super::mp4;
use aura_core_types::attachments::format_size;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// Bytes read from the start of a file to check its signature.
const SNIFF_BYTES: usize = 64;

/// What a media file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// A video clip
    Video,
    /// A sound
    Audio,
    /// A still image
    Image,
    /// A 3D model
    Model,
}

impl MediaKind {
    /// The kind as a card names it: `Video`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Image => "Image",
            Self::Model => "3D model",
        }
    }

    /// What a click, Enter or `o` does with a file of this kind.
    #[must_use]
    pub const fn action(self) -> &'static str {
        match self {
            Self::Video | Self::Audio => "play it in the system player",
            Self::Image | Self::Model => "open it in the system viewer",
        }
    }
}

/// The file formats the file view knows as media.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFormat {
    /// MPEG-4 video (`.mp4`, `.m4v`)
    Mp4,
    /// QuickTime video (`.mov`)
    QuickTime,
    /// WebM video (`.webm`)
    WebM,
    /// Matroska video (`.mkv`)
    Matroska,
    /// MPEG-4 audio (`.m4a`)
    M4a,
    /// MP3 audio
    Mp3,
    /// WAV audio
    Wav,
    /// Ogg audio (`.ogg`, `.oga`, `.opus`)
    Ogg,
    /// FLAC audio
    Flac,
    /// PNG image
    Png,
    /// JPEG image
    Jpeg,
    /// GIF image
    Gif,
    /// WebP image
    WebP,
    /// Binary glTF model (`.glb`)
    Glb,
}

impl MediaFormat {
    /// The format a file named with `extension` (any case) claims to be.
    #[must_use]
    pub fn from_extension(extension: &str) -> Option<Self> {
        let format = match extension.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => Self::Mp4,
            "mov" => Self::QuickTime,
            "webm" => Self::WebM,
            "mkv" => Self::Matroska,
            "m4a" => Self::M4a,
            "mp3" => Self::Mp3,
            "wav" => Self::Wav,
            "ogg" | "oga" | "opus" => Self::Ogg,
            "flac" => Self::Flac,
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "gif" => Self::Gif,
            "webp" => Self::WebP,
            "glb" => Self::Glb,
            _ => return None,
        };
        Some(format)
    }

    /// The format `path`'s extension claims, without reading the file.
    #[must_use]
    pub fn of_path(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension()?.to_str()?)
    }

    /// What a file of this format is.
    #[must_use]
    pub const fn kind(self) -> MediaKind {
        match self {
            Self::Mp4 | Self::QuickTime | Self::WebM | Self::Matroska => MediaKind::Video,
            Self::M4a | Self::Mp3 | Self::Wav | Self::Ogg | Self::Flac => MediaKind::Audio,
            Self::Png | Self::Jpeg | Self::Gif | Self::WebP => MediaKind::Image,
            Self::Glb => MediaKind::Model,
        }
    }

    /// The format's short name: `MP4`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::QuickTime => "QuickTime",
            Self::WebM => "WebM",
            Self::Matroska => "Matroska",
            Self::M4a => "M4A",
            Self::Mp3 => "MP3",
            Self::Wav => "WAV",
            Self::Ogg => "Ogg",
            Self::Flac => "FLAC",
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::WebP => "WebP",
            Self::Glb => "glTF",
        }
    }

    /// Whether `head`, the first bytes of a file, is this format's
    /// signature.
    #[must_use]
    pub fn matches(self, head: &[u8]) -> bool {
        let at =
            |offset: usize, magic: &[u8]| head.get(offset..offset + magic.len()) == Some(magic);
        let riff = |form: &[u8]| at(0, b"RIFF") && at(8, form);
        match self {
            Self::Mp4 | Self::M4a => at(4, b"ftyp"),
            Self::QuickTime => [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"]
                .iter()
                .any(|kind| at(4, *kind)),
            Self::WebM | Self::Matroska => at(0, &[0x1a, 0x45, 0xdf, 0xa3]),
            Self::Mp3 => {
                at(0, b"ID3") || matches!(head, [0xff, second, ..] if second & 0xe0 == 0xe0)
            }
            Self::Wav => riff(b"WAVE"),
            Self::Ogg => at(0, b"OggS"),
            Self::Flac => at(0, b"fLaC"),
            Self::Png => at(0, b"\x89PNG\r\n\x1a\n"),
            Self::Jpeg => at(0, &[0xff, 0xd8, 0xff]),
            Self::Gif => at(0, b"GIF87a") || at(0, b"GIF89a"),
            Self::WebP => riff(b"WEBP"),
            Self::Glb => at(0, b"glTF"),
        }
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
