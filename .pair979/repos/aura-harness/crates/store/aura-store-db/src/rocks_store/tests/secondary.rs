//! A secondary opened beside a live primary: it reads, and never writes.

use super::support::*;
use crate::rocks_store::*;
use crate::seal::SealCipher;
use crate::store::ReadStore;
use crate::store::WriteStore;
use aura_core_types::{AgentId, RecordEntry};
use std::sync::Arc;
use tempfile::TempDir;

#[test]
fn a_secondary_beside_a_live_primary_reads_its_entries_and_cannot_write() {
    let (primary, dir) = create_sealed_test_store([9; 32]);
    let agent = AgentId::generate();
    for seq in 1..=3 {
        let entry = RecordEntry::builder(seq, create_test_tx(agent)).build();
        primary.append_entry_direct(agent, seq, &entry).unwrap();
    }

    let scratch = TempDir::new().unwrap();
    let cipher = Arc::new(SealCipher::new(&[9; 32]));
    let secondary = RocksStore::open_secondary(dir.path(), scratch.path(), Some(cipher)).unwrap();

    assert_eq!(secondary.get_head_seq(agent).unwrap(), 3);
    assert_eq!(
        secondary.scan_record(agent, 1, 10).unwrap(),
        primary.scan_record(agent, 1, 10).unwrap()
    );
    let next = RecordEntry::builder(4, create_test_tx(agent)).build();
    assert!(secondary.append_entry_direct(agent, 4, &next).is_err());
    assert!(secondary.enqueue_tx(&create_test_tx(agent)).is_err());
    assert_eq!(primary.get_head_seq(agent).unwrap(), 3, "nothing landed");
}

#[test]
fn a_secondary_of_no_database_is_refused() {
    let (missing, scratch) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    assert!(RocksStore::open_secondary(missing.path().join("db"), scratch.path(), None).is_err());
}
