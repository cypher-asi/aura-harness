//! [`MemoryRows`]: rows kept for the session only, when the store has
//! no key and the vault must not write in plain text.

use super::{Batch, Family, Op, Row, Rows};
use crate::error::VaultError;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use zeroize::Zeroizing;

type Map = BTreeMap<(Family, Vec<u8>), Zeroizing<Vec<u8>>>;

/// Rows in memory.
#[derive(Default)]
pub(crate) struct MemoryRows {
    rows: Mutex<Map>,
    /// Fail the next write, for atomicity tests.
    fail_next_write: AtomicBool,
}

impl MemoryRows {
    fn lock(&self) -> MutexGuard<'_, Map> {
        // A panic mid-write applies nothing (writes are staged first), so
        // the map is consistent after poisoning.
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Make the next write fail before it changes anything.
    #[cfg(test)]
    pub(crate) fn fail_next_write(&self) {
        self.fail_next_write.store(true, Ordering::SeqCst);
    }
}

impl Rows for MemoryRows {
    fn get(&self, family: Family, key: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        Ok(self.lock().get(&(family, key.to_vec())).cloned())
    }

    fn scan(&self, family: Family, prefix: &[u8]) -> Result<Vec<Row>, VaultError> {
        let rows = self.lock();
        Ok(rows
            .range((family, prefix.to_vec())..)
            .take_while(|((f, key), _)| *f == family && key.starts_with(prefix))
            .map(|((_, key), value)| (key.clone(), value.clone()))
            .collect())
    }

    fn last_key(&self, family: Family) -> Result<Option<Vec<u8>>, VaultError> {
        Ok(self
            .lock()
            .keys()
            .rfind(|(f, _)| *f == family)
            .map(|(_, key)| key.clone()))
    }

    fn write(&self, batch: Batch) -> Result<(), VaultError> {
        if self.fail_next_write.swap(false, Ordering::SeqCst) {
            return Err(VaultError::store("writing", "injected failure"));
        }
        let mut rows = self.lock();
        for op in batch.ops {
            match op {
                Op::Put { family, key, value } => {
                    rows.insert((family, key), value);
                }
                Op::Delete { family, key } => {
                    rows.remove(&(family, key));
                }
            }
        }
        Ok(())
    }

    fn is_persistent(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(text.as_bytes().to_vec())
    }

    #[test]
    fn scans_stay_in_their_family_and_prefix() {
        let rows = MemoryRows::default();
        let mut batch = Batch::default();
        batch.put(Family::Vault, b"meta/a".to_vec(), value("1"));
        batch.put(Family::Vault, b"meta/b".to_vec(), value("2"));
        batch.put(Family::Vault, b"val/a".to_vec(), value("3"));
        batch.put(Family::Audit, b"meta/z".to_vec(), value("4"));
        rows.write(batch).unwrap();
        let keys: Vec<_> = rows
            .scan(Family::Vault, b"meta/")
            .unwrap()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, [b"meta/a".to_vec(), b"meta/b".to_vec()]);
        assert_eq!(
            rows.last_key(Family::Vault).unwrap(),
            Some(b"val/a".to_vec())
        );
        assert_eq!(
            rows.last_key(Family::Audit).unwrap(),
            Some(b"meta/z".to_vec())
        );
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let rows = MemoryRows::default();
        rows.fail_next_write();
        let mut batch = Batch::default();
        batch.put(Family::Vault, b"k".to_vec(), value("v"));
        assert!(rows.write(batch).is_err());
        assert_eq!(rows.get(Family::Vault, b"k").unwrap(), None);
    }
}
