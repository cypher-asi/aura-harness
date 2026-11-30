//! [`Sessions`]: each agent's session checkpoints, the pointer to the one
//! in use, and its chat notes, the files under `<data_dir>/sessions`
//! (`aura-agent`'s `checkpoint.rs`, `aura-app`'s `chat_notes.rs`).
//!
//! Each file is a row whose plain body is a [`Stored`] manifest: the file
//! itself when small, else the blob holding it, or, over 50 MB, its hash
//! and path (D8). The blobs go through [`BlobSource`].
//!
//! # Invariants
//!
//! - Only reads `<data_dir>/sessions`; never writes or deletes there.
//! - A file over the row limit is hashed again only when its length or
//!   modified time changes; a new process hashes everything once.

mod listing;
pub(crate) mod stored;


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Sessions::new(at.store, at.data_dir))
}

#[cfg(test)]
mod tests;

pub use stored::Limits;

use crate::domains::blobs::{BlobSource, LocalBlob};
use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{RocksStore, SealCipher};
use listing::Found;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;
use stored::{read_stored, Stored};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// Each agent's session checkpoints.
pub const SESSION_CHECKPOINTS: Table = Table::new(20, "sessions");
/// Each agent's chat notes.
pub const CHAT_NOTES: Table = Table::new(21, "chat_notes");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "sessions",
    tables: &[SESSION_CHECKPOINTS, CHAT_NOTES],
    open,
};


/// A file's manifest, kept while its length and modified time stay.
#[derive(Debug, Clone)]
struct Cached {
    len: u64,
    modified: SystemTime,
    stored: Stored,
}

/// The sessions and chat notes of one data directory.
pub struct Sessions {
    data_dir: PathBuf,
    /// The local store's, for the keyed hashes; `None` when it isn't
    /// sealed, and then the domain can't be listed
    cipher: Option<Arc<SealCipher>>,
    limits: Limits,
    cache: Mutex<HashMap<PathBuf, Cached>>,
}

impl Sessions {
    /// The sessions under `data_dir`, hashed with `store`'s key.
    #[must_use]
    pub fn new(store: &RocksStore, data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            cipher: store.cipher().cloned(),
            limits: Limits::DEFAULT,
            cache: Mutex::default(),
        }
    }

    /// These sessions under other limits, for tests that can't write
    /// 50 MB files.
    ///
    /// # Panics
    /// When `limits` aren't [`Limits::is_valid`].
    #[doc(hidden)]
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        assert!(limits.is_valid(), "{limits:?}");
        self.limits = limits;
        self
    }

    /// `found`'s manifest, from the cache when its file hasn't changed;
    /// `None` when the file has gone since it was listed.
    fn stored(
        &self,
        cipher: &SealCipher,
        found: &Found,
        cache: &HashMap<PathBuf, Cached>,
    ) -> std::io::Result<Option<(PathBuf, Stored, Option<Cached>)>> {
        let path = self.data_dir.join(&found.rel);
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let modified = meta.modified().ok();
        let cacheable = meta.len() > self.limits.inline_max;
        if let (true, Some(modified)) = (cacheable, modified) {
            if let Some(hit) = cache.get(&path) {
                if hit.len == meta.len() && hit.modified == modified {
                    let stored = hit.stored.clone();
                    return Ok(Some((path, stored, Some(hit.clone()))));
                }
            }
        }
        let stored = match read_stored(cipher, &path, &found.rel, self.limits) {
            Ok(stored) => stored,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let kept = match (&stored, modified) {
            (Stored::Blob(blob), Some(modified)) if blob.len == meta.len() => Some(modified),
            (Stored::File { len, .. }, Some(modified)) if *len == meta.len() => Some(modified),
            _ => None,
        };
        let cached = kept.map(|modified| Cached {
            len: meta.len(),
            modified,
            stored: stored.clone(),
        });
        Ok(Some((path, stored, cached)))
    }
}

impl Domain for Sessions {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let cipher = self
            .cipher
            .as_deref()
            .ok_or("the local store is not sealed")?;
        let found = listing::list(&self.data_dir).map_err(|e| {
            format!(
                "listing {}: {e}",
                self.data_dir.join(listing::SESSIONS).display()
            )
        })?;
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let mut kept = HashMap::new();
        let mut rows = Vec::with_capacity(found.len());
        for file in found {
            let Some((path, stored, cached)) = self
                .stored(cipher, &file, &cache)
                .map_err(|e| format!("reading {}: {e}", file.rel))?
            else {
                continue;
            };
            if let Some(cached) = cached {
                kept.insert(path, cached);
            }
            rows.push(LocalRow {
                table: file.table,
                key: file.key.into_bytes(),
                plain: stored.encode(),
            });
        }
        *cache = kept;
        Ok(rows)
    }

    fn blobs(&self) -> Option<&dyn BlobSource> {
        Some(self)
    }
}

impl BlobSource for Sessions {
    fn blob_of(&self, table: Table, key: &[u8], plain: &[u8]) -> Option<LocalBlob> {
        let Ok(Stored::Blob(blob)) = Stored::decode(plain) else {
            return None;
        };
        let rel = listing::rel_path(table, std::str::from_utf8(key).ok()?)?;
        Some(LocalBlob {
            hash: blob.hash,
            len: blob.len,
            chunk: blob.chunk,
            pieces: blob.pieces,
            path: self.data_dir.join(rel),
        })
    }
}
