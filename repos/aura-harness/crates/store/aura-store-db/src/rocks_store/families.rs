//! Listing a whole column family, values opened: for whatever copies a
//! family somewhere else (the Postgres copy of phase 5).

use super::RocksStore;
use crate::error::{backend, StoreError};
use crate::migrate::SEALED_VALUE_CFS;
use rocksdb::IteratorMode;

/// A family's rows: each key and its opened value.
pub type FamilyRows = Vec<(Vec<u8>, Vec<u8>)>;

impl RocksStore {
    /// Every `(key, value)` of the column family `family`, in key order,
    /// each value opened when the family is sealed. Reads the database as
    /// it stands, without a snapshot, so it works on a secondary too.
    ///
    /// # Errors
    /// No such family, or it can't be read or a value opened.
    pub fn family_values(&self, family: &str) -> Result<FamilyRows, StoreError> {
        self.family_values_where(family, |_| true)
    }

    /// [`Self::family_values`] of the rows whose key `keep` accepts. A
    /// row it refuses is never opened, so its value is never in memory in
    /// the clear (the vault's key rows).
    ///
    /// # Errors
    /// No such family, or it can't be read or a value opened.
    pub fn family_values_where(
        &self,
        family: &str,
        keep: impl Fn(&[u8]) -> bool,
    ) -> Result<FamilyRows, StoreError> {
        let cf = self.cf(family)?;
        let sealed = SEALED_VALUE_CFS.contains(&family);
        let mut rows = Vec::new();
        for row in self.db.iterator_cf(&cf, IteratorMode::Start) {
            let (key, value) = row.map_err(backend)?;
            if !keep(&key) {
                continue;
            }
            let value = if sealed {
                self.open_value(&value)?.into_owned()
            } else {
                value.into_vec()
            };
            rows.push((key.into_vec(), value));
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use crate::cf;
    use crate::rocks_store::RocksStore;
    use crate::seal::SealCipher;
    use crate::store::ReadStore;
    use aura_core_types::UserToolDefaults;
    use std::sync::Arc;

    #[test]
    fn a_sealed_family_lists_opened_values_in_key_order() {
        let dir = tempfile::tempdir().unwrap();
        let cipher = Arc::new(SealCipher::new(&[4; 32]));
        let store = RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap();
        let defaults = UserToolDefaults::default();
        store.put_user_tool_defaults("u2", &defaults).unwrap();
        store.put_user_tool_defaults("u1", &defaults).unwrap();
        let rows = store.family_values(cf::USER_TOOL_DEFAULTS).unwrap();
        let keys: Vec<&[u8]> = rows.iter().map(|(key, _)| key.as_slice()).collect();
        assert_eq!(keys, [&b"u1"[..], b"u2"]);
        let back: UserToolDefaults = serde_json::from_slice(&rows[0].1).unwrap();
        assert_eq!(back, defaults);
    }

    #[test]
    fn a_refused_row_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        let cipher = Arc::new(SealCipher::new(&[4; 32]));
        let store = RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap();
        store
            .put_user_tool_defaults("u1", &UserToolDefaults::default())
            .unwrap();
        let db = store.db_handle();
        let family = db.cf_handle(cf::USER_TOOL_DEFAULTS).unwrap();
        db.put_cf(&family, b"skip/raw", b"not sealed").unwrap();
        drop(family);
        assert!(store.family_values(cf::USER_TOOL_DEFAULTS).is_err());
        let kept = store
            .family_values_where(cf::USER_TOOL_DEFAULTS, |key| !key.starts_with(b"skip/"))
            .unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].0, b"u1");
    }

    #[test]
    fn an_unknown_family_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = RocksStore::open(dir.path(), false).unwrap();
        assert!(store.family_values("no_such_family").is_err());
    }
}
