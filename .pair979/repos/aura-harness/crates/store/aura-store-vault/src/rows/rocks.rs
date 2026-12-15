//! [`RocksRows`]: rows in the hub's RocksDB, every value sealed with the
//! store's cipher, every batch one `WriteBatch`.

use super::{Batch, Family, Op, Row, Rows};
use crate::error::VaultError;
use aura_store_db::{RocksStore, SealCipher};
use rocksdb::{
    BoundColumnFamily, DBWithThreadMode, Direction, IteratorMode, MultiThreaded, WriteBatch,
    WriteOptions,
};
use std::sync::Arc;
use zeroize::Zeroizing;

type Db = DBWithThreadMode<MultiThreaded>;

/// Rows in a sealed store.
pub(crate) struct RocksRows {
    db: Arc<Db>,
    cipher: Arc<SealCipher>,
    sync_writes: bool,
}

impl RocksRows {
    /// The rows of `store`, or `None` when it isn't sealed: the vault
    /// never writes a row in plain text.
    pub(crate) fn for_store(store: &RocksStore) -> Option<Self> {
        Some(Self {
            db: Arc::clone(store.db_handle()),
            cipher: Arc::clone(store.cipher()?),
            sync_writes: store.sync_writes(),
        })
    }

    fn family(&self, family: Family) -> Result<Arc<BoundColumnFamily<'_>>, VaultError> {
        self.db
            .cf_handle(family.cf())
            .ok_or_else(|| VaultError::store("opening a family", family.cf()))
    }

    fn open(&self, family: Family, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        self.cipher
            .open(sealed)
            .map(Zeroizing::new)
            .map_err(|e| VaultError::store(format!("opening a row of {}", family.cf()), e))
    }

    fn staged(&self, batch: Batch) -> Result<WriteBatch, VaultError> {
        let mut out = WriteBatch::default();
        for op in batch.ops {
            match op {
                Op::Put { family, key, value } => {
                    let sealed = self
                        .cipher
                        .seal(&value)
                        .map_err(|e| VaultError::store("sealing a row", e))?;
                    out.put_cf(&self.family(family)?, key, sealed);
                }
                Op::Delete { family, key } => out.delete_cf(&self.family(family)?, key),
            }
        }
        Ok(out)
    }
}

impl Rows for RocksRows {
    fn get(&self, family: Family, key: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        let sealed = self
            .db
            .get_cf(&self.family(family)?, key)
            .map_err(|e| VaultError::store("reading a row", e))?;
        sealed.map(|sealed| self.open(family, &sealed)).transpose()
    }

    fn scan(&self, family: Family, prefix: &[u8]) -> Result<Vec<Row>, VaultError> {
        let handle = self.family(family)?;
        let mut rows = Vec::new();
        let mode = IteratorMode::From(prefix, Direction::Forward);
        for item in self.db.iterator_cf(&handle, mode) {
            let (key, sealed) = item.map_err(|e| VaultError::store("scanning rows", e))?;
            if !key.starts_with(prefix) {
                break;
            }
            rows.push((key.into_vec(), self.open(family, &sealed)?));
        }
        Ok(rows)
    }

    fn last_key(&self, family: Family) -> Result<Option<Vec<u8>>, VaultError> {
        let handle = self.family(family)?;
        let mut rows = self.db.iterator_cf(&handle, IteratorMode::End);
        rows.next()
            .transpose()
            .map(|row| row.map(|(key, _)| key.into_vec()))
            .map_err(|e| VaultError::store("reading the last row", e))
    }

    fn write(&self, batch: Batch) -> Result<(), VaultError> {
        let batch = self.staged(batch)?;
        let mut opts = WriteOptions::default();
        opts.set_sync(self.sync_writes);
        self.db
            .write_opt(batch, &opts)
            .map_err(|e| VaultError::store("writing", e))
    }

    fn is_persistent(&self) -> bool {
        true
    }
}
