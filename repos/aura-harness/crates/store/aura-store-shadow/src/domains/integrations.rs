//! [`Integrations`]: each integration's settings and credential, from the
//! two files `aura-engine-integrations` keeps in the data dir
//! (`integrations/config.json` and the sealed `integrations/secrets.sealed`),
//! the store section 7.1 copies after the owed reports.
//!
//! # Invariants
//!
//! - It only reads: it never creates the folder or rewrites a file.
//! - A credential leaves only as the body of an [`Table::IntegrationSecrets`]
//!   row, which the sync seals before sending; in the clear there are only
//!   the integration id and the keyed digest, which says nothing without
//!   the store key.
//! - No error carries a byte of either file, nor serde's message (which
//!   can quote a value): at most the file, what went wrong, and a line and
//!   column.
//! - A file that is missing has no rows; one that can't be read or opened
//!   is an error, never an empty list, since an empty list would delete
//!   the copy's rows.
//! - Sign-in tokens (D9) are not here: they stay in the OS keychain or the
//!   sealed vault, which this never reads.

use super::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{RocksStore, SealCipher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zeroize::Zeroizing;

/// The folder in the data dir integrations keep their files in.
pub const DIR: &str = "integrations";

/// The settings' file, in [`DIR`]: plain JSON, nothing secret.
pub const SETTINGS_FILE: &str = "config.json";

/// The credentials' file, in [`DIR`]: one sealed JSON map of integration
/// id to credential.
pub const SECRETS_FILE: &str = "secrets.sealed";

/// The integrations of one data dir.
pub struct Integrations {
    dir: PathBuf,
    /// Opens the credentials: the local store's, whose key seals them
    cipher: Option<Arc<SealCipher>>,
}

impl Integrations {
    /// The integrations kept in `data_dir`, whose local store is `store`.
    #[must_use]
    pub fn new(store: &RocksStore, data_dir: &Path) -> Self {
        Self::with_cipher(data_dir, store.cipher().cloned())
    }

    /// The integrations kept in `data_dir`, their credentials opened with
    /// `cipher`.
    #[must_use]
    pub fn with_cipher(data_dir: &Path, cipher: Option<Arc<SealCipher>>) -> Self {
        Self {
            dir: data_dir.join(DIR),
            cipher,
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
                table: Table::Integrations,
                key: id.as_bytes().to_vec(),
                plain,
            });
        }
        Ok(rows)
    }

    fn secret_rows(&self) -> Result<Vec<LocalRow>, String> {
        let path = self.dir.join(SECRETS_FILE);
        let Some(sealed) = read_if_there(&path)? else {
            return Ok(Vec::new());
        };
        let Some(cipher) = &self.cipher else {
            return Err(format!(
                "{}: the local store has no key to open it with",
                path.display()
            ));
        };
        if !SealCipher::is_sealed(&sealed) {
            return Err(format!("{} is not sealed", path.display()));
        }
        let plain = Zeroizing::new(cipher.open(&sealed).map_err(|_| {
            format!(
                "{} does not open with this data directory's key",
                path.display()
            )
        })?);
        let secrets: BTreeMap<String, String> =
            serde_json::from_slice(&plain).map_err(|e| not_json(&path, &e))?;
        Ok(secrets
            .into_iter()
            .map(|(id, secret)| {
                let secret = Zeroizing::new(secret);
                LocalRow {
                    table: Table::IntegrationSecrets,
                    key: id.into_bytes(),
                    plain: secret.as_bytes().to_vec(),
                }
            })
            .collect())
    }
}

impl Domain for Integrations {
    fn name(&self) -> &'static str {
        "integrations"
    }

    fn tables(&self) -> &'static [Table] {
        &[Table::Integrations, Table::IntegrationSecrets]
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = self.settings_rows()?;
        rows.extend(self.secret_rows()?);
        Ok(rows)
    }
}

/// `path`'s bytes, or `None` when it doesn't exist.
fn read_if_there(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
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

#[cfg(test)]
mod tests;
