//! The handle both Notes stores share: the database, the cipher, and
//! sealed JSON values.

use super::NotesDbError;
use crate::seal::SealCipher;
use rocksdb::{BoundColumnFamily, DBWithThreadMode, MultiThreaded, WriteBatch, WriteOptions};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub(super) type Result<T> = std::result::Result<T, NotesDbError>;
type Db = DBWithThreadMode<MultiThreaded>;

/// A column family of sealed JSON values.
#[derive(Clone)]
pub(super) struct Family {
    db: Arc<Db>,
    name: &'static str,
    cipher: Option<Arc<SealCipher>>,
    sync_writes: bool,
    write_lock: Arc<Mutex<()>>,
}

impl Family {
    pub(super) fn of(store: &crate::RocksStore, name: &'static str) -> Self {
        Self {
            db: Arc::clone(store.db_handle()),
            name,
            cipher: store.cipher().cloned(),
            sync_writes: store.sync_writes(),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub(super) fn is_sealed(&self) -> bool {
        self.cipher.is_some()
    }

    pub(super) fn cf(&self) -> Result<Arc<BoundColumnFamily<'_>>> {
        self.db
            .cf_handle(self.name)
            .ok_or(NotesDbError::MissingColumnFamily(self.name))
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, ()> {
        // It guards `()`: a panic while held left nothing half-changed.
        self.write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn get<T: DeserializeOwned>(&self, key: &[u8]) -> Result<Option<T>> {
        let bytes = self
            .db
            .get_cf(&self.cf()?, key)
            .map_err(|source| rocks("reading a notes row", source))?;
        bytes.map(|bytes| self.decode(&bytes)).transpose()
    }

    pub(super) fn get_raw(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        self.db
            .get_cf(&self.cf()?, key)
            .map_err(|source| rocks("reading a notes row", source))
    }

    /// Every row whose key starts with `prefix`, decoded, in key order.
    pub(super) fn scan<T: DeserializeOwned>(&self, prefix: &[u8]) -> Result<Vec<(Vec<u8>, T)>> {
        let cf = self.cf()?;
        let mut rows = Vec::new();
        for item in self.db.prefix_iterator_cf(&cf, prefix) {
            let (key, value) = item.map_err(|source| rocks("scanning notes rows", source))?;
            if !key.starts_with(prefix) {
                break;
            }
            rows.push((key.to_vec(), self.decode(&value)?));
        }
        Ok(rows)
    }

    pub(super) fn put<T: Serialize>(
        &self,
        batch: &mut WriteBatch,
        key: &[u8],
        value: &T,
    ) -> Result<()> {
        batch.put_cf(&self.cf()?, key, self.encode(value)?);
        Ok(())
    }

    pub(super) fn put_raw(&self, batch: &mut WriteBatch, key: &[u8], value: &[u8]) -> Result<()> {
        batch.put_cf(&self.cf()?, key, value);
        Ok(())
    }

    pub(super) fn delete(&self, batch: &mut WriteBatch, key: &[u8]) -> Result<()> {
        batch.delete_cf(&self.cf()?, key);
        Ok(())
    }

    pub(super) fn commit(&self, batch: WriteBatch) -> Result<()> {
        let mut opts = WriteOptions::default();
        opts.set_sync(self.sync_writes);
        self.db
            .write_opt(batch, &opts)
            .map_err(|source| rocks("writing notes rows", source))
    }

    fn encode<T: Serialize>(&self, value: &T) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(value).map_err(|source| NotesDbError::Serde {
            context: "encoding a notes row",
            source,
        })?;
        match &self.cipher {
            Some(cipher) => cipher.seal(&plain).map_err(|source| NotesDbError::Seal {
                context: "sealing a notes row",
                source,
            }),
            None => Ok(plain),
        }
    }

    fn decode<T: DeserializeOwned>(&self, bytes: &[u8]) -> Result<T> {
        let plain = match &self.cipher {
            Some(cipher) => {
                Cow::Owned(cipher.open(bytes).map_err(|source| NotesDbError::Seal {
                    context: "opening a notes row",
                    source,
                })?)
            }
            None => Cow::Borrowed(bytes),
        };
        serde_json::from_slice(&plain).map_err(|source| NotesDbError::Serde {
            context: "decoding a notes row",
            source,
        })
    }
}

fn rocks(context: &'static str, source: rocksdb::Error) -> NotesDbError {
    NotesDbError::Rocks { context, source }
}
