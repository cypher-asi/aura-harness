//! Media files: which are video, audio, images or 3D models, told by
//! their extension and confirmed by their first bytes, and the link to a
//! media file kept in Aura's media store (aura-api's `/v1/media`).
//!
//! Invariants:
//! - A file is a [`MediaFormat`] only when its extension is on the list
//!   ([`MediaFormat::from_extension`]) and its first bytes are that
//!   format's signature ([`MediaFormat::matches`]): callers check both
//!   before a file is played or published, so a program given a video's
//!   name is neither.
//! - A [`MediaLink`] names one stored file by an [`UploadId`] and a name
//!   that [`sanitize_file_name`] leaves as it is: one plain path
//!   component each, so a link can't climb out of a cache folder.

#[cfg(test)]
mod tests;

use crate::attachments::{is_sanitized, UploadId};
use std::fmt;
use std::path::Path;

/// What a media file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// The kind as a person reads it: `Video`, `3D model`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Image => "Image",
            Self::Model => "3D model",
        }
    }
}

/// The file formats known as media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// Bytes from the start of a file [`Self::matches`] needs at most.
    pub const SIGNATURE_BYTES: usize = 16;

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

    /// Its media type, one aura-api's media store takes.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::QuickTime => "video/quicktime",
            Self::WebM | Self::Matroska => "video/webm",
            Self::M4a => "audio/mp4",
            Self::Mp3 => "audio/mpeg",
            Self::Wav => "audio/wav",
            Self::Ogg => "audio/ogg",
            Self::Flac => "audio/flac",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::WebP => "image/webp",
            Self::Glb => "model/gltf-binary",
        }
    }

    /// The extension a file of this format is given, without its dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::QuickTime => "mov",
            Self::WebM => "webm",
            Self::Matroska => "mkv",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::WebP => "webp",
            Self::Glb => "glb",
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

/// Where a link to stored media goes, before its id and name.
pub const MEDIA_LINK_SCHEME: &str = "aura-media:";

/// A media file kept in Aura's media store: `aura-media:<id>/<name>`,
/// the name percent-encoded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaLink {
    /// The id it is kept under
    pub media_id: UploadId,
    /// Its file name, sanitized
    pub name: String,
}

impl MediaLink {
    /// The link to `name` kept under `media_id`; `None` for a name
    /// [`sanitize_file_name`](crate::attachments::sanitize_file_name)
    /// would change.
    #[must_use]
    pub fn new(media_id: UploadId, name: &str) -> Option<Self> {
        is_sanitized(name).then(|| Self {
            media_id,
            name: name.to_string(),
        })
    }

    /// The media an `aura-media:` link names, if `url` is one.
    #[must_use]
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix(MEDIA_LINK_SCHEME)?;
        let (id, name) = rest.split_once('/')?;
        let media_id = UploadId::parse(id).ok()?;
        Self::new(media_id, &percent_decode(name)?)
    }

    /// What kind of media its name says it is.
    #[must_use]
    pub fn format(&self) -> Option<MediaFormat> {
        MediaFormat::of_path(Path::new(&self.name))
    }
}

impl fmt::Display for MediaLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{MEDIA_LINK_SCHEME}{}/", self.media_id.as_str())?;
        for byte in self.name.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'-') {
                write!(f, "{}", char::from(byte))?;
            } else {
                write!(f, "%{byte:02X}")?;
            }
        }
        Ok(())
    }
}

/// `text` with its `%XX` escapes decoded; `None` for a bad escape or
/// bytes that aren't UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let hex = tail
                .get(..2)
                .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))?;
            bytes.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            rest = tail.get(2..)?;
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}
