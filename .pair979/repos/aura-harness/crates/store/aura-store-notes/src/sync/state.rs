//! What a device keeps of one library between passes (textcat-sync's
//! `sync.sqlite3`), as one JSON file per root.

use aura_core_notes::NotePath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// A file's size and mtime when it was last hashed or written; a file
/// whose stamp still matches isn't hashed again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// Its size in bytes
    pub size: u64,
    /// Its mtime, in ms since the epoch
    pub mtime_ms: u64,
}

impl Stamp {
    /// The stamp of the file at `file`; `None` when there is none.
    #[must_use]
    pub fn of(file: &Path) -> Option<Self> {
        let info = std::fs::metadata(file)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        let mtime_ms = info
            .modified()
            .ok()
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });
        Some(Self {
            size: info.len(),
            mtime_ms,
        })
    }
}

/// The last state of a path both sides agreed on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Base {
    /// The cloud's version then; every `baseVersion` sent comes from it
    pub version: u32,
    /// The content's SHA-256 then; `None` for a deletion
    pub sha256: Option<String>,
    /// This device's file's stamp then; `None` when unknown
    pub local: Option<Stamp>,
}

/// One root's sync with its library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncState {
    /// The library's id
    pub library: String,
    /// The highest feed cursor read
    pub cursor: u64,
    /// When the feed was last read in full from 0, in ms since the epoch
    pub last_full_ms: u64,
    /// Each path's [`Base`]
    pub base: BTreeMap<NotePath, Base>,
}

impl SyncState {
    /// A root newly linked to `library`, never synced.
    #[must_use]
    pub fn linked(library: impl Into<String>) -> Self {
        Self {
            library: library.into(),
            ..Self::default()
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
