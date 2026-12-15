//! Stores, clocks and raw rows for the tests.

use aura_store_db::{cf, RocksStore, SealCipher};
use aura_store_vault::{
    Clock, EntryName, FixedClock, NewMeta, Principal, SecretValue, UseContext, Vault,
};
use std::path::Path;
use std::sync::Arc;

/// When the tests run: early 2027.
pub const START: u64 = 1_800_000_000_000;

/// The value the tests store; nothing but the vault's value rows may
/// hold it.
pub const SECRET: &str = "rnd_live_4c1d9e0b7a6f";

/// A sealed store at `dir`.
pub fn sealed_store(dir: &Path) -> RocksStore {
    let cipher = Arc::new(SealCipher::new(&[9; 32]));
    RocksStore::open_sealed(dir, false, Some(cipher)).unwrap()
}

/// The vault of `store`, on a fixed clock.
pub fn vault(store: &RocksStore) -> Vault {
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(START));
    Vault::open(store, clock).unwrap()
}

/// `integration.<id>`.
pub fn entry(id: &str) -> EntryName {
    EntryName::integration(id).unwrap()
}

/// Store `value` as `name`, by the user.
pub fn put(vault: &Vault, name: &EntryName, value: &SecretValue) {
    vault
        .put(name, value, NewMeta::default(), &Principal::User)
        .unwrap();
}

/// A call of integration `id` for agent `a`.
pub fn call(id: &str) -> UseContext {
    UseContext {
        integration: id.to_string(),
        agent: Some("a".to_string()),
        channel: None,
        cloud: false,
    }
}

/// Every raw `(key, value)` of `family`, as RocksDB holds it.
pub fn raw_rows(store: &RocksStore, family: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
    let db = store.db_handle();
    let handle = db.cf_handle(family).unwrap();
    db.iterator_cf(&handle, rocksdb::IteratorMode::Start)
        .map(|row| {
            let (key, value) = row.unwrap();
            (key.into_vec(), value.into_vec())
        })
        .collect()
}

/// The raw row at `key` in the `vault` family.
pub fn raw_vault_row(store: &RocksStore, key: &str) -> Vec<u8> {
    let db = store.db_handle();
    let handle = db.cf_handle(cf::VAULT).unwrap();
    db.get_cf(&handle, key.as_bytes()).unwrap().unwrap()
}

/// Write `value` raw at `key` in the `vault` family.
pub fn write_raw_vault_row(store: &RocksStore, key: &str, value: &[u8]) {
    let db = store.db_handle();
    let handle = db.cf_handle(cf::VAULT).unwrap();
    db.put_cf(&handle, key.as_bytes(), value).unwrap();
}

/// Whether `haystack` holds `needle`.
pub fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}
