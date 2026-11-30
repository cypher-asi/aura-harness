//! [`CloudState`]: what the hub keeps of its cloud agents in its cloud
//! home (`AURA_HOME/cloud`): where each agent runs (`placements.json`),
//! the snapshots built (`snapshots.json`) and the work saved at each
//! machine's last sleep (`<agent hex>/at-sleep.json`), the store
//! section 7.1 copies after the traces.
//!
//! # Rows
//!
//! - `cloud_placements` and `cloud_snapshots`: the two index files, each
//!   a JSON object, flattened without knowing their types. A field whose
//!   value is an object gives a row per entry keyed `<field>/<entry>`
//!   (`agents/<hex>`, `projects/<id>`, `records/<key>`); any other field
//!   one row keyed `<field>` (`install`). Bodies are the value as compact
//!   JSON, so a change to one agent's placement sends one row.
//! - `cloud_saved_patches`: each directory named by an agent id that
//!   holds `at-sleep.json`, keyed by the agent's 32-byte id, its body the
//!   file as stored. The hub writes it to a temp file and renames it, so
//!   it is never seen half written.
//!
//! Git bundles, `changes-*.patch` recovery files, build logs and the
//! cloud build stay files (D7) and are never read. Nothing in the cloud
//! home is key material.
//!
//! # Failure modes
//!
//! A missing home or file has no rows. An index file that isn't a JSON
//! object (damaged), is over [`MAX_INDEX_BYTES`] or flattens two values
//! to one key fails the listing, so the pass fails and nothing of the copy
//! is deleted; the next pass tries again. A saved patch over
//! [`MAX_PATCH_BYTES`] is left out (D8 keeps a value that big a file), as
//! is one that vanishes while it is listed. Nothing here writes or deletes
//! a local file.

use crate::domains::{Domain, LocalRow};
use aura_core_types::AgentId;
use aura_db::Table;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// The hub's cloud placements, keyed by `<field>/<entry>`.
pub const CLOUD_PLACEMENTS: Table = Table::new(25, "cloud_placements");
/// The hub's snapshot index, keyed by `<field>/<entry>`.
pub const CLOUD_SNAPSHOTS: Table = Table::new(26, "cloud_snapshots");
/// The work saved at each cloud machine's last sleep, keyed by agent id.
pub const CLOUD_SAVED_PATCHES: Table = Table::new(27, "cloud_saved_patches");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "cloud",
    tables: &[CLOUD_PLACEMENTS, CLOUD_SNAPSHOTS, CLOUD_SAVED_PATCHES],
    open,
};

/// The placements file in the cloud home (`aura-engine-cloud`'s hub).
pub const PLACEMENTS_FILE: &str = "placements.json";

/// The snapshot index in the cloud home (`aura-engine-cloud`'s
/// `SnapshotBuilder`).
pub const SNAPSHOTS_FILE: &str = "snapshots.json";

/// The patch saved at a machine's last sleep, in its agent's directory.
pub const SAVED_PATCH_FILE: &str = "at-sleep.json";

/// The largest index file read; a bigger one fails the listing.
pub const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;

/// The largest saved patch copied; a bigger one stays a file only.
pub const MAX_PATCH_BYTES: u64 = 50 * 1024 * 1024;


/// The hub's cloud state in one cloud home.
#[derive(Debug, Clone)]
pub struct CloudState {
    home: PathBuf,
}

impl CloudState {
    /// The cloud state kept in `home` (`AURA_HOME/cloud`).
    #[must_use]
    pub fn in_dir(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    /// The cloud home it reads.
    #[must_use]
    pub fn home(&self) -> &Path {
        &self.home
    }
}

impl Domain for CloudState {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for (table, file) in [
            (CLOUD_PLACEMENTS, PLACEMENTS_FILE),
            (CLOUD_SNAPSHOTS, SNAPSHOTS_FILE),
        ] {
            if let Some(bytes) = read_index(&self.home, file)? {
                rows.extend(index_rows(table, file, &bytes)?);
            }
        }
        rows.extend(saved_patch_rows(&self.home, MAX_PATCH_BYTES)?);
        Ok(rows)
    }
}

/// What reading a file found.
enum Read {
    /// No file
    Missing,
    /// A file over the limit, not read whole
    TooBig,
    /// The file's bytes
    Bytes(Vec<u8>),
}

/// The bytes of `path` if it holds at most `limit` of them.
///
/// # Errors
/// When it is there but can't be read.
fn read_capped(path: &Path, limit: u64) -> Result<Read, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Read::Missing),
        Err(e) => return Err(format!("opening {}: {e}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("reading {}: {e}", path.display()))?;
    if u64::try_from(bytes.len()).map_or(true, |len| len > limit) {
        return Ok(Read::TooBig);
    }
    Ok(Read::Bytes(bytes))
}

/// The index file `file` in `home`, `None` when there is none.
///
/// # Errors
/// When it can't be read, or is over [`MAX_INDEX_BYTES`].
fn read_index(home: &Path, file: &str) -> Result<Option<Vec<u8>>, String> {
    match read_capped(&home.join(file), MAX_INDEX_BYTES)? {
        Read::Missing => Ok(None),
        Read::TooBig => Err(format!(
            "{file} is over {MAX_INDEX_BYTES} bytes; not copied"
        )),
        Read::Bytes(bytes) => Ok(Some(bytes)),
    }
}

/// The rows of index file `file` of `table`, its bytes `bytes`, in key
/// order.
///
/// # Errors
/// When it isn't a JSON object, or two of its values share a key.
fn index_rows(table: Table, file: &str, bytes: &[u8]) -> Result<Vec<LocalRow>, String> {
    let fields: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(bytes).map_err(|e| format!("reading {file}: {e}"))?;
    let mut flat = BTreeMap::new();
    for (field, value) in fields {
        let entries: Vec<(String, serde_json::Value)> = match value {
            serde_json::Value::Object(entries) => entries
                .into_iter()
                .map(|(entry, value)| (format!("{field}/{entry}"), value))
                .collect(),
            other => vec![(field, other)],
        };
        for (key, value) in entries {
            let plain =
                serde_json::to_vec(&value).map_err(|e| format!("encoding {key} of {file}: {e}"))?;
            if flat.insert(key.clone(), plain).is_some() {
                return Err(format!("{file} has two values for {key}; not copied"));
            }
        }
    }
    Ok(flat
        .into_iter()
        .map(|(key, plain)| LocalRow {
            table,
            key: key.into_bytes(),
            plain,
        })
        .collect())
}

/// A row per agent directory of `home` holding a saved patch of at most
/// `limit` bytes, in key order.
///
/// # Errors
/// When `home` can't be listed.
fn saved_patch_rows(home: &Path, limit: u64) -> Result<Vec<LocalRow>, String> {
    let listing = match std::fs::read_dir(home) {
        Ok(listing) => listing,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("listing {}: {e}", home.display())),
    };
    let mut rows = Vec::new();
    for entry in listing {
        let entry = entry.map_err(|e| format!("listing {}: {e}", home.display()))?;
        let Some(agent) = agent_dir(&entry) else {
            continue;
        };
        if let Some(plain) = saved_patch(&entry.path().join(SAVED_PATCH_FILE), limit)? {
            rows.push(LocalRow {
                table: CLOUD_SAVED_PATCHES,
                key: agent.as_bytes().to_vec(),
                plain,
            });
        }
    }
    rows.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(rows)
}

/// The agent `entry` is the directory of, if it is one: a directory (not
/// a link) named by an agent id in hex.
fn agent_dir(entry: &std::fs::DirEntry) -> Option<AgentId> {
    if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
        return None;
    }
    AgentId::from_hex(entry.file_name().to_str()?).ok()
}

/// The saved patch at `path`, `None` when there is none or it is over
/// `limit` bytes.
///
/// # Errors
/// When it is there but can't be read.
fn saved_patch(path: &Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    match read_capped(path, limit)? {
        Read::Missing => Ok(None),
        Read::TooBig => {
            tracing::debug!(path = %path.display(), limit, "a saved patch over the limit stays a file only");
            Ok(None)
        }
        Read::Bytes(bytes) => Ok(Some(bytes)),
    }
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(CloudState::in_dir(at.cloud_home))
}

#[cfg(test)]
mod tests;
