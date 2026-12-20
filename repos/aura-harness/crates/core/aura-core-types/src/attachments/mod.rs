//! Files and images a user attaches to a message.
//!
//! The bytes of an attachment live in an upload store and, once its turn
//! starts, in the agent's workspace under [`UPLOADS_DIR`]. Everything
//! else (prompts, queue files, the record) carries an [`AttachmentRef`]:
//! the upload it belongs to, its sanitized name, its media type, its kind
//! and its size.
//!
//! ## Invariants
//!
//! - An [`UploadId`] is `1..=40` chars of `[0-9a-f-]`, so it is always one
//!   plain path component.
//! - An [`AttachmentRef`]'s `name` is what [`sanitize_file_name`] returns:
//!   one plain path component, never `.`, `..` or hidden.
//! - The workspace path of an attachment is derived
//!   ([`AttachmentRef::workspace_path`]), never stored as free text.
//!
//! ## No size limit on files
//!
//! A file a user attaches has no size limit, and neither do a message's
//! attachments together. This is the user's decision of 2026-12-20
//! ("remove limit of 10 mb for file uploads should be no limit"), and it
//! overrides the repo rule about size limits on reads and writes for
//! this path. `MAX_FILE_BYTES` and `MAX_TOTAL_BYTES` (10 MiB each) used
//! to be here; do not add them, or any other cap on a file's size, back.
//!
//! What keeps that safe is how the bytes travel, not a cap: a file is
//! never held whole in memory. It is copied from disk to disk in steps
//! (`aura-exec-tools::uploads`), goes to a cloud member's machine in
//! parts, and to aura-api in parts. Code that handles an attachment's
//! bytes must keep to that: read a whole attachment into memory only when
//! it is an image the model takes, which [`MAX_IMAGE_BYTES`] bounds.
//!
//! What remains are the counts ([`MAX_ATTACHMENTS`], [`MAX_IMAGES`]) and
//! the size of an image the model sees ([`MAX_IMAGE_BYTES`], the
//! provider's own); a larger image is attached as a file
//! ([`image_kind`]).

mod limits;
mod names;
mod note;
#[cfg(test)]
mod tests;

pub use limits::{check_limits, image_kind, AttachmentLimitError, AttachmentSize};
pub use names::{dedupe_names, is_sanitized, sanitize_file_name, MAX_NAME_BYTES};
pub use note::{attachments_note, format_size, with_attachments_note};

use serde::{Deserialize, Serialize};
use std::fmt;

/// Most attachments on one message.
pub const MAX_ATTACHMENTS: usize = 10;

/// Most images on one message, which keeps a model request well under the
/// provider's total size limit.
pub const MAX_IMAGES: usize = 5;

/// Largest image the model is shown, in bytes: 3.75 MiB is 5 MiB once
/// base64-encoded, the most Anthropic takes per image. A larger image is
/// attached as a file ([`image_kind`]), never refused. It is also the
/// most of an attachment that is ever held in memory: anything larger
/// travels as a file on disk.
pub const MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024 + 768 * 1024;

// No `MAX_FILE_BYTES` and no `MAX_TOTAL_BYTES`: files have no size limit,
// by the user's decision (see "No size limit on files" above).

/// Folder in an agent's workspace that holds its uploads, one subfolder
/// per message. It is ignored by git (a `.gitignore` of `*` in it).
pub const UPLOADS_DIR: &str = ".aura/uploads";

/// Whether an attachment goes to the model as an image or as a file the
/// agent reads from its workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    /// A PNG, JPEG, GIF or WebP image, shown to the model
    Image,
    /// Any other file, put where the agent can read it
    File,
}

impl AttachmentKind {
    /// The word of its chip in the input: `image` or `file`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::File => "file",
        }
    }

    /// `[image N]` or `[file N]`, the chip that stands for attachment
    /// `label` in a message's text.
    #[must_use]
    pub fn chip(self, label: usize) -> String {
        format!("[{} {label}]", self.word())
    }
}

/// The upload one message's attachments share: `<unix-ms>-<6 hex>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UploadId(String);

/// Why a string is not an [`UploadId`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid upload id {0:?}: expected 1 to 40 of 0-9, a-f and -")]
pub struct InvalidUploadId(pub String);

impl UploadId {
    /// Longest id accepted.
    const MAX_LEN: usize = 40;

    /// A new id for an upload made at `now_ms` (ms since the epoch).
    #[must_use]
    pub fn generate(now_ms: u64) -> Self {
        let random = uuid::Uuid::new_v4();
        let bytes = random.as_bytes();
        Self(format!(
            "{now_ms}-{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2]
        ))
    }

    /// Read an id, refusing anything that is not one plain path component
    /// of `[0-9a-f-]`.
    ///
    /// # Errors
    /// [`InvalidUploadId`] when `text` is empty, too long or has another
    /// character.
    pub fn parse(text: &str) -> Result<Self, InvalidUploadId> {
        let valid = !text.is_empty()
            && text.len() <= Self::MAX_LEN
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-');
        if valid {
            Ok(Self(text.to_string()))
        } else {
            Err(InvalidUploadId(text.to_string()))
        }
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for UploadId {
    type Error = InvalidUploadId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<UploadId> for String {
    fn from(id: UploadId) -> Self {
        id.0
    }
}

impl fmt::Display for UploadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One attachment of a message, without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    /// The upload of the message it came with
    pub upload_id: UploadId,
    /// File name, sanitized ([`sanitize_file_name`])
    pub name: String,
    /// MIME type, e.g. `image/png` or `application/pdf`
    pub media_type: String,
    /// Image or file
    pub kind: AttachmentKind,
    /// Size in bytes
    pub bytes: u64,
    /// Number of its chip in the message's text (`[file 2]`); 0 when the
    /// text has none
    #[serde(default, skip_serializing_if = "is_zero")]
    pub label: usize,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde passes a reference
const fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl AttachmentRef {
    /// Where it is in the agent's workspace, relative to the workspace:
    /// `.aura/uploads/<upload id>/<name>`.
    #[must_use]
    pub fn workspace_path(&self) -> String {
        format!("{UPLOADS_DIR}/{}/{}", self.upload_id, self.name)
    }

    /// Its chip in the message's text, when it has one.
    #[must_use]
    pub fn chip(&self) -> Option<String> {
        (self.label > 0).then(|| self.kind.chip(self.label))
    }
}
