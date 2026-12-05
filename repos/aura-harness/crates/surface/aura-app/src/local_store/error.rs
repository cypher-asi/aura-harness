//! Why the local store could not be opened.

use aura_store_db::seal_migration::SealMigrationError;
use aura_store_db::StoreError;
use std::path::PathBuf;

/// A failure opening the app's local store.
#[derive(Debug, thiserror::Error)]
pub enum LocalStoreError {
    /// The store is encrypted and its key is nowhere to be found.
    #[error(
        "the database at {} is encrypted, but its key is missing from {location}. \
         Restore the key there (or point AURA_STATE_KEY_FILE at a copy of it); \
         without it the data can't be read",
        db.display()
    )]
    MissingKey {
        /// The database.
        db: PathBuf,
        /// Where the key was looked for.
        location: String,
    },
    /// The key found does not open the store.
    #[error(
        "the key in {location} does not open the encrypted database at {}: \
         it was encrypted with a different key. Restore the original key \
         (or point AURA_STATE_KEY_FILE at a copy of it)",
        db.display()
    )]
    WrongKey {
        /// The database.
        db: PathBuf,
        /// Where the key came from.
        location: String,
    },
    /// The OS keyring holding the key is locked, so whether it holds a key
    /// is unknown. Not a missing key: nothing is created, and an unlock
    /// action ([`super::LockedStore`]) opens the store.
    #[error("database key in {location}: {detail}")]
    KeyringLocked {
        /// Where the key is kept.
        location: String,
        /// What the keyring said.
        detail: String,
    },
    /// Reading, creating or storing the key failed.
    #[error("database key in {location}: {detail}")]
    Key {
        /// Where the key is kept.
        location: String,
        /// What went wrong.
        detail: String,
    },
    /// Another process holds the data directory's preparation lock.
    #[error("waiting for another aura process to finish preparing {}: {detail}", path.display())]
    Locked {
        /// The lock file.
        path: PathBuf,
        /// What went wrong.
        detail: String,
    },
    /// The encrypt-in-place migration failed.
    #[error("encrypting the database: {0}")]
    Migration(SealMigrationError),
    /// A reader that may not encrypt it found the store unencrypted.
    #[error(
        "the database at {} is not encrypted yet; start aura once to encrypt it",
        db.display()
    )]
    NotSealed {
        /// The database.
        db: PathBuf,
    },
    /// A reader that may not finish it found an encryption half done.
    #[error(
        "the database at {} is part way through being encrypted; start aura once to finish",
        db.display()
    )]
    Unsettled {
        /// The database.
        db: PathBuf,
    },
    /// RocksDB would not open the database.
    #[error("opening the database at {}: {source}", db.display())]
    Open {
        /// The database.
        db: PathBuf,
        /// The underlying failure.
        source: StoreError,
    },
}

impl LocalStoreError {
    /// True when carrying on with the unencrypted original would be
    /// wrong: the store is encrypted under a key we don't have, or the
    /// original could not be put back.
    #[must_use]
    pub const fn is_fatal(&self) -> bool {
        match self {
            Self::MissingKey { .. } | Self::WrongKey { .. } => true,
            Self::Migration(e) => e.is_fatal(),
            Self::Key { .. }
            | Self::KeyringLocked { .. }
            | Self::Locked { .. }
            | Self::NotSealed { .. }
            | Self::Unsettled { .. }
            | Self::Open { .. } => false,
        }
    }

    /// True when the OS keyring holding the key is locked: an unlock
    /// action may open the store.
    #[must_use]
    pub const fn is_keyring_locked(&self) -> bool {
        matches!(self, Self::KeyringLocked { .. })
    }
}
