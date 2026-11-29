//! [`open_secondary`]: the local store opened for a reader that writes
//! nothing, beside the app if it is running (`aura db verify`).
//!
//! # Invariants
//!
//! * Nothing in the data directory is created or changed: no key, store
//!   id, marker, migration or lock. A store that isn't encrypted and
//!   settled is refused rather than prepared.
//! * The store is a RocksDB secondary, whose only writes (its info log)
//!   go to the caller's scratch directory.

use super::{migration_error, missing_key, KeySource, LocalStoreError};
use aura_store_db::seal_migration::{backup_dir, check_key, marker_path, migrating_dir};
use aura_store_db::{RocksStore, SealCipher};
use std::path::Path;
use std::sync::Arc;

/// Open the sealed store at `db_path` in `data_dir` as a secondary,
/// logging into `scratch`, with the key from `keys` (`None` when the
/// data directory has no store id, so no key). Blocking.
///
/// # Errors
/// The store isn't encrypted ([`LocalStoreError::NotSealed`]), is part
/// way through it ([`LocalStoreError::Unsettled`]), its key is missing or
/// wrong, or RocksDB refuses the open.
pub fn open_secondary(
    data_dir: &Path,
    db_path: &Path,
    scratch: &Path,
    keys: Option<&KeySource>,
) -> Result<RocksStore, LocalStoreError> {
    let db = || db_path.to_path_buf();
    if !marker_path(data_dir).exists() {
        return Err(LocalStoreError::NotSealed { db: db() });
    }
    if migrating_dir(db_path).exists() || backup_dir(db_path).exists() {
        return Err(LocalStoreError::Unsettled { db: db() });
    }
    let Some(keys) = keys else {
        return Err(LocalStoreError::MissingKey {
            db: db(),
            location: "the OS keychain (this data directory has no store id)".to_string(),
        });
    };
    let key = keys.load()?.ok_or_else(|| missing_key(db_path, keys))?;
    let cipher = Arc::new(SealCipher::new(&key));
    drop(key);
    check_key(data_dir, &cipher).map_err(|e| migration_error(e, db_path, keys))?;
    RocksStore::open_secondary(db_path, scratch, Some(cipher))
        .map_err(|source| LocalStoreError::Open { db: db(), source })
}
