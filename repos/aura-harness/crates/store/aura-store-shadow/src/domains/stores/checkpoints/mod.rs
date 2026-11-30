//! [`FileCheckpointMeta`]: the terminal's file checkpoint metadata, each
//! turn's manifest under `checkpoints/<agent>/turns/<started_ms>.json` in
//! the data dir (`aura-app`'s `file_checkpoints`), the store section 7.1
//! copies tenth. The copies of edited files it points at, under
//! `checkpoints/<agent>/blobs/`, stay files (D7) and are never read here.
//!
//! # Rows
//!
//! `file_checkpoints`: one row per manifest, keyed by the agent's 32-byte
//! id then the turn's start in ms, big-endian (section 2.2's `(agent_id,
//! checkpoint_id)`; key order is agent, then time), its body the file's
//! bytes as stored. A manifest is rewritten whole (through a temporary
//! file and a rename) when the turn changes another file, is recorded or
//! is rewound, so its row changes with it.
//!
//! # Invariants
//!
//! - Only a folder named by an agent id's canonical hex, and in it only
//!   `turns/<n>.json` with `n` a canonical `u64`, is read: one key names
//!   one file (`7.json` and `007.json` can't both claim a key), and the
//!   app's temporary files are never copied mid-write.
//! - Nothing here writes or deletes a local file.
//!
//! # Failure modes
//!
//! No `checkpoints/` or `turns/` folder has no rows, and a manifest gone
//! between the listing and its read (deleted mid-pass) is left out. Any
//! other read error, or a manifest over [`MAX_MANIFEST_BYTES`], fails the
//! listing, so the pass fails and nothing of the copy is deleted; the next
//! pass tries again.

use crate::domains::{Domain, LocalRow};
use aura_core_types::AgentId;
use aura_db::Table;
use aura_store_db::RocksStore;
use std::ffi::OsStr;
use std::fs::{File, ReadDir};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// Each agent's file checkpoint manifests (the copies of the edited files
/// stay files).
pub const FILE_CHECKPOINTS: Table = Table::new(22, "file_checkpoints");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "file checkpoints",
    tables: &[FILE_CHECKPOINTS],
    open,
};

/// The checkpoints' folder under the data dir.
pub const CHECKPOINTS_DIR: &str = "checkpoints";

/// The largest manifest read (D8's limit); a bigger one fails the listing
/// rather than fill memory.
pub const MAX_MANIFEST_BYTES: u64 = 50 * 1024 * 1024;


/// The file checkpoint metadata kept in one data dir.
#[derive(Debug, Clone)]
pub struct FileCheckpointMeta {
    data_dir: PathBuf,
}

impl FileCheckpointMeta {
    /// The metadata kept in `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// The metadata beside `store`: the store is `<data dir>/db`, in the
    /// app and opened as a secondary by `aura db verify` alike.
    #[must_use]
    pub fn of_store(store: &RocksStore) -> Self {
        let db = store.db_handle().path();
        Self::in_data_dir(db.parent().unwrap_or(db))
    }

    /// The data dir it reads.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

impl Domain for FileCheckpointMeta {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        checkpoint_rows(&self.data_dir.join(CHECKPOINTS_DIR), MAX_MANIFEST_BYTES)
    }
}

/// Every manifest under `root`, each read up to `limit` bytes, in key
/// order.
///
/// # Errors
/// When a folder or manifest can't be read, or a manifest is over `limit`.
fn checkpoint_rows(root: &Path, limit: u64) -> Result<Vec<LocalRow>, String> {
    let mut rows = Vec::new();
    let Some(agents) = list(root)? else {
        return Ok(rows);
    };
    for entry in agents {
        let entry = entry.map_err(|e| format!("listing {}: {e}", root.display()))?;
        let Some(agent) = agent_of(&entry.file_name()) else {
            continue;
        };
        let is_dir = entry
            .file_type()
            .map_err(|e| format!("reading {}: {e}", entry.path().display()))?
            .is_dir();
        if is_dir {
            agent_rows(&entry.path().join("turns"), agent, limit, &mut rows)?;
        }
    }
    rows.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(rows)
}

/// Push each manifest in `turns`, `agent`'s, onto `rows`.
///
/// # Errors
/// As [`checkpoint_rows`].
fn agent_rows(
    turns: &Path,
    agent: AgentId,
    limit: u64,
    rows: &mut Vec<LocalRow>,
) -> Result<(), String> {
    let Some(entries) = list(turns)? else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry.map_err(|e| format!("listing {}: {e}", turns.display()))?;
        let Some(started_ms) = started_ms_of(&entry.file_name()) else {
            continue;
        };
        if let Some(plain) = read_capped(&entry.path(), limit)? {
            rows.push(LocalRow {
                table: FILE_CHECKPOINTS,
                key: row_key(agent, started_ms),
                plain,
            });
        }
    }
    Ok(())
}

/// A manifest's key: the agent's id, then the turn's start, big-endian.
fn row_key(agent: AgentId, started_ms: u64) -> Vec<u8> {
    let mut key = Vec::with_capacity(40);
    key.extend_from_slice(agent.as_bytes());
    key.extend_from_slice(&started_ms.to_be_bytes());
    key
}

/// The agent a folder named `name` is, when it is an id's canonical hex.
fn agent_of(name: &OsStr) -> Option<AgentId> {
    let name = name.to_str()?;
    AgentId::from_hex(name)
        .ok()
        .filter(|agent| agent.to_hex() == name)
}

/// The start of the turn a file named `name` is the manifest of, when it
/// is `<n>.json` with `n` a canonical `u64`.
fn started_ms_of(name: &OsStr) -> Option<u64> {
    let stem = name.to_str()?.strip_suffix(".json")?;
    stem.parse::<u64>().ok().filter(|ms| ms.to_string() == stem)
}

/// The entries of `dir`, `None` when there is no such folder.
fn list(dir: &Path) -> Result<Option<ReadDir>, String> {
    match std::fs::read_dir(dir) {
        Ok(entries) => Ok(Some(entries)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("listing {}: {e}", dir.display())),
    }
}

/// The bytes of `path`, `None` when there is no file.
///
/// # Errors
/// When it can't be read, or is over `limit` bytes.
fn read_capped(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("opening {}: {e}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("reading {}: {e}", path.display()))?;
    if u64::try_from(bytes.len()).map_or(true, |len| len > limit) {
        return Err(format!(
            "{} is over {limit} bytes; not copied",
            path.display()
        ));
    }
    Ok(Some(bytes))
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(FileCheckpointMeta::of_store(at.store))
}

#[cfg(test)]
mod tests;
