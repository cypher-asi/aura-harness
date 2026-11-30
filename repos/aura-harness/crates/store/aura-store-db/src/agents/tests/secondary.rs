//! The registry read from a RocksDB secondary, as `aura db verify` does.

use super::*;

#[test]
fn a_secondary_loads_the_registry_without_a_snapshot() {
    let dir = TempDir::new().unwrap();
    let cipher = Arc::new(SealCipher::new(&[5u8; 32]));
    let primary = RocksStore::open_sealed(dir.path(), false, Some(Arc::clone(&cipher))).unwrap();
    let diff = sample_diff();
    AgentStore::for_store(&primary).apply(&diff).unwrap();
    let scratch = TempDir::new().unwrap();
    let secondary = RocksStore::open_secondary(dir.path(), scratch.path(), Some(cipher)).unwrap();
    let registry = AgentStore::for_store(&secondary);
    assert!(registry.load().is_err(), "a secondary takes no snapshot");
    assert_eq!(registry.load_latest().unwrap(), sorted_expected(&diff));
    assert_eq!(
        AgentStore::for_store(&primary).load_latest().unwrap(),
        sorted_expected(&diff)
    );
}
