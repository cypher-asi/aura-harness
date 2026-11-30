//! [`HistoryAndRules`]: the Processes tab's finished rows and the "always
//! allow" approval rules, the two JSON files the app keeps in the data
//! directory (`process_history.json`, `approvals.json`).
//!
//! # Rows
//!
//! - Each finished process is a row of [`PROCESS_HISTORY`], keyed
//!   `<started_ms, 20 digits>/<id>` and holding the entry's JSON. A new
//!   finished process sends one row and deletes the one it pushed out,
//!   instead of the whole list. Ids are opaque (`turn:<hex>`,
//!   `cmd:<hex>`, `pid:<pid>:<ticks>`), so the clear key says only when
//!   and for which agent; what ran stays in the sealed body.
//! - The rules are one row of [`APPROVAL_RULES`] under [`RULES_KEY`],
//!   the file as stored: a row per project would put project folders in
//!   the clear key.
//!
//! # Failure modes
//!
//! A missing file has no rows. A file that isn't what the app writes (not
//! JSON, an entry without an id or start time) or is over [`MAX_FILE`] is
//! an error, so the pass fails and the copy stays as it was rather than
//! being emptied. Reading only reads: safe while the app runs and under
//! `aura db verify`.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// The Processes tab's finished rows, keyed by start time and id.
pub const PROCESS_HISTORY: Table = Table::new(13, "process_history");
/// The "always allow" approval rules, one row.
pub const APPROVAL_RULES: Table = Table::new(14, "approval_rules");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "process history and approvals",
    tables: &[PROCESS_HISTORY, APPROVAL_RULES],
    open,
};

/// The file under the data directory with the finished processes.
pub const PROCESS_HISTORY_FILE: &str = "process_history.json";

/// The file under the data directory with the approval rules.
pub const APPROVALS_FILE: &str = "approvals.json";

/// The key of the one approval rules row.
pub const RULES_KEY: &[u8] = b"rules";

/// Largest file read: the app writes a few kilobytes.
const MAX_FILE: u64 = 16 * 1024 * 1024;

/// The process history and approval rules of one data directory.
pub struct HistoryAndRules {
    data_dir: PathBuf,
}

impl HistoryAndRules {
    /// The files in `data_dir`, the local store's data directory.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
        }
    }
}

impl Domain for HistoryAndRules {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        if let Some(bytes) = read_file(&self.data_dir.join(PROCESS_HISTORY_FILE))? {
            rows.extend(history_rows(&bytes).map_err(|why| named(PROCESS_HISTORY_FILE, &why))?);
        }
        if let Some(bytes) = read_file(&self.data_dir.join(APPROVALS_FILE))? {
            rows.push(rules_row(bytes).map_err(|why| named(APPROVALS_FILE, &why))?);
        }
        Ok(rows)
    }
}

fn named(file: &str, why: &str) -> String {
    format!("{file}: {why}")
}

/// The file's bytes, or `None` when it isn't there.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let shown = || path.display().to_string();
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("opening {}: {e}", shown())),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("reading {}: {e}", shown()))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE {
        return Err(format!("{} is over {MAX_FILE} bytes", shown()));
    }
    Ok(Some(bytes))
}

/// One row per finished process, in the file's order. A key two entries
/// share gets `/<n>` on the later ones, so neither is lost.
fn history_rows(bytes: &[u8]) -> Result<Vec<LocalRow>, String> {
    let entries: Vec<Value> =
        serde_json::from_slice(bytes).map_err(|e| format!("not a list of processes: {e}"))?;
    let mut seen: HashMap<String, u32> = HashMap::new();
    let mut rows = Vec::with_capacity(entries.len());
    for (n, entry) in entries.iter().enumerate() {
        let id = entry.get("id").and_then(Value::as_str);
        let started = entry.get("started_ms").and_then(Value::as_u64);
        let (Some(id), Some(started)) = (id, started) else {
            return Err(format!("entry {n} has no id or start time"));
        };
        let base = format!("{started:020}/{id}");
        let repeats = seen.entry(base.clone()).or_insert(0);
        let key = if *repeats == 0 {
            base
        } else {
            format!("{base}/{repeats}")
        };
        *repeats += 1;
        rows.push(LocalRow {
            table: PROCESS_HISTORY,
            key: key.into_bytes(),
            plain: serde_json::to_vec(entry).map_err(|e| format!("entry {n}: {e}"))?,
        });
    }
    Ok(rows)
}

/// The rules file as one row, once it is known to be JSON.
fn rules_row(bytes: Vec<u8>) -> Result<LocalRow, String> {
    serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("not JSON: {e}"))?;
    Ok(LocalRow {
        table: APPROVAL_RULES,
        key: RULES_KEY.to_vec(),
        plain: bytes,
    })
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(HistoryAndRules::new(at.data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, started_ms: u64) -> Value {
        serde_json::json!({
            "id": id,
            "kind": "command",
            "label": "cargo test",
            "status": "exited",
            "owner_agent_id": "ab",
            "owner_name": "a",
            "started_ms": started_ms,
        })
    }

    fn domain_in(dir: &Path) -> HistoryAndRules {
        HistoryAndRules::new(dir)
    }

    fn write(dir: &Path, file: &str, value: &Value) {
        std::fs::write(dir.join(file), serde_json::to_vec(value).unwrap()).unwrap();
    }

    #[test]
    fn each_finished_process_is_keyed_by_start_and_id_and_holds_its_json() {
        let dir = tempfile::tempdir().unwrap();
        let history = serde_json::json!([entry("cmd:02", 20), entry("turn:01", 10)]);
        write(dir.path(), PROCESS_HISTORY_FILE, &history);
        let rows = domain_in(dir.path()).rows().unwrap();
        let keys: Vec<&[u8]> = rows.iter().map(|row| row.key.as_slice()).collect();
        assert_eq!(
            keys,
            [
                b"00000000000000000020/cmd:02".as_slice(),
                b"00000000000000000010/turn:01".as_slice()
            ]
        );
        assert!(rows.iter().all(|row| row.table == PROCESS_HISTORY));
        let back: Value = serde_json::from_slice(&rows[1].plain).unwrap();
        assert_eq!(back, history[1]);
    }

    #[test]
    fn two_entries_with_one_key_both_survive() {
        let rows = history_rows(
            &serde_json::to_vec(&serde_json::json!([
                entry("turn:01", 5),
                entry("turn:01", 5)
            ]))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].key, rows[1].key);
        assert_eq!(rows[1].key, b"00000000000000000005/turn:01/1");
    }

    #[test]
    fn the_rules_are_one_row_of_the_file_as_stored() {
        let dir = tempfile::tempdir().unwrap();
        let text = b"{\n  \"projects\": {\"/work/p\": [{\"tool\": \"read_file\"}]}\n}";
        std::fs::write(dir.path().join(APPROVALS_FILE), text).unwrap();
        let rows = domain_in(dir.path()).rows().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].table, APPROVAL_RULES);
        assert_eq!(rows[0].key, RULES_KEY);
        assert_eq!(rows[0].plain, text);
    }

    #[test]
    fn missing_files_have_no_rows() {
        let dir = tempfile::tempdir().unwrap();
        assert!(domain_in(dir.path()).rows().unwrap().is_empty());
    }

    #[test]
    fn a_file_the_app_did_not_write_is_an_error_naming_it() {
        let cases: [(&str, &[u8]); 3] = [
            (PROCESS_HISTORY_FILE, b"[{\"started_ms\": 1}]"),
            (PROCESS_HISTORY_FILE, b"{not json"),
            (APPROVALS_FILE, b"{not json"),
        ];
        for (file, bytes) in cases {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(file), bytes).unwrap();
            let err = domain_in(dir.path()).rows().unwrap_err();
            assert!(err.starts_with(file), "{file}: {err}");
        }
    }
}
