//! Media too large for one request: generated video, sound, images and
//! 3D models, kept in the private Blob store as parts plus a manifest.
//!
//! A Vercel Function takes and returns at most 4.5 MB a request, and
//! Blob's own multipart upload wants parts of at least 5 MB, so a clip of
//! tens of MB can't pass through aura-api whole. It is sent and read
//! back as parts of [`PART_BYTES`], each its own Blob object, and the
//! manifest says how many there are and what they add up to.
//!
//! # Invariants
//!
//! - Every key starts with `media/<owner>/<media_id>/<name>/`, the owner
//!   being [`crate::uploads::owner`] of the signed-in user, so one user
//!   can never name another's media. The id and name follow the uploads'
//!   rules ([`UploadId`], [`FileName`]), so a key has exactly five
//!   segments: the last is `manifest.json` or a part's number.
//! - Media is complete once its manifest is stored, and never changes
//!   after: the manifest is written last, never over another, and a part
//!   is refused once the manifest is there. Before it, a part may be sent
//!   again, so a retry after a lost answer succeeds.
//! - Every part but the last is exactly [`PART_BYTES`]; the manifest's
//!   `parts` follows from its `bytes`. aura-api can't read every part
//!   back within one request, so the reader checks the parts' sizes and
//!   the SHA-256 the manifest gives.

#[cfg(test)]
mod tests;

use crate::auth::ZosUserId;
use crate::uploads::{owner, FileName, UploadId, VERCEL_FILE_LIMIT};
use serde::{Deserialize, Serialize};

/// The size of every part but the last: 4 MiB, which a Vercel Function
/// takes and returns.
pub const PART_BYTES: usize = VERCEL_FILE_LIMIT;
/// The largest media file kept: 256 MiB.
pub const MEDIA_LIMIT: u64 = 256 * 1024 * 1024;
/// The most parts a media file has.
pub const MAX_PARTS: u32 = 64;
/// The largest manifest read from a request or from Blob.
pub const MANIFEST_LIMIT: usize = 4096;

const _: () = assert!(MEDIA_LIMIT == MAX_PARTS as u64 * PART_BYTES as u64);

/// The content types media may have.
pub const MEDIA_TYPES: [&str; 13] = [
    "video/mp4",
    "video/webm",
    "video/quicktime",
    "audio/mpeg",
    "audio/mp4",
    "audio/wav",
    "audio/ogg",
    "audio/flac",
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "model/gltf-binary",
];

/// Why media, a part of it or its manifest was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    /// The part number isn't one of `0` to `MAX_PARTS - 1`.
    #[error("the part must be a number from 0 to 63")]
    BadPart,
    /// The manifest isn't one.
    #[error("the manifest {0}")]
    BadManifest(&'static str),
    /// The content type isn't a media type.
    #[error("content_type must be a video, audio, image or glTF type aura-api keeps")]
    UnsupportedType,
    /// A part over [`PART_BYTES`], or media over [`MEDIA_LIMIT`].
    #[error("{0}")]
    TooLarge(&'static str),
    /// The media is complete: its parts can't change.
    #[error("this media is complete; send it under a new media id")]
    Complete,
    /// A part with nothing in it.
    #[error("the part is empty")]
    Empty,
    /// The body broke off before its end.
    #[error("the body could not be read")]
    Unreadable,
}

/// What a client sends to complete media, once every part is stored.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMedia {
    /// The whole file's size.
    pub bytes: u64,
    /// Its media type, one of [`MEDIA_TYPES`].
    pub content_type: String,
    /// The SHA-256 of the whole file, lowercase hex.
    pub sha256: String,
}

/// What complete media is: kept as `manifest.json` beside its parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The whole file's size.
    pub bytes: u64,
    /// Its media type.
    pub content_type: String,
    /// The SHA-256 of the whole file, lowercase hex.
    pub sha256: String,
    /// The size of every part but the last.
    pub part_bytes: u64,
    /// How many parts there are.
    pub parts: u32,
}

impl Manifest {
    /// The manifest of `media`, checked.
    ///
    /// # Errors
    /// [`MediaError::BadManifest`] for no bytes or a SHA-256 that isn't
    /// 64 lowercase hex digits, [`MediaError::UnsupportedType`] for a
    /// type not in [`MEDIA_TYPES`], [`MediaError::TooLarge`] past
    /// [`MEDIA_LIMIT`].
    pub fn new(media: NewMedia) -> Result<Self, MediaError> {
        if media.bytes == 0 {
            return Err(MediaError::BadManifest("must have bytes"));
        }
        if media.bytes > MEDIA_LIMIT {
            return Err(MediaError::TooLarge("media may be at most 256 MiB"));
        }
        let content_type = media.content_type.trim().to_ascii_lowercase();
        if !MEDIA_TYPES.contains(&content_type.as_str()) {
            return Err(MediaError::UnsupportedType);
        }
        let hex = media.sha256.len() == 64
            && media
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex {
            return Err(MediaError::BadManifest(
                "sha256 must be 64 lowercase hex digits",
            ));
        }
        let part_bytes = PART_BYTES as u64;
        let parts = u32::try_from(media.bytes.div_ceil(part_bytes))
            .map_err(|_| MediaError::TooLarge("media may be at most 256 MiB"))?;
        Ok(Self {
            bytes: media.bytes,
            content_type,
            sha256: media.sha256,
            part_bytes,
            parts,
        })
    }
}

/// The part number `raw`, from `0` to [`MAX_PARTS`] `- 1`.
///
/// # Errors
/// [`MediaError::BadPart`] for anything else.
pub fn part_number(raw: &str) -> Result<u32, MediaError> {
    let plain = !raw.is_empty() && raw.len() <= 2 && raw.bytes().all(|b| b.is_ascii_digit());
    let part = plain
        .then(|| raw.parse::<u32>().ok())
        .flatten()
        .ok_or(MediaError::BadPart)?;
    (part < MAX_PARTS && (part == 0 || !raw.starts_with('0')))
        .then_some(part)
        .ok_or(MediaError::BadPart)
}

/// Where `user`'s media `id`/`name` is kept, with no trailing `/`.
fn root(user: &ZosUserId, id: &UploadId, name: &FileName) -> String {
    format!("media/{}/{}/{}", owner(user), id.as_str(), name.as_str())
}

/// The Blob pathname of the manifest of `user`'s media `id`/`name`.
#[must_use]
pub fn manifest_key(user: &ZosUserId, id: &UploadId, name: &FileName) -> String {
    format!("{}/manifest.json", root(user, id, name))
}

/// The Blob pathname of part `part` of `user`'s media `id`/`name`.
#[must_use]
pub fn part_key(user: &ZosUserId, id: &UploadId, name: &FileName, part: u32) -> String {
    format!("{}/{part}", root(user, id, name))
}
