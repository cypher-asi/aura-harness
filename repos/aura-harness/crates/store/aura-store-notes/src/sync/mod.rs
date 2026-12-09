//! Sync with textcat's cloud, rebuilt from `textcat-sync`: opt-in per
//! root, each root a cloud library. A pass runs textcat's steps
//! ([`sync_root`]): pull the library's changes feed, scan the folder,
//! decide each path against the last state both sides agreed on
//! ([`decide::decide`] over a [`Base`]), receive what the cloud changed,
//! send what this device changed, and keep the cursor.
//!
//! - A conflict keeps this device's file at its path and writes the
//!   cloud's beside it as `<stem> (conflict <device> <YYYY-MM-DD
//!   HHMM>)<.ext>` ([`naming::conflict_name`]); the copy goes up on the
//!   next pass like any new file.
//! - A tombstone in the cloud moves this device's file to the Notes
//!   trash; nothing is ever hard-deleted.
//! - No request is retried on its own. As in textcat, a failure reruns
//!   the whole pass, which is idempotent, after a delay its class picks
//!   ([`schedule::next_pass`]).
//!
//! The cloud is a [`SyncCloud`]: [`http::HttpCloud`] talks to textcat's
//! service, and [`stub`] keeps the same contract in memory for tests.
//! [`api`] and [`wire`] hold the contract.
//!
//! # Invariants
//!
//! * Nothing this device changed is lost: an edit beats a delete, a
//!   conflict keeps both, and a file is only written over after its size
//!   and mtime are checked again against the scan.
//! * `baseVersion` always comes from a [`Base`], and a [`Base`] moves only
//!   for a path a pass settled; anything left behind reruns the pass.
//! * A missing root folder is skipped, never read as everything deleted;
//!   an unreadable file or folder is left alone the same way, and so is
//!   a path on disk that the scan doesn't walk (dot-files, the folders in
//!   [`api::SKIPPED_FOLDERS`]) or doesn't read (over
//!   [`api::MAX_OBJECT_BYTES`]).

pub mod api;
pub mod decide;
mod engine;
pub mod http;
pub mod naming;
pub mod schedule;
mod state;
#[doc(hidden)]
pub mod stub;
pub mod wire;

#[cfg(test)]
mod tests;

pub use engine::{sync_root, Failure, Pass, PassReport};
pub use state::{Base, Stamp, SyncState};

use aura_core_notes::NotePath;
use std::time::Duration;
use wire::{
    ChangesPage, CommitEntry, CommitResult, DownloadTarget, Library, ObjectRef, UploadTarget,
};

/// Time between passes while Notes is in front.
pub const FOCUSED_POLL: Duration = Duration::from_secs(5);
/// Time between passes otherwise.
pub const BACKGROUND_POLL: Duration = Duration::from_secs(60);
/// How often a pass reads the whole feed again from 0, to catch a slow
/// commit that landed below a cursor already passed.
pub const FULL_READ_EVERY: Duration = Duration::from_secs(600);

/// How long to wait before the next pass.
#[must_use]
pub const fn poll_interval(focused: bool) -> Duration {
    if focused {
        FOCUSED_POLL
    } else {
        BACKGROUND_POLL
    }
}

/// Why a cloud call failed, in the classes textcat's retry policy acts
/// on ([`schedule::next_pass`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudError {
    /// Per entry: the file changed in the cloud since the version the
    /// call named (textcat's `conflict`).
    #[error("{0} changed in the cloud")]
    Changed(NotePath),
    /// Per entry: an object the call named isn't in the cloud, or isn't
    /// confirmed yet (`missing_object`, or a 404 from download-urls).
    #[error("an object is missing in the cloud: {0}")]
    MissingObject(String),
    /// A Blob upload or download failed, or its bytes didn't match.
    #[error("a transfer failed: {0}")]
    Transfer(String),
    /// 401: not signed in, or the sign-in lapsed.
    #[error("not signed in to the cloud")]
    SignedOut,
    /// 404 on a library route: the library was deleted, or isn't this
    /// account's.
    #[error("the cloud library {0} is gone")]
    LibraryGone(String),
    /// 502, 503 or 504, no connection, or a timeout.
    #[error("the cloud is unreachable: {0}")]
    Offline(String),
    /// Any other status (400, 409, 413, 500, ...).
    #[error("the cloud refused it ({status} {code:?}): {message}")]
    Refused {
        /// The HTTP status
        status: u16,
        /// The body's code
        code: api::ErrorCode,
        /// The body's message, for people
        message: String,
    },
}

impl CloudError {
    /// Whether this failure ends the whole pass rather than one path:
    /// every further request would fail the same way.
    #[must_use]
    pub const fn ends_pass(&self) -> bool {
        matches!(
            self,
            Self::SignedOut | Self::LibraryGone(_) | Self::Offline(_)
        )
    }

    /// Whether textcat reruns the pass after [`schedule::RERUN_SOON`]
    /// for it: the cloud moved under the pass, which the next pass sees.
    #[must_use]
    pub const fn reruns_soon(&self) -> bool {
        matches!(
            self,
            Self::Changed(_) | Self::MissingObject(_) | Self::Transfer(_)
        )
    }
}

/// textcat's cloud, one method per route. Batches are at most
/// [`api::MAX_ITEMS_PER_REQUEST`] items; the engine splits them.
pub trait SyncCloud: Send + Sync {
    /// Every library of the account, by name.
    ///
    /// # Errors
    /// [`CloudError`].
    fn libraries(&self) -> Result<Vec<Library>, CloudError>;

    /// A new library called `name` (suffixed `" (2)"` and so on when
    /// taken).
    ///
    /// # Errors
    /// [`CloudError`]; 409 `name_taken` after `" (50)"`.
    fn create_library(&self, name: &str) -> Result<Library, CloudError>;

    /// Delete `library` with all its files and history.
    ///
    /// # Errors
    /// [`CloudError`].
    fn delete_library(&self, library: &str) -> Result<(), CloudError>;

    /// The page of `library`'s changes after `since`.
    ///
    /// # Errors
    /// [`CloudError`].
    fn changes(&self, library: &str, since: u64) -> Result<ChangesPage, CloudError>;

    /// Where to PUT those of `objects` the account doesn't hold yet.
    ///
    /// # Errors
    /// [`CloudError`]; 413 `too_large` or `quota_exceeded`.
    fn upload_urls(&self, objects: &[ObjectRef]) -> Result<Vec<UploadTarget>, CloudError>;

    /// Where to GET each of `hashes`, in any order.
    ///
    /// # Errors
    /// [`CloudError::MissingObject`] when any hash is unknown.
    fn download_urls(&self, hashes: &[String]) -> Result<Vec<DownloadTarget>, CloudError>;

    /// PUT each body to its target, a few at once; one result each, in
    /// order.
    fn put_blobs(&self, uploads: &[(UploadTarget, Vec<u8>)]) -> Vec<Result<(), CloudError>>;

    /// GET each target, a few at once; one result each, in order. The
    /// bytes aren't checked here.
    fn get_blobs(&self, downloads: &[DownloadTarget]) -> Vec<Result<Vec<u8>, CloudError>>;

    /// Commit `entries` to `library` from the device called `device`;
    /// one result per entry, in order.
    ///
    /// # Errors
    /// [`CloudError`]. A 400 may leave earlier entries committed.
    fn commit(
        &self,
        library: &str,
        entries: &[CommitEntry],
        device: Option<&str>,
    ) -> Result<Vec<CommitResult>, CloudError>;
}
