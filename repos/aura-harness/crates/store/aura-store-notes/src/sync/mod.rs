//! Sync with textcat's cloud, rebuilt from `textcat-sync`: opt-in per
//! root, each root a cloud "library". Every pass lists this device's
//! files and the cloud's, and settles each path three ways
//! ([`reconcile::decide`]) against what both had at the last sync.
//!
//! - A conflict keeps this device's file where it is and saves the
//!   cloud's beside it as `name (conflict <device> <date>).ext`; the copy
//!   goes up on the next pass like any new file.
//! - A deletion in the cloud moves this device's file to the trash.
//! - A pass polls every [`FOCUSED_POLL`] while Notes is in front and
//!   every [`BACKGROUND_POLL`] otherwise.
//! - No request is retried on its own. As in textcat, a failure reruns
//!   the whole pass, which is idempotent, after a delay its class picks
//!   ([`schedule::next_pass`]).
//!
//! The cloud is a [`SyncCloud`]: the HTTP client for textcat's cloud
//! service implements it, and tests use a fake. [`api`] holds what is
//! known of that service's contract.
//!
//! # Invariants
//!
//! * Nothing this device changed is lost: a deletion loses to a change,
//!   and a conflict keeps both.
//! * The synced state (`base`) moves only for paths a pass settled; a
//!   failed upload or download leaves it, so the next pass tries again.
//! * Uploads and downloads name the hash they expect the other side to
//!   hold, so a change landing mid-pass is a conflict, not an overwrite.

pub mod api;
mod engine;
pub mod reconcile;
pub mod schedule;

#[cfg(test)]
mod tests;

pub use engine::{sync_root, Failure, Pass, PassReport};

use aura_core_notes::NotePath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// Time between passes while Notes is in front.
pub const FOCUSED_POLL: Duration = Duration::from_secs(5);
/// Time between passes otherwise.
pub const BACKGROUND_POLL: Duration = Duration::from_secs(60);

/// How long to wait before the next pass.
#[must_use]
pub const fn poll_interval(focused: bool) -> Duration {
    if focused {
        FOCUSED_POLL
    } else {
        BACKGROUND_POLL
    }
}

/// A file in a cloud library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    /// Where it is in the library
    pub path: NotePath,
    /// Its content's hash (blake3, hex)
    pub hash: String,
}

/// Why a cloud call failed, in the classes textcat's retry policy acts
/// on ([`schedule::next_pass`]).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudError {
    /// Per entry: the file changed in the cloud since the hash the call
    /// named (textcat's `conflict`).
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

/// A cloud of libraries, as textcat's service keeps them.
pub trait SyncCloud: Send + Sync {
    /// Every file of `library`.
    ///
    /// # Errors
    /// [`CloudError`].
    fn list(&self, library: &str) -> Result<Vec<RemoteFile>, CloudError>;

    /// The content of `path` in `library`.
    ///
    /// # Errors
    /// [`CloudError`].
    fn get(&self, library: &str, path: &NotePath) -> Result<Vec<u8>, CloudError>;

    /// Store `bytes` at `path`, which holds `expected` now (`None` for a
    /// new file); returns the stored hash.
    ///
    /// # Errors
    /// [`CloudError::Changed`] when it doesn't hold `expected`.
    fn put(
        &self,
        library: &str,
        path: &NotePath,
        bytes: &[u8],
        expected: Option<&str>,
    ) -> Result<String, CloudError>;

    /// Delete `path`, which holds `expected` now.
    ///
    /// # Errors
    /// [`CloudError::Changed`] when it doesn't hold `expected`.
    fn delete(&self, library: &str, path: &NotePath, expected: &str) -> Result<(), CloudError>;
}

/// One root's sync: its library and what both sides held at the last
/// sync, by path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncState {
    /// The cloud library the root syncs with
    pub library: String,
    /// Each path's hash at the last sync
    pub base: BTreeMap<NotePath, String>,
}

impl SyncState {
    /// A root newly linked to `library`, never synced.
    #[must_use]
    pub fn linked(library: impl Into<String>) -> Self {
        Self {
            library: library.into(),
            base: BTreeMap::new(),
        }
    }

    /// The state kept in `file`; `None` when there is none or it can't
    /// be read.
    #[must_use]
    pub fn load(file: &Path) -> Option<Self> {
        let bytes = std::fs::read(file).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Keep it in `file`.
    ///
    /// # Errors
    /// Encoding and IO failures.
    pub fn save(&self, file: &Path) -> crate::Result<()> {
        let json = serde_json::to_vec(self).map_err(|source| crate::NotesStoreError::Json {
            context: "writing a sync state",
            source,
        })?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(crate::error::io("creating", dir))?;
        }
        crate::atomic::write_atomic(file, &json)
    }
}

/// The name a conflict copy of `name` gets: `Plan (conflict laptop
/// 2026-12-09).md`.
#[must_use]
pub fn conflict_name(name: &str, device: &str, date: &str) -> String {
    let device: String = device
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    match name.rfind('.') {
        Some(dot) if dot > 0 => format!(
            "{} (conflict {device} {date}){}",
            &name[..dot],
            &name[dot..]
        ),
        _ => format!("{name} (conflict {device} {date})"),
    }
}
