//! [`open_secondary`]: reads a sealed store and changes nothing; refuses
//! a store it would have to prepare.

use super::support::*;
use crate::local_store::{open_secondary, KeySource, LocalStoreError};
use aura_core_types::{AgentId, RecordEntry};
use aura_store_db::seal_migration::migrating_dir;
use aura_store_db::{ReadStore, RocksStore};
use tempfile::TempDir;

/// Every agent's record. (The registry's load takes a RocksDB snapshot,
/// which a secondary can't; verify reads only records.)
fn records(store: &RocksStore) -> Vec<(AgentId, Vec<RecordEntry>)> {
    let agents = store.agents_with_records().unwrap();
    agents
        .into_iter()
        .map(|agent| (agent, store.scan_record(agent, 1, 1_000).unwrap()))
        .collect()
}

impl Fixture {
    fn secondary(&self, keys: Option<&KeySource>) -> Result<RocksStore, LocalStoreError> {
        let scratch = TempDir::new().unwrap();
        open_secondary(&self.data(), &self.db(), scratch.path(), keys)
    }

    fn file_keys(&self) -> KeySource {
        KeySource::File(self.key_file())
    }
}

#[test]
fn a_sealed_store_reads_back_and_nothing_on_disk_changes() {
    let f = Fixture::new();
    let primary = f.open().unwrap();
    fill(&primary);
    let written = records(&primary);
    assert!(!written.is_empty(), "the fixture records prompts");
    drop(primary);
    let before = snapshot(&f.dir_root());

    let store = f.secondary(Some(&f.file_keys())).unwrap();
    assert!(store.cipher().is_some());
    assert_eq!(records(&store), written, "the same entries, opened");
    drop(store);
    assert_eq!(snapshot(&f.dir_root()), before, "no file made or changed");
}

#[test]
fn an_unencrypted_store_is_refused_not_encrypted() {
    let f = Fixture::new();
    f.plain_store();
    let err = f.secondary(Some(&f.file_keys())).err().expect("refused");
    assert!(matches!(err, LocalStoreError::NotSealed { .. }), "{err:?}");
    assert!(!f.is_marked_sealed());
    assert!(!f.key_file().exists(), "no key made");
}

#[test]
fn a_half_done_encryption_is_refused() {
    let f = Fixture::new();
    drop(f.open().unwrap());
    std::fs::create_dir_all(migrating_dir(&f.db())).unwrap();
    let err = f.secondary(Some(&f.file_keys())).err().expect("refused");
    assert!(matches!(err, LocalStoreError::Unsettled { .. }), "{err:?}");
}

#[test]
fn a_missing_or_wrong_key_is_refused_and_none_is_made() {
    let f = Fixture::new();
    drop(f.open().unwrap());
    let err = f.secondary(None).err().expect("refused");
    assert!(matches!(err, LocalStoreError::MissingKey { .. }), "{err:?}");

    let elsewhere = TempDir::new().unwrap();
    let absent = KeySource::File(elsewhere.path().join("store.key"));
    let err = f.secondary(Some(&absent)).err().expect("refused");
    assert!(matches!(err, LocalStoreError::MissingKey { .. }), "{err:?}");
    assert!(!elsewhere.path().join("store.key").exists(), "no key made");

    let wrong = elsewhere.path().join("wrong.key");
    std::fs::write(&wrong, "ab".repeat(32)).unwrap();
    let err = f
        .secondary(Some(&KeySource::File(wrong)))
        .err()
        .expect("refused");
    assert!(matches!(err, LocalStoreError::WrongKey { .. }), "{err:?}");
}

#[test]
fn looking_up_an_existing_key_source_creates_no_store_id() {
    let dir = TempDir::new().unwrap();
    // Only when no key file is named: the variable picks the file.
    if std::env::var_os(crate::local_store::keys::ENV_STATE_KEY_FILE).is_some() {
        return;
    }
    assert!(KeySource::existing(dir.path()).unwrap().is_none());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
