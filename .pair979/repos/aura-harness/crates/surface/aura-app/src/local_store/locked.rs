//! The local store while the OS keyring holding its key is locked.
//!
//! On auto-login Linux desktops gnome-keyring starts locked, and aura's
//! keyring reads never open an unlock prompt (`aura-auth`'s
//! `os_keyring`). So at startup a sealed store's key can't be read. That
//! is a state, not a failure: [`try_open`] answers
//! [`StoreOpening::Locked`], the app starts and says the keyring is
//! locked, and a person's explicit "Unlock keyring" action
//! ([`LockedStore::unlock_and_open`]) shows the OS prompt, then opens the
//! store without a restart.
//!
//! # Invariants
//!
//! * A locked keyring never makes a new key: [`super::open_with`] stops
//!   at the key read, before the step that creates one. The store, its
//!   marker and the keyring entry are left as they were.
//! * Only [`LockedStore::unlock_and_open`] (and its blocking twin) shows
//!   the OS unlock prompt; reads never do.
//! * The data directory's preparation lock is held for each attempt
//!   only, never while waiting for a person to unlock.
//! * A store not encrypted yet keeps its usual path: it opens
//!   unencrypted, and is encrypted on a later start with the keyring
//!   open. Only a sealed store waits for the unlock.

use super::{lock, open_with, KeySource, LocalStoreError};
use anyhow::Context as _;
use aura_store_db::RocksStore;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What opening the store found.
pub enum StoreOpening {
    /// The store, open.
    Open(Arc<RocksStore>),
    /// The keyring holding its key is locked; unlock it to open.
    Locked(LockedStore),
}

/// A sealed store whose key is in a locked OS keyring.
#[derive(Debug, Clone)]
pub struct LockedStore {
    data_dir: PathBuf,
    db_path: PathBuf,
    keys: KeySource,
    reason: String,
}

/// Open the store at `db_path` in `data_dir` with the key from `keys`,
/// as [`super::open_with`] does under the directory's lock; a locked
/// keyring is [`StoreOpening::Locked`]. Blocking.
///
/// # Errors
/// As [`super::open_with`], except a locked keyring.
pub fn try_open(
    data_dir: &Path,
    db_path: &Path,
    keys: KeySource,
) -> Result<StoreOpening, LocalStoreError> {
    let attempt = {
        let _lock = lock(data_dir)?;
        open_with(data_dir, db_path, &keys)
    };
    match attempt {
        Ok(store) => Ok(StoreOpening::Open(Arc::new(store))),
        Err(e) if e.is_keyring_locked() => Ok(StoreOpening::Locked(LockedStore {
            data_dir: data_dir.to_path_buf(),
            db_path: db_path.to_path_buf(),
            keys,
            reason: e.to_string(),
        })),
        Err(e) => Err(e),
    }
}

/// [`try_open`] with the data directory's key source, on a blocking
/// thread: the app's startup.
///
/// # Errors
/// As [`super::open`], except a locked keyring.
pub async fn open_or_locked(data_dir: &Path, db_path: &Path) -> anyhow::Result<StoreOpening> {
    let data_dir = data_dir.to_path_buf();
    let db_path = db_path.to_path_buf();
    let opening = tokio::task::spawn_blocking(move || {
        let keys = KeySource::for_data_dir(&data_dir)?;
        try_open(&data_dir, &db_path, keys)
    })
    .await
    .context("the task opening the database stopped")??;
    Ok(opening)
}

impl LockedStore {
    /// Why it is locked, naming where the key is and the unlock action.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// Show the OS keyring's unlock prompt (at most a minute), then open
    /// the store. Blocking.
    ///
    /// # Errors
    /// [`LocalStoreError::KeyringLocked`] while the keyring stays locked
    /// (the prompt was dismissed or not answered); else as
    /// [`super::open_with`].
    pub fn unlock_and_open_blocking(&self) -> Result<Arc<RocksStore>, LocalStoreError> {
        self.keys.unlock()?;
        let _lock = lock(&self.data_dir)?;
        open_with(&self.data_dir, &self.db_path, &self.keys).map(Arc::new)
    }

    /// [`Self::unlock_and_open_blocking`] on a blocking thread, so the
    /// prompt never holds up the async runtime.
    ///
    /// # Errors
    /// As [`Self::unlock_and_open_blocking`].
    pub async fn unlock_and_open(&self) -> Result<Arc<RocksStore>, LocalStoreError> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.unlock_and_open_blocking())
            .await
            .map_err(|e| LocalStoreError::Key {
                location: self.keys.describe(),
                detail: format!("the task unlocking the keyring stopped: {e}"),
            })?
    }
}
