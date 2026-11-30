//! [`GateLearning`]: Gate's learning data, the attempt log and the
//! criteria written for replays (`gate/attempts.jsonl`,
//! `gate/replay_criteria.json` under the data dir), the store section 7.1
//! copies twelfth.
//!
//! # Rows
//!
//! - `gate_attempts`: each line of the log that ends in a newline, keyed
//!   by its 0-based line number (big-endian, so key order is file order),
//!   its body the line as stored. The log is appended to and never
//!   rewritten, so a line's number names it for good. Blank lines keep
//!   their number and aren't copied; a last line with no newline may be
//!   mid-write and waits for the next pass. Lines Gate can't read are
//!   copied too: the copy is the import.
//! - `gate_replay_criteria`: each entry of the criteria file, keyed by its
//!   key, its body the entry's value as compact JSON.
//!
//! # Failure modes
//!
//! A missing file has no rows. A criteria file that isn't a JSON object
//! (half written, damaged) or a file over [`MAX_FILE_BYTES`] fails the
//! listing, so the pass fails and nothing of the copy is deleted; the
//! next pass tries again. Nothing here writes or deletes a local file.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::RocksStore;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// Gate's attempt log, one row per line, keyed by line number.
pub const GATE_ATTEMPTS: Table = Table::new(18, "gate_attempts");
/// The acceptance criteria written for Gate's replays, keyed by writer and
/// request.
pub const GATE_REPLAY_CRITERIA: Table = Table::new(19, "gate_replay_criteria");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "gate",
    tables: &[GATE_ATTEMPTS, GATE_REPLAY_CRITERIA],
    open,
};

/// The attempt log under the data dir (`aura_gate_attempts::FILE`).
pub const ATTEMPTS_FILE: &str = "gate/attempts.jsonl";

/// The replay criteria under the data dir (`aura-app`'s
/// `headless/gate_replay/criteria.rs`).
pub const CRITERIA_FILE: &str = "gate/replay_criteria.json";

/// The largest file read; a bigger one fails the listing rather than
/// fill memory.
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;


/// Gate's learning data in one data dir.
#[derive(Debug, Clone)]
pub struct GateLearning {
    data_dir: PathBuf,
}

impl GateLearning {
    /// The learning data kept in `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    /// The learning data beside `store`: the store is `<data dir>/db`, in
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

    fn read(&self, file: &str) -> Result<Option<Vec<u8>>, String> {
        read_capped(&self.data_dir.join(file), MAX_FILE_BYTES)
    }
}

impl Domain for GateLearning {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = self
            .read(ATTEMPTS_FILE)?
            .map(|log| attempt_rows(&log))
            .unwrap_or_default();
        if let Some(criteria) = self.read(CRITERIA_FILE)? {
            rows.extend(criteria_rows(&criteria)?);
        }
        Ok(rows)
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

/// Each complete, non-blank line of `log`, keyed by its line number.
fn attempt_rows(log: &[u8]) -> Vec<LocalRow> {
    log.split_inclusive(|&byte| byte == b'\n')
        .zip(0_u64..)
        .filter_map(|(line, number)| {
            let line = line.strip_suffix(b"\n")?;
            (!line.trim_ascii().is_empty()).then(|| LocalRow {
                table: GATE_ATTEMPTS,
                key: number.to_be_bytes().to_vec(),
                plain: line.to_vec(),
            })
        })
        .collect()
}

/// Each entry of the criteria file `criteria`, keyed by its key.
///
/// # Errors
/// When it isn't a JSON object.
fn criteria_rows(criteria: &[u8]) -> Result<Vec<LocalRow>, String> {
    let kept: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(criteria).map_err(|e| format!("reading {CRITERIA_FILE}: {e}"))?;
    kept.into_iter()
        .map(|(key, value)| {
            let plain = serde_json::to_vec(&value)
                .map_err(|e| format!("encoding the criteria of {key}: {e}"))?;
            Ok(LocalRow {
                table: GATE_REPLAY_CRITERIA,
                key: key.into_bytes(),
                plain,
            })
        })
        .collect()
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(GateLearning::of_store(at.store))
}

#[cfg(test)]
mod tests;
