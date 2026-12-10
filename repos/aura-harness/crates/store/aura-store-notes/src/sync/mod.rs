//! Sync with aura-api (`repos/aura-api/README.md`, "Notes"): opt-in per
//! root, each root a library of the signed-in zID user. A pass
//! ([`sync_root`]) pulls the library's changes feed, scans the folder,
//! decides each path against the last state both sides agreed on
//! ([`decide::decide`] over a [`Base`]), receives what the other side
//! changed, sends what this device changed, and keeps the cursor.
//!
//! - A conflict keeps this device's file at its path and writes the
//!   other side's beside it as `<stem> (conflict <device> <YYYY-MM-DD
//!   HHMM>)<.ext>` ([`naming::conflict_name`]); the copy goes up on the
//!   next pass like any new file.
//! - A tombstone moves this device's file to the Notes trash; nothing
//!   is ever hard-deleted.
//! - No request is retried on its own: a failure reruns the whole pass,
//!   which is idempotent, after a delay its class picks
//!   ([`schedule::next_pass`]).
//!
//! The cloud is a [`SyncCloud`]: [`client::ApiCloud`] talks to aura-api,
//! and [`stub`] keeps the same contract in memory for tests. [`api`] and
//! [`wire`] hold the contract.
//!
//! # Invariants
//!
//! * Nothing this device changed is lost: an edit beats a delete, a
//!   conflict keeps both, and a file is only written over after its size
//!   and mtime are checked again against the scan.
//! * `base_version` always comes from a [`Base`], and a [`Base`] moves
//!   only for a path a pass settled; anything left behind reruns the pass.
//! * A missing root folder is skipped, never read as everything deleted;
//!   an unreadable file or folder is left alone the same way.

pub mod api;
pub mod client;
pub mod decide;
mod engine;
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
use wire::{ChangesPage, CommitEntry, CommitResult, Library};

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

/// Why a cloud call failed, in the classes the retry policy acts on ([`schedule::next_pass`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudError {
    /// Per entry: the file changed in the cloud since the version the
    /// call named (a commit's `conflict`).
    #[error("{0} changed in the cloud")]
    Changed(NotePath),
    /// Per entry: contents the call named aren't kept in the cloud yet
    /// (`missing_object`, or a 404 for an object).
    #[error("an object is missing in the cloud: {0}")]
    MissingObject(String),
    /// An object's upload or download failed, or its bytes didn't match.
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
    /// Any other status (400, 413, 500, ...).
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

    /// Whether the pass reruns after [`schedule::RERUN_SOON`]
    /// for it: the cloud moved under the pass, which the next pass sees.
    #[must_use]
    pub const fn reruns_soon(&self) -> bool {
        matches!(
            self,
            Self::Changed(_) | Self::MissingObject(_) | Self::Transfer(_)
        )
    }
}

/// aura-api's notes routes, one method per route. Batches are at most
/// [`api::MAX_ITEMS_PER_REQUEST`] items; the engine splits them.
pub trait SyncCloud: Send + Sync {
    /// Every library of the user, by name.
    ///
    /// # Errors
    /// [`CloudError`].
    fn libraries(&self) -> Result<Vec<Library>, CloudError>;

    /// The library called `name`, made when there is none.
    ///
    /// # Errors
    /// [`CloudError`].
    fn create_library(&self, name: &str) -> Result<Library, CloudError>;

    /// The page of `library`'s changes after `since`.
    ///
    /// # Errors
    /// [`CloudError`].
    fn changes(&self, library: &str, since: u64) -> Result<ChangesPage, CloudError>;

    /// Those of `hashes` the user doesn't keep yet.
    ///
    /// # Errors
    /// [`CloudError`].
    fn missing_objects(&self, hashes: &[String]) -> Result<Vec<String>, CloudError>;

    /// Keep each body under its hash, a few at once; one result each, in
    /// order.
    fn put_objects(&self, objects: &[(String, Vec<u8>)]) -> Vec<Result<(), CloudError>>;

    /// The bytes of each of `hashes`, a few at once; one result each, in
    /// order ([`CloudError::MissingObject`] for one not kept). The bytes
    /// aren't checked here.
    fn get_objects(&self, hashes: &[String]) -> Vec<Result<Vec<u8>, CloudError>>;

    /// Commit `entries` to `library`, all or nothing; one result per
    /// entry, in order.
    ///
    /// # Errors
    /// [`CloudError`]; nothing is committed then.
    fn commit(
        &self,
        library: &str,
        entries: &[CommitEntry],
    ) -> Result<Vec<CommitResult>, CloudError>;
}
