//! `note_entities`: what the user wrote about an entity in Details.

use super::codec::{Family, Result};
use super::{EntityKey, EntityKind, EntityRecord};
use crate::cf;
use rocksdb::WriteBatch;

/// The entity fields of Details.
#[derive(Clone)]
pub struct NoteEntityStore {
    family: Family,
}

impl std::fmt::Debug for NoteEntityStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteEntityStore")
            .field("sealed", &self.family.is_sealed())
            .finish_non_exhaustive()
    }
}

fn key(entity: &EntityKey) -> Vec<u8> {
    format!("e/{}/{}", entity.kind.as_str(), entity.canonical).into_bytes()
}

impl NoteEntityStore {
    /// The entity fields of `store`, sealed when it is.
    #[must_use]
    pub fn for_store(store: &crate::RocksStore) -> Self {
        Self {
            family: Family::of(store, cf::NOTE_ENTITIES),
        }
    }

    /// What was written about `entity`, if anything.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn get(&self, entity: &EntityKey) -> Result<Option<EntityRecord>> {
        self.family.get(&key(entity))
    }

    /// Store `record`, replacing what was there.
    ///
    /// # Errors
    /// Sealing, encoding and store failures.
    pub fn put(&self, record: &EntityRecord) -> Result<()> {
        let _guard = self.family.lock();
        let mut batch = WriteBatch::default();
        self.family.put(&mut batch, &key(&record.key), record)?;
        self.family.commit(batch)
    }

    /// Store each of `records` that has no row yet, in one batch: the
    /// textcat import, which never replaces what the user wrote in Aura.
    /// Returns how many were stored.
    ///
    /// # Errors
    /// Sealing, encoding and store failures.
    pub fn put_missing(&self, records: &[EntityRecord]) -> Result<usize> {
        let _guard = self.family.lock();
        let mut batch = WriteBatch::default();
        let mut stored = 0;
        for record in records {
            if self.family.get_raw(&key(&record.key))?.is_none() {
                self.family.put(&mut batch, &key(&record.key), record)?;
                stored += 1;
            }
        }
        self.family.commit(batch)?;
        Ok(stored)
    }

    /// Forget what was written about `entity`.
    ///
    /// # Errors
    /// Store failures.
    pub fn remove(&self, entity: &EntityKey) -> Result<()> {
        let _guard = self.family.lock();
        let mut batch = WriteBatch::default();
        self.family.delete(&mut batch, &key(entity))?;
        self.family.commit(batch)
    }

    /// Every record of `kind` (every kind when `None`), by key.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn list(&self, kind: Option<EntityKind>) -> Result<Vec<EntityRecord>> {
        let prefix = match kind {
            Some(kind) => format!("e/{}/", kind.as_str()),
            None => "e/".to_owned(),
        };
        Ok(self
            .family
            .scan::<EntityRecord>(prefix.as_bytes())?
            .into_iter()
            .map(|(_, record)| record)
            .collect())
    }
}
