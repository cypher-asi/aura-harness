//! Reading what the user names to attach: a path as typed or pasted, and
//! the file it names, with its media type.

use crate::events::AttachmentData;
use aura_core_types::attachments::{image_kind, AttachmentKind, MAX_IMAGE_BYTES};
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// File extensions a pasted path must have to be read as an image.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

/// Media types of common files, by extension; others are
/// `application/octet-stream`.
const MEDIA_TYPES: &[(&str, &str)] = &[
    ("txt", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("json", "application/json"),
    ("pdf", "application/pdf"),
    ("html", "text/html"),
    ("xml", "application/xml"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("toml", "application/toml"),
    ("zip", "application/zip"),
    ("svg", "image/svg+xml"),
];

/// Media type of `bytes`, from the file signature, when it is an image
/// the model takes.
pub(super) fn media_type_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

/// The path `text` names, as a terminal pastes a dropped file or a user
/// types one: one line, maybe quoted, a `file://` URL, with `\ `-escaped
/// blanks, or starting with `~/`.
pub(super) fn typed_path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() || text.contains('\n') {
        return None;
    }
    let unquoted = ['\'', '"']
        .iter()
        .find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q))
        .unwrap_or(text);
    let path = match unquoted.strip_prefix("file://") {
        Some(url) => percent_decode(url),
        None => unquoted.replace("\\ ", " "),
    };
    match path.strip_prefix("~/") {
        Some(rest) => Some(dirs::home_dir()?.join(rest)),
        None => Some(PathBuf::from(path)),
    }
}

/// The image file a paste names, if it is one: a [`typed_path`] to an
/// existing file with an image extension.
pub(super) fn pasted_image_path(text: &str) -> Option<PathBuf> {
    let path = typed_path(text)?;
    let extension = path.extension()?.to_str()?.to_lowercase();
    (IMAGE_EXTENSIONS.contains(&extension.as_str()) && path.is_file()).then_some(path)
}

/// `%20`-style escapes of a `file://` URL decoded; bad escapes are kept.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escaped {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A file picked to attach: read when it is small, else named by its
/// path.
#[derive(Debug)]
pub(super) struct PickedFile {
    pub name: String,
    pub kind: AttachmentKind,
    pub media_type: String,
    pub data: AttachmentData,
}

/// Pick `path` to attach. A file has no size limit (the user's decision;
/// see `aura_core_types::attachments`), so its size is never a reason to
/// refuse it, and a big one is never read here: this runs on the UI's
/// thread, and the UI holds what it reads. Only a file of at most
/// [`MAX_IMAGE_BYTES`] is read, to show it as an image when it is one the
/// model takes; a larger one keeps its path and is copied from disk when
/// its message is stored. An image too large for the model is a file.
///
/// # Errors
/// Why it can't be attached: not a file, or unreadable.
pub(super) fn read_picked(path: &Path) -> Result<PickedFile, String> {
    let shown = path.display();
    let unreadable = |e: std::io::Error| format!("Cannot read {shown}: {e}");
    let meta = std::fs::metadata(path).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(format!("{shown} is not a file"));
    }
    let name = path
        .file_name()
        .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
    if meta.len() > MAX_IMAGE_BYTES {
        return by_path(path, name, meta.len()).map_err(unreadable);
    }
    let data = std::fs::read(path).map_err(unreadable)?;
    let size = data.len() as u64;
    let (kind, media_type) = match media_type_of(&data) {
        Some(image) => (image_kind(size), image.to_string()),
        None => (
            AttachmentKind::File,
            media_type_by_extension(path).to_string(),
        ),
    };
    Ok(PickedFile {
        name,
        kind,
        media_type,
        data: data.into(),
    })
}

/// The file at `path`, of `bytes` bytes, attached by its path: only its
/// first bytes are read, to name its media type.
fn by_path(path: &Path, name: String, bytes: u64) -> std::io::Result<PickedFile> {
    let mut head = [0_u8; 16];
    let mut read = 0;
    let mut file = std::fs::File::open(path)?;
    while read < head.len() {
        match file.read(&mut head[read..])? {
            0 => break,
            n => read += n,
        }
    }
    let media_type = media_type_of(&head[..read]).unwrap_or_else(|| media_type_by_extension(path));
    Ok(PickedFile {
        name,
        kind: AttachmentKind::File,
        media_type: media_type.to_string(),
        data: AttachmentData::File {
            // The app may not share the directory a relative path is from.
            path: std::path::absolute(path)?,
            bytes,
        },
    })
}

/// The media type `path`'s extension suggests.
fn media_type_by_extension(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    MEDIA_TYPES
        .iter()
        .find(|(ext, _)| *ext == extension)
        .map_or("application/octet-stream", |(_, media)| media)
}
