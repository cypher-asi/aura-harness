use super::*;
use aura_store_db::SealCipher;
use aura_store_vault::{
    EntryName, FixedClock, NewMeta, Principal, SecretValue, UseContext, Vault as SecretVault,
};

const SECRET: &str = "rnd_live_0a1b2c3d4e5f";

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

fn sealed_store(dir: &std::path::Path) -> Arc<RocksStore> {
    let cipher = Arc::new(SealCipher::new(&[7; 32]));
    Arc::new(RocksStore::open_sealed(dir, false, Some(cipher)).unwrap())
}

fn fill(store: &RocksStore) {
    let vault = SecretVault::open(store, Arc::new(FixedClock::new(1_000))).unwrap();
    let name = EntryName::integration("runpod").unwrap();
    let value = SecretValue::login("alice", SECRET);
    vault
        .put(&name, &value, NewMeta::default(), &Principal::User)
        .unwrap();
    let call = UseContext {
        integration: "runpod".to_string(),
        agent: Some("a".to_string()),
        channel: None,
        cloud: false,
    };
    vault.use_secret(&name, &call).unwrap();
}

#[test]
fn rows_are_copied_sealed_and_the_key_is_left_behind() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    fill(&store);
    let rows = Vault::of_store(Arc::clone(&store)).rows().unwrap();
    let keys: Vec<(Table, String)> = rows
        .iter()
        .map(|row| (row.table, String::from_utf8_lossy(&row.key).into_owned()))
        .collect();
    assert_eq!(
        keys[..2],
        [
            (VAULT_ENTRIES, "meta/integration.runpod".to_string()),
            (VAULT_ENTRIES, "val/integration.runpod".to_string()),
        ]
    );
    assert_eq!(keys.iter().filter(|(t, _)| *t == VAULT_AUDIT).count(), 2);
    assert!(keys.iter().all(|(_, key)| !key.starts_with("vk/")));
    for row in &rows {
        assert!(!contains(&row.plain, SECRET));
        if row.key.starts_with(b"val/") {
            assert!(SealCipher::is_sealed(&row.plain), "still under the VK");
        } else {
            assert!(!contains(&row.plain, "alice"));
        }
    }
}

#[test]
fn a_store_without_a_key_has_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(RocksStore::open(dir.path(), false).unwrap());
    fill(&store);
    assert!(Vault::of_store(store).rows().unwrap().is_empty());
}
