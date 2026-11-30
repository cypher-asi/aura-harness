//! [`Integrations`]: each integration's settings, and the credentials
//! file as stored, from the two files `aura-engine-integrations` keeps in
//! the data dir (`integrations/config.json` and the sealed
//! `integrations/secrets.sealed`), the store section 7.1 copies after the
//! owed reports.
//!
//! # Invariants
//!
//! - It only reads: it never creates the folder or rewrites a file.
//! - No credential is ever opened here: `secrets.sealed` is one
//!   [`INTEGRATION_SECRETS`] row, [`SECRETS_KEY`], whose body is the
//!   file's sealed bytes as stored. So no plaintext key reaches a
//!   [`LocalRow`], the sync's buffers or verify's comparisons, none of
//!   which zeroize. The sync seals that body again before sending, and its
//!   keyed digest is of the sealed bytes. A file that isn't sealed is
//!   refused, never copied as it is. (Per-integration rows come back with
//!   the per-org data key, which has to re-seal this file anyway: only the
//!   device that sealed it can open it.)
//! - No error carries a byte of either file, nor serde's message (which
//!   can quote a value): at most the file, what went wrong, and a line and
//!   column.
//! - A file that is missing has no rows; one that can't be read or opened
//!   is an error, never an empty list, since an empty list would delete
//!   the copy's rows.
//! - Sign-in tokens (D9) are not here: they stay in the OS keychain or the
//!   sealed vault, which this never reads.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{RocksStore, SealCipher};
use std::path::{Path, PathBuf};
use crate::domains::{Opening, Store};
use std::sync::Arc;

/// Each integration's settings, keyed by integration id.
pub const INTEGRATIONS: Table = Table::new(16, "integrations");
/// The integrations' credentials file, one row of its sealed bytes.
pub const INTEGRATION_SECRETS: Table = Table::new(17, "integration_secrets");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "integrations",
    tables: &[INTEGRATIONS, INTEGRATION_SECRETS],
    open,
};

/// The folder in the data dir integrations keep their files in.
pub const DIR: &str = "integrations";

/// The settings' file, in [`DIR`]: plain JSON, nothing secret.
pub const SETTINGS_FILE: &str = "config.json";

/// The credentials' file, in [`DIR`]: one sealed JSON map of integration
/// id to credential.
pub const SECRETS_FILE: &str = "secrets.sealed";

/// The key of the one [`INTEGRATION_SECRETS`] row: the credentials
/// file, as stored.
pub const SECRETS_KEY: &[u8] = SECRETS_FILE.as_bytes();

/// The integrations of one data dir.
pub struct Integrations {
    dir: PathBuf,
}

impl Integrations {
    /// The integrations kept in `data_dir`, whose local store is `store`.
    /// The store's key isn't needed: the credentials leave as stored.
    #[must_use]
    pub fn new(_store: &RocksStore, data_dir: &Path) -> Self {
        Self::in_data_dir(data_dir)
    }

    /// The integrations kept in `data_dir`.
    #[must_use]
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(DIR),
        }
    }

    fn settings_rows(&self) -> Result<Vec<LocalRow>, String> {
        let path = self.dir.join(SETTINGS_FILE);
        let Some(bytes) = read_if_there(&path)? else {
            return Ok(Vec::new());
        };
        let file: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| not_json(&path, &e))?;
        let Some(file) = file.as_object() else {
            return Err(format!("{}: not a map of settings", path.display()));
        };
        let entries = match file.get("integrations") {
            None => return Ok(Vec::new()),
            Some(serde_json::Value::Object(entries)) => entries,
            Some(_) => return Err(format!("{}: `integrations` is not a map", path.display())),
        };
        let mut rows = Vec::with_capacity(entries.len());
        for (id, entry) in entries {
            let plain = serde_json::to_vec(entry).map_err(|_| {
                format!("{}: integration {id} could not be encoded", path.display())
            })?;
            rows.push(LocalRow {
                table: INTEGRATIONS,
                key: id.as_bytes().to_vec(),
                plain,
            });
        }
        Ok(rows)
    }

    /// The credentials file as one row of its sealed bytes; none when
    /// there is no file. Nothing is opened.
    fn secrets_row(&self) -> Result<Option<LocalRow>, String> {
        let path = self.dir.join(SECRETS_FILE);
        let Some(sealed) = read_if_there(&path)? else {
            return Ok(None);
        };
        if !SealCipher::is_sealed(&sealed) {
            return Err(format!(
                "{} is not sealed; it is not copied",
                path.display()
            ));
        }
        Ok(Some(LocalRow {
            table: INTEGRATION_SECRETS,
            key: SECRETS_KEY.to_vec(),
            plain: sealed,
        }))
    }
}

impl Domain for Integrations {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = self.settings_rows()?;
        rows.extend(self.secrets_row()?);
        Ok(rows)
    }
}

/// `path`'s bytes, or `None` when it doesn't exist.
fn read_if_there(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

/// Where `path` isn't the JSON it should be, without serde's message,
/// which can quote what it read.
fn not_json(path: &Path, err: &serde_json::Error) -> String {
    format!(
        "{}: not the JSON expected (line {}, column {})",
        path.display(),
        err.line(),
        err.column()
    )
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Integrations::in_data_dir(at.data_dir))
}

#[cfg(test)]
mod tests;
