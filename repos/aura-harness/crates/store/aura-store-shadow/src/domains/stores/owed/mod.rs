//! [`OwedReports`]: the reports agents owe, kept in the inbox's saved file
//! (`inbox-owed.json` under the data dir, `aura-app`'s
//! `event_loop/inbox/saved/file.rs`), the store section 7.1 copies after
//! the hub's files.
//!
//! # Rows
//!
//! `owed_reports`: each entry of the file's `owed` list, keyed by the
//! agent that owes it and the message's id (`<agent hex>/<id>`), its body
//! the entry as compact JSON. A report leaves the file once it is
//! answered, and so leaves the copy at the next pass. The file's other
//! parts (queued work, undelivered mail, running turns, threads, parked
//! agents, flows) are the pending inbox, which Phase 6 copies; they are
//! not rows here.
//!
//! # Failure modes
//!
//! A missing file has no rows. A file over [`MAX_FILE_BYTES`], one that
//! isn't a JSON object with an `owed` list, or an entry without a string
//! `agent` and `id` fails the listing, so the pass fails and nothing of
//! the copy is deleted; the app's next save replaces the file and the
//! next pass tries again. Nothing here writes or deletes a local file.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::RocksStore;
use serde_json::Value;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// The inbox's owed reports.
pub const OWED_REPORTS: Table = Table::new(15, "owed_reports");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "owed reports",
    tables: &[OWED_REPORTS],
    open,
};

/// The inbox's saved file under the data dir (`aura-app`'s `SAVED_FILE`).
pub const OWED_FILE: &str = "inbox-owed.json";

/// The largest file read, the app's own limit (`MAX_BYTES`): a bigger
/// one fails the listing.
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;


/// The owed reports kept in one data dir.
#[derive(Debug, Clone)]
pub struct OwedReports {
    data_dir: PathBuf,
}

impl OwedReports {
    /// The owed reports kept in `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// The owed reports beside `store`: the store is `<data dir>/db`, in
    /// the app and opened as a secondary by `aura db verify` alike.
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

impl Domain for OwedReports {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        read_capped(&self.data_dir.join(OWED_FILE), MAX_FILE_BYTES)?
            .map_or_else(|| Ok(Vec::new()), |file| owed_rows(&file))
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

/// Each entry of the saved file `file`'s `owed` list, keyed by agent and
/// id.
///
/// # Errors
/// When it isn't a JSON object with an `owed` list, or an entry lacks its
/// `agent` or `id`.
fn owed_rows(file: &[u8]) -> Result<Vec<LocalRow>, String> {
    let saved: Value =
        serde_json::from_slice(file).map_err(|e| format!("reading {OWED_FILE}: {e}"))?;
    let owed = saved
        .get("owed")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{OWED_FILE} has no `owed` list"))?;
    owed.iter()
        .enumerate()
        .map(|(at, entry)| owed_row(at, entry))
        .collect()
}

/// The row of the `at`th owed entry.
fn owed_row(at: usize, entry: &Value) -> Result<LocalRow, String> {
    let field = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("owed report {at} of {OWED_FILE} has no `{name}`"))
    };
    let key = format!("{}/{}", field("agent")?, field("id")?);
    let plain =
        serde_json::to_vec(entry).map_err(|e| format!("encoding owed report {key}: {e}"))?;
    Ok(LocalRow {
        table: OWED_REPORTS,
        key: key.into_bytes(),
        plain,
    })
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(OwedReports::of_store(at.store))
}

#[cfg(test)]
mod tests;
