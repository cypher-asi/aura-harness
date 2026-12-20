//! [`UploadError`]: why an attachment could not be stored or read.

use aura_core_types::attachments::AttachmentLimitError;
use std::io;
use std::path::{Path, PathBuf};

/// Why an attachment could not be stored or read. No variant carries a
/// token, file bytes or a response body.
#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    /// An aura-api call failed in a way of its own (a bad answer, a copy
    /// that differs, an invalid `AURA_API_URL`)
    #[error("aura-api: {0}")]
    Api(&'static str),
    /// aura-api refused the ZID sign-in (HTTP 401)
    #[error("aura-api refused your ZID sign-in (HTTP 401); sign out and in again")]
    ApiUnauthorized,
    /// aura-api could not be reached
    #[error("aura-api at {origin} could not be reached; check your connection and AURA_API_URL")]
    ApiUnreachable {
        /// aura-api's origin
        origin: String,
    },
    /// aura-api did not answer in time
    #[error("aura-api at {origin} did not answer within {secs} s")]
    ApiTimedOut {
        /// aura-api's origin
        origin: String,
        /// The limit
        secs: u64,
    },
    /// aura-api turned a request away
    #[error(
        "aura-api refused the {request} (HTTP {status}{}){}",
        code.as_deref().map(|code| format!(", {code}")).unwrap_or_default(),
        message.as_deref().map(|message| format!(": {message}")).unwrap_or_default()
    )]
    ApiRejected {
        /// `upload` or `download`
        request: &'static str,
        /// The HTTP status
        status: u16,
        /// aura-api's error code, when it gave one
        code: Option<String>,
        /// aura-api's message, when it gave one
        message: Option<String>,
    },
    /// The local copy is gone and nobody is signed in to read aura-api's
    #[error("the local copy is gone; sign in to ZID to read it from aura-api")]
    NotSignedIn,
    /// The message's attachments break a limit
    #[error(transparent)]
    Limit(#[from] AttachmentLimitError),
    /// Reading or writing a file failed
    #[error("{}: {source}", path.display())]
    Io {
        /// The file or folder
        path: PathBuf,
        /// What failed
        source: io::Error,
    },
    /// The target folder resolves outside where uploads go
    #[error("{} leads outside the uploads folder", path.display())]
    Escape {
        /// The folder that leads out
        path: PathBuf,
    },
    /// A name that is not one plain file name
    #[error("{name:?} is not a plain file name")]
    BadName {
        /// The name as received
        name: String,
    },
    /// A stored file too big to load into memory. Never shown for an
    /// upload's size as such: uploads have no size limit, and a file this
    /// big is moved as a file instead.
    #[error("{} is too large to load into memory", path.display())]
    TooLarge {
        /// The file
        path: PathBuf,
    },
    /// A file that isn't media Aura's media store keeps
    #[error("{} is not a video, sound, image or glTF model Aura keeps", path.display())]
    NotMedia {
        /// The file
        path: PathBuf,
    },
    /// A media file over [`super::MAX_MEDIA_BYTES`]
    #[error("{} is larger than the 256 MiB Aura's media store keeps", path.display())]
    MediaTooLarge {
        /// The file
        path: PathBuf,
    },
    /// Nobody is signed in, so the media store can't be reached
    #[error("sign in to ZID to keep or play media in Aura's media store")]
    SignInNeeded,
    /// The file work took longer than [`super::IO_TIMEOUT`]
    #[error("{} took too long to write or read", path.display())]
    TimedOut {
        /// The file or folder
        path: PathBuf,
    },
}

impl UploadError {
    pub(crate) fn io(path: &Path, source: io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }

    /// Whether this is a file that isn't there.
    pub(super) fn is_missing(&self) -> bool {
        matches!(self, Self::Io { source, .. } if source.kind() == io::ErrorKind::NotFound)
    }
}
