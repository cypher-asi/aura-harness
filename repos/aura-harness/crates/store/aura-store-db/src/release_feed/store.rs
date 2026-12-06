//! The store and its writes.

use super::keys;
use super::{ReleaseFeedError, ReleaseRecord};
use crate::cf;
use crate::seal::SealCipher;
use rocksdb::{BoundColumnFamily, DBWithThreadMode, MultiThreaded, WriteBatch, WriteOptions};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, PoisonError};

type Db = DBWithThreadMode<MultiThreaded>;
pub(super) type Result<T> = std::result::Result<T, ReleaseFeedError>;

/// The release feed's records.
#[derive(Clone)]
pub struct ReleaseFeedStore {
    pub(super) db: Arc<Db>,
    cipher: Option<Arc<SealCipher>>,
    sync_writes: bool,
    /// Serializes read-check-write changes across clones.
    write_lock: Arc<Mutex<()>>,
}

impl std::fmt::Debug for ReleaseFeedStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReleaseFeedStore")
            .field("sealed", &self.cipher.is_some())
            .finish_non_exhaustive()
    }
}

impl ReleaseFeedStore {
    /// The release feed of `store`, sealed when it is.
    #[must_use]
    pub fn for_store(store: &crate::RocksStore) -> Self {
        Self {
            db: Arc::clone(store.db_handle()),
            cipher: store.cipher().cloned(),
            sync_writes: store.sync_writes(),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    /// The record of merge commit `sha`, if there is one.
    ///
    /// # Errors
    /// [`ReleaseFeedError::InvalidCommit`], unsealing, decoding and store
    /// failures.
    pub fn get(&self, sha: &str) -> Result<Option<ReleaseRecord>> {
        let key = keys::record(keys::checked(sha)?);
        let bytes = self
            .db
            .get_cf(&self.cf()?, key)
            .map_err(|source| rocks("reading a release record", source))?;
        bytes.map(|bytes| self.decode(&bytes)).transpose()
    }

    /// Store `record` unless its merge commit has one already. Returns
    /// whether it was stored.
    ///
    /// # Errors
    /// [`ReleaseFeedError::InvalidCommit`], sealing, encoding and store
    /// failures.
    pub fn insert_new(&self, record: &ReleaseRecord) -> Result<bool> {
        let _guard = self.lock();
        if self.get(&record.merge_commit)?.is_some() {
            return Ok(false);
        }
        let mut batch = WriteBatch::default();
        self.stage(&mut batch, record)?;
        self.commit(batch)?;
        Ok(true)
    }

    /// Store `record`, replacing the one of its merge commit and that
    /// one's index rows.
    ///
    /// # Errors
    /// [`ReleaseFeedError::InvalidCommit`], sealing, encoding and store
    /// failures.
    pub fn upsert(&self, record: &ReleaseRecord) -> Result<()> {
        let _guard = self.lock();
        let family = self.cf()?;
        let mut batch = WriteBatch::default();
        if let Some(old) = self.get(&record.merge_commit)? {
            for key in keys::index_of(&old) {
                batch.delete_cf(&family, key);
            }
        }
        self.stage(&mut batch, record)?;
        self.commit(batch)
    }

    fn stage(&self, batch: &mut WriteBatch, record: &ReleaseRecord) -> Result<()> {
        let sha = keys::checked(&record.merge_commit)?;
        let family = self.cf()?;
        batch.put_cf(&family, keys::record(sha), self.encode(record)?);
        for key in keys::index_of(record) {
            batch.put_cf(&family, key, []);
        }
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        // It guards `()`: a panic while held left nothing half-changed.
        self.write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn cf(&self) -> Result<Arc<BoundColumnFamily<'_>>> {
        self.db
            .cf_handle(cf::RELEASE_FEED)
            .ok_or(ReleaseFeedError::MissingColumnFamily(cf::RELEASE_FEED))
    }

    fn encode(&self, record: &ReleaseRecord) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(record).map_err(|source| ReleaseFeedError::Serde {
            context: "encoding a release record".to_string(),
            source,
        })?;
        match &self.cipher {
            Some(cipher) => cipher
                .seal(&plain)
                .map_err(|source| ReleaseFeedError::Seal {
                    context: "sealing a release record".to_string(),
                    source,
                }),
            None => Ok(plain),
        }
    }

    pub(super) fn decode(&self, bytes: &[u8]) -> Result<ReleaseRecord> {
        let plain = match &self.cipher {
            Some(cipher) => {
                Cow::Owned(
                    cipher
                        .open(bytes)
                        .map_err(|source| ReleaseFeedError::Seal {
                            context: "opening a release record".to_string(),
                            source,
                        })?,
                )
            }
            None => Cow::Borrowed(bytes),
        };
        serde_json::from_slice(&plain).map_err(|source| ReleaseFeedError::Serde {
            context: "decoding a release record".to_string(),
            source,
        })
    }

    fn commit(&self, batch: WriteBatch) -> Result<()> {
        let mut opts = WriteOptions::default();
        opts.set_sync(self.sync_writes);
        self.db
            .write_opt(batch, &opts)
            .map_err(|source| rocks("writing a release record", source))
    }
}

pub(super) fn rocks(context: &str, source: rocksdb::Error) -> ReleaseFeedError {
    ReleaseFeedError::Rocks {
        context: context.to_string(),
        source,
    }
}
