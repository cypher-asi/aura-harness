//! What an upload may be, and where it is kept.
//!
//! # Invariants
//!
//! - An [`UploadId`] is 1 to 40 of `0-9`, `a-f` and `-`; a [`FileName`] is
//!   one plain file name of 1 to 100 bytes. Neither can be `.` or `..` or
//!   hold a `/`, so a [`key`] always has exactly four segments.
//! - Whole objects use `uploads/<owner>/<upload_id>/<name>`. Multipart
//!   objects use `upload-parts/<owner>/<upload_id>/<name>/` followed by
//!   a part number or `manifest.json`. Both derive the [`owner`] from the
//!   signed-in zOS user id, so one user cannot name another's object.
//! - An image is at most [`IMAGE_LIMIT`] bytes and starts with its
//!   format's signature. Other files are `application/octet-stream`;
//!   those too large for one request are kept as [`parts`].

pub mod parts;

#[cfg(test)]
mod tests;

use crate::auth::ZosUserId;
use sha2::{Digest, Sha256};
use std::fmt;

/// The largest image accepted: 3.75 MiB.
pub const IMAGE_LIMIT: usize = 3_932_160;
/// Server limit for one file request body or one whole-object read: 10 MiB.
/// User decision (2026-12-20): “remove limit of 10 mb for file uploads should be no limit”.
/// Larger files are kept as [`parts`]; do not reintroduce a total file-size cap.
pub const FILE_LIMIT: usize = 10 * 1024 * 1024;
/// Vercel limit for one file request body or one part: 4 MiB, below the
/// host's 4.5 MB request and non-streamed response limits. Like [`FILE_LIMIT`],
/// this is not a total file-size cap: larger files use [`parts`].
pub const VERCEL_FILE_LIMIT: usize = 4 * 1024 * 1024;

// Vercel's 4.5 MB, read as 4,500,000 bytes (the stricter reading of 4.5
// MiB), must hold a whole part; every image must fit too.
const _: () = assert!(VERCEL_FILE_LIMIT < 4_500_000 && IMAGE_LIMIT < VERCEL_FILE_LIMIT);

/// The longest upload id, in characters.
const ID_MAX: usize = 40;
/// The longest file name, in UTF-8 bytes.
const NAME_MAX: usize = 100;
/// Characters no file name may hold (Windows' reserved set and `/`).
const NAME_FORBIDDEN: &[char] = &['/', '\\', '<', '>', ':', '"', '|', '?', '*'];

/// Why an upload was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadError {
    /// The upload id isn't 1 to 40 of `0-9`, `a-f` and `-`.
    #[error("upload_id must be 1 to 40 characters of 0-9, a-f and -")]
    BadId,
    /// The name isn't one plain file name.
    #[error("name {0}")]
    BadName(&'static str),
    /// The path couldn't be read as an id and a name.
    #[error("the path must be /v1/uploads/<upload_id>/<name> in UTF-8")]
    BadPath,
    /// A part number is not a canonical decimal of at most nine digits.
    #[error("the part must be 0 or up to nine decimal digits with no leading zero")]
    BadPart,
    /// The completion manifest broke a rule.
    #[error("the manifest {0}")]
    BadManifest(&'static str),
    /// Completed uploads no longer accept parts or another manifest.
    #[error("this upload is complete; send it under a new upload id")]
    Complete,
    /// There is nothing to store.
    #[error("the body is empty")]
    Empty,
    /// The body broke off before its end.
    #[error("the body could not be read")]
    Unreadable,
    /// The `Content-Type` is missing or not one that is accepted.
    #[error("Content-Type must be image/png, image/jpeg, image/gif, image/webp or application/octet-stream")]
    UnsupportedType,
    /// The body isn't the image its `Content-Type` says.
    #[error("the body is not a {0} image")]
    NotThatImage(&'static str),
    /// The body is over the type's limit.
    #[error("{kind} may be at most {limit} bytes")]
    TooLarge {
        /// `an image` or `a file`.
        kind: &'static str,
        /// The limit, in bytes.
        limit: usize,
    },
}

/// An upload's id, as the app made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadId(String);

impl UploadId {
    /// `raw`, if it is 1 to 40 of `0-9`, `a-f` and `-`.
    ///
    /// # Errors
    /// [`UploadError::BadId`] otherwise.
    pub fn parse(raw: &str) -> Result<Self, UploadError> {
        let ok = (1..=ID_MAX).contains(&raw.len())
            && raw
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f' | b'-'));
        ok.then(|| Self(raw.to_string())).ok_or(UploadError::BadId)
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UploadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One plain file name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName(String);

impl FileName {
    /// `raw`, if it is 1 to 100 bytes, holds no `/ \ < > : " | ? *` and no
    /// control character, doesn't start with `.` and doesn't end with `.`
    /// or a space.
    ///
    /// # Errors
    /// [`UploadError::BadName`], saying which rule it breaks.
    pub fn parse(raw: &str) -> Result<Self, UploadError> {
        let why = if raw.is_empty() || raw.len() > NAME_MAX {
            Some("must be 1 to 100 bytes")
        } else if raw.contains(NAME_FORBIDDEN) {
            Some("must not hold / \\ < > : \" | ? or *")
        } else if raw.chars().any(char::is_control) {
            Some("must not hold control characters")
        } else if raw.starts_with('.') {
            Some("must not start with .")
        } else if raw.ends_with(['.', ' ']) {
            Some("must not end with . or a space")
        } else {
            None
        };
        why.map_or_else(
            || Ok(Self(raw.to_string())),
            |why| Err(UploadError::BadName(why)),
        )
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An image format that is accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// What an upload is, from its `Content-Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadType {
    /// An image, checked against its format's signature.
    Image(ImageFormat),
    /// Any file, `application/octet-stream`.
    File,
}

impl UploadType {
    /// The type `content_type` names, its parameters and case ignored.
    ///
    /// # Errors
    /// [`UploadError::UnsupportedType`] for none, or any other type.
    pub fn parse(content_type: Option<&str>) -> Result<Self, UploadError> {
        let essence = content_type
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .ok_or(UploadError::UnsupportedType)?;
        [
            Self::Image(ImageFormat::Png),
            Self::Image(ImageFormat::Jpeg),
            Self::Image(ImageFormat::Gif),
            Self::Image(ImageFormat::Webp),
            Self::File,
        ]
        .into_iter()
        .find(|kind| kind.as_str().eq_ignore_ascii_case(essence))
        .ok_or(UploadError::UnsupportedType)
    }

    /// Its media type, lowercase.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Image(ImageFormat::Png) => "image/png",
            Self::Image(ImageFormat::Jpeg) => "image/jpeg",
            Self::Image(ImageFormat::Gif) => "image/gif",
            Self::Image(ImageFormat::Webp) => "image/webp",
            Self::File => "application/octet-stream",
        }
    }

    /// The most bytes it may have, where a file may have `file_limit`.
    #[must_use]
    pub const fn limit(self, file_limit: usize) -> usize {
        match self {
            Self::Image(_) => IMAGE_LIMIT,
            Self::File => file_limit,
        }
    }

    /// The error for a body over [`Self::limit`].
    #[must_use]
    pub const fn too_large(self, file_limit: usize) -> UploadError {
        let kind = match self {
            Self::Image(_) => "an image",
            Self::File => "a file",
        };
        UploadError::TooLarge {
            kind,
            limit: self.limit(file_limit),
        }
    }

    /// Whether `bytes` can be this type: an image must start with its
    /// format's signature; a file may be anything.
    ///
    /// # Errors
    /// [`UploadError::NotThatImage`] for an image that doesn't.
    pub fn check(self, bytes: &[u8]) -> Result<(), UploadError> {
        let (ok, name) = match self {
            Self::File => return Ok(()),
            Self::Image(ImageFormat::Png) => (bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG"),
            Self::Image(ImageFormat::Jpeg) => (bytes.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG"),
            Self::Image(ImageFormat::Gif) => (
                bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
                "GIF",
            ),
            Self::Image(ImageFormat::Webp) => (
                bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()),
                "WebP",
            ),
        };
        if ok {
            Ok(())
        } else {
            Err(UploadError::NotThatImage(name))
        }
    }
}

/// Whose uploads these are, as it appears in their keys: the first 32
/// lowercase hex digits of the SHA-256 of the zOS user id. The id itself
/// stays out of Blob.
#[must_use]
pub fn owner(user: &ZosUserId) -> String {
    let mut digest = hex::encode(Sha256::digest(user.as_str().as_bytes()));
    digest.truncate(32);
    digest
}

/// The Blob pathname of `user`'s upload `id`/`name`:
/// `uploads/<owner>/<upload_id>/<name>`.
#[must_use]
pub fn key(user: &ZosUserId, id: &UploadId, name: &FileName) -> String {
    format!("uploads/{}/{}/{}", owner(user), id.as_str(), name.as_str())
}
