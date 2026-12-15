//! [`Spend`]: the integrations' spend ledgers, so the month's spending
//! limit can follow the user once primary mode covers keyed stores
//! (`docs/render-network-and-vault.md`, decision 8). Today that is
//! Render Network's `integrations/render-network-ledger.json`, a JSON
//! list of the jobs aura created there.
//!
//! # Invariants
//!
//! - It only reads, and nothing in a ledger is secret.
//! - Each job is a row keyed `<integration>/<job id>`, its entry as
//!   compact JSON, so a ledger of another integration fits beside it.
//! - A missing file has no rows; one that can't be read or parsed is an
//!   error, never an empty list, which would delete the copy's rows. No
//!   error quotes the file.

use crate::domains::{Domain, LocalRow, Opening, Store};
use aura_db::Table;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Each job an integration spent on, keyed `<integration>/<job id>`.
pub const INTEGRATION_SPEND: Table = Table::new(30, "integration_spend");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "spend",
    tables: &[INTEGRATION_SPEND],
    open,
};

/// The ledgers copied: each integration's id and its file in the data
/// dir's `integrations/` folder.
pub const LEDGERS: &[(&str, &str)] = &[("render-network", "render-network-ledger.json")];

/// The spend ledgers of one data dir.
pub struct Spend {
    dir: PathBuf,
}

impl Spend {
    /// The ledgers kept in `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("integrations"),
        }
    }

    fn ledger_rows(&self, integration: &str, file: &str) -> Result<Vec<LocalRow>, String> {
        let path = self.dir.join(file);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        let jobs: Vec<serde_json::Value> = serde_json::from_slice(&bytes).map_err(|e| {
            format!(
                "{}: not a list of jobs (line {}, column {})",
                path.display(),
                e.line(),
                e.column()
            )
        })?;
        jobs.iter()
            .enumerate()
            .map(|(n, job)| job_row(integration, job).ok_or_else(|| bad_job(&path, n)))
            .collect()
    }
}

/// `job`'s row, when it has a job id.
fn job_row(integration: &str, job: &serde_json::Value) -> Option<LocalRow> {
    let id = job.get("job_id")?.as_str()?;
    Some(LocalRow {
        table: INTEGRATION_SPEND,
        key: format!("{integration}/{id}").into_bytes(),
        plain: serde_json::to_vec(job).ok()?,
    })
}

fn bad_job(path: &Path, n: usize) -> String {
    format!("{}: job {n} has no job id", path.display())
}

impl Domain for Spend {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for (integration, file) in LEDGERS {
            rows.extend(self.ledger_rows(integration, file)?);
        }
        Ok(rows)
    }
}

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Spend::in_data_dir(at.data_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_ledger(dir: &Path, contents: &str) {
        let folder = dir.join("integrations");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(LEDGERS[0].1), contents).unwrap();
    }

    #[test]
    fn each_job_is_a_row_and_no_file_is_no_rows() {
        let dir = tempfile::tempdir().unwrap();
        let spend = Spend::in_data_dir(dir.path());
        assert!(spend.rows().unwrap().is_empty());
        write_ledger(
            dir.path(),
            r#"[{"job_id":"j1","agent":"a","estimate":3.5},{"job_id":"j2","agent":"b"}]"#,
        );
        let rows = spend.rows().unwrap();
        let keys: Vec<&[u8]> = rows.iter().map(|row| row.key.as_slice()).collect();
        assert_eq!(keys, [&b"render-network/j1"[..], b"render-network/j2"]);
        let first: serde_json::Value = serde_json::from_slice(&rows[0].plain).unwrap();
        assert_eq!(first["estimate"], 3.5);
    }

    #[test]
    fn a_broken_ledger_is_an_error_that_quotes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let spend = Spend::in_data_dir(dir.path());
        write_ledger(dir.path(), r#"{"job_id": "secret-looking"}"#);
        let error = spend.rows().unwrap_err();
        assert!(!error.contains("secret-looking"), "{error}");
        write_ledger(dir.path(), r#"[{"agent":"a"}]"#);
        assert!(spend.rows().unwrap_err().contains("job 0"));
    }
}
