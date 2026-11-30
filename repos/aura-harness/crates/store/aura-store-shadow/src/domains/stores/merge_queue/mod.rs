//! [`MergeQueues`]: each repo's merge queue and its full history
//! (`merge_queues`, `merge_history`), the last store section 7.1 copies.
//! Phase 5 only copies and verifies it: the queue keeps running from its
//! files under its file locks, and nothing here touches them.
//!
//! The repos are those of the folders the registry knows (every project's
//! and agent's, removed ones too, since their queues stay on disk); each
//! repo's queue lives in `<git common dir>/aura` ([`QUEUE_DIR`]).
//!
//! - `merge_queues`: one row per repo, keyed by [`repo_key`], the queue
//!   file as stored, its live entries in it.
//! - `merge_history`: one row per committed history line, keyed by the
//!   repo's key and the line's index ([`line_key`]), the line as stored.
//!   The history only grows, so a pass sends only the new lines.
//!
//! # Failure modes
//!
//! A repo whose files exist but can't be read fails the whole listing,
//! so the pass sends nothing and deletes nothing, rather than taking the
//! repo's rows out of the copy. A repo that is gone (its folders moved or
//! deleted) has no rows locally, and the copy follows.

mod files;
mod repos;

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(MergeQueues::new(Arc::clone(at.store), at.secondary))
}

#[cfg(test)]
mod tests;

use crate::domains::{Domain, LocalRow};
use crate::domains::{Opening, Store};
use aura_db::Table;
use aura_store_db::agents::{AgentStore, RegistrySnapshot};
use aura_store_db::{RocksStore, SealCipher};
use std::path::Path;
use std::sync::Arc;

/// Each repo's merge queue file as stored, keyed by a hash of the repo's
/// common git dir.
pub const MERGE_QUEUES: Table = Table::new(40, "merge_queues");
/// Each repo's merge history, one committed line per row, keyed by the
/// repo's key and the line's index.
pub const MERGE_HISTORY: Table = Table::new(41, "merge_history");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "merge-queue",
    tables: &[MERGE_QUEUES, MERGE_HISTORY],
    open,
};

/// The queue's folder in a repo's common git dir
/// (`aura-exec-merge-queue`'s `RepoPaths::queue_dir`).
const QUEUE_DIR: &str = "aura";

/// Bytes of a repo's key.
const REPO_KEY_LEN: usize = 16;

/// What a repo's key hashes before its path, so it is no other digest.
const REPO_KEY_CONTEXT: &[u8] = b"aura merge queue repo\0";

/// The merge queues of the repos one local store's registry knows.
pub struct MergeQueues {
    store: Arc<RocksStore>,
    /// Read the registry without a snapshot: the store is a RocksDB
    /// secondary (`aura db verify`)
    secondary: bool,
}

impl MergeQueues {
    /// The merge queues of the repos `store`'s registry knows; `secondary`
    /// when it is opened as a RocksDB secondary, which takes no snapshot.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>, secondary: bool) -> Self {
        Self { store, secondary }
    }

    fn registry(&self) -> Result<RegistrySnapshot, String> {
        let registry = AgentStore::for_store(&self.store);
        let loaded = if self.secondary {
            registry.load_latest()
        } else {
            registry.load()
        };
        loaded.map_err(|e| format!("reading the registry: {e}"))
    }
}

impl Domain for MergeQueues {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let cipher = self
            .store
            .cipher()
            .ok_or_else(|| "the local store is not sealed".to_string())?;
        let registry = self.registry()?;
        let projects = registry.projects.iter().map(|p| p.folder.as_path());
        let agents = registry.agents.iter().filter_map(|a| a.folder.as_deref());
        let mut rows = Vec::new();
        for common in repos::common_dirs(projects.chain(agents)) {
            rows.extend(repo_rows(cipher, &common)?);
        }
        Ok(rows)
    }
}

/// The rows of the queue of the repo whose common git dir is `common`.
fn repo_rows(cipher: &SealCipher, common: &Path) -> Result<Vec<LocalRow>, String> {
    let read = files::read(&common.join(QUEUE_DIR))?;
    let repo = repo_key(cipher, common);
    let mut rows = Vec::with_capacity(read.history.len() + 1);
    if let Some(queue) = read.queue {
        rows.push(LocalRow {
            table: MERGE_QUEUES,
            key: repo.to_vec(),
            plain: queue,
        });
    }
    for (index, line) in (0_u64..).zip(read.history) {
        rows.push(LocalRow {
            table: MERGE_HISTORY,
            key: line_key(&repo, index),
            plain: line,
        });
    }
    Ok(rows)
}

/// A repo's key: a keyed hash of its canonical common git dir, so the
/// clear `row_key` column names no local path.
#[must_use]
fn repo_key(cipher: &SealCipher, common: &Path) -> [u8; REPO_KEY_LEN] {
    let path = common.to_string_lossy();
    let mut input = Vec::with_capacity(REPO_KEY_CONTEXT.len() + path.len());
    input.extend_from_slice(REPO_KEY_CONTEXT);
    input.extend_from_slice(path.as_bytes());
    let mut key = [0; REPO_KEY_LEN];
    for (byte, from) in key.iter_mut().zip(cipher.digest(&input)) {
        *byte = from;
    }
    key
}

/// A history line's key: its repo's, then its index big-endian, so a
/// repo's rows sort in history order.
#[must_use]
fn line_key(repo: &[u8; REPO_KEY_LEN], index: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(REPO_KEY_LEN + 8);
    key.extend_from_slice(repo);
    key.extend_from_slice(&index.to_be_bytes());
    key
}
