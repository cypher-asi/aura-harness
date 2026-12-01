//! Every store against `aura_db::ASSIGNED`, against each other, and
//! opened.

use super::ALL;
use crate::domains::{open_all, Opening};
use aura_db::{Table, ASSIGNED};
use aura_store_db::{RocksStore, SealCipher};
use std::collections::HashSet;
use std::sync::Arc;

fn tables() -> impl Iterator<Item = Table> {
    ALL.iter().flat_map(|store| store.tables.iter().copied())
}

fn record_row(_: &aura_core_types::RecordEntry) -> Option<Vec<u8>> {
    None
}

#[test]
fn every_table_has_the_code_and_name_aura_db_gave_it() {
    for table in tables() {
        assert!(
            ASSIGNED.contains(&(table.code(), table.name())),
            "{table:?} is not in aura_db::ASSIGNED: add its line to repos/aura-db/crates/aura-db/src/codes.rs"
        );
    }
}

#[test]
fn no_two_stores_share_a_code_a_table_or_a_name() {
    let all: Vec<Table> = tables().collect();
    let codes: HashSet<i16> = all.iter().map(|table| table.code()).collect();
    let names: HashSet<&str> = all.iter().map(|table| table.name()).collect();
    let stores: HashSet<&str> = ALL.iter().map(|store| store.name).collect();
    assert_eq!(codes.len(), all.len(), "a code used twice");
    assert_eq!(names.len(), all.len(), "a table name used twice");
    assert_eq!(
        stores.len(),
        ALL.len(),
        "a store listed twice, or two with one name"
    );
    assert!(ALL.iter().all(|store| !store.tables.is_empty()));
}

#[test]
fn every_store_opens_to_the_domain_it_declares_in_code_order() {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[7; 32]));
    let store =
        Arc::new(RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap());
    let cloud = dir.path().join("cloud");
    for secondary in [false, true] {
        let at = Opening {
            store: &store,
            data_dir: dir.path(),
            cloud_home: &cloud,
            secondary,
            record_row,
        };
        let domains = open_all(ALL, &at);
        let mut declared: Vec<_> = ALL.to_vec();
        declared.sort_by_key(|store| store.first_code());
        assert_eq!(domains.len(), declared.len());
        for (domain, store) in domains.iter().zip(&declared) {
            assert_eq!(domain.name(), store.name);
            assert_eq!(domain.tables(), store.tables, "{}", store.name);
        }
        assert_eq!(domains[0].name(), "registry", "the registry first");
    }
}
