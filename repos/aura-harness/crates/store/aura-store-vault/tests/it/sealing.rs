//! Sealing at rest: the store key around every row, the vault key around
//! values, swapped and rolled-back rows refused, and `rekey`.

use crate::support::{
    call, contains, entry, put, raw_rows, raw_vault_row, sealed_store, vault, write_raw_vault_row,
    SECRET,
};
use aura_store_db::{cf, SealCipher};
use aura_store_vault::{Principal, SecretValue, VaultError};

#[test]
fn every_raw_row_in_both_families_is_sealed() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    put(
        &vault,
        &entry("runpod"),
        &SecretValue::login("alice", SECRET),
    );
    vault.use_secret(&entry("runpod"), &call("runpod")).unwrap();
    for family in [cf::VAULT, cf::VAULT_AUDIT] {
        let rows = raw_rows(&store, family);
        assert!(!rows.is_empty(), "{family}");
        for (key, value) in rows {
            let key = String::from_utf8_lossy(&key);
            assert!(SealCipher::is_sealed(&value), "{family} {key}");
            assert!(
                !contains(&value, SECRET) && !contains(&value, "alice"),
                "{key}"
            );
        }
    }
}

#[test]
fn a_value_row_copied_over_another_entry_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    put(
        &vault,
        &entry("runpod"),
        &SecretValue::api_key("runpod-key"),
    );
    put(&vault, &entry("boxd"), &SecretValue::api_key(SECRET));
    let boxd_row = raw_vault_row(&store, "val/integration.boxd");
    write_raw_vault_row(&store, "val/integration.runpod", &boxd_row);
    let swapped = vault.use_secret(&entry("runpod"), &call("runpod"));
    assert!(
        matches!(swapped, Err(VaultError::Tampered { what: "name", .. })),
        "{swapped:?}"
    );
}

#[test]
fn an_old_version_written_back_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    put(&vault, &entry("runpod"), &SecretValue::api_key("old-key"));
    let old_row = raw_vault_row(&store, "val/integration.runpod");
    vault
        .rotate(
            &entry("runpod"),
            &SecretValue::api_key(SECRET),
            &Principal::User,
        )
        .unwrap();
    write_raw_vault_row(&store, "val/integration.runpod", &old_row);
    let rolled_back = vault.use_secret(&entry("runpod"), &call("runpod"));
    assert!(
        matches!(
            rolled_back,
            Err(VaultError::Tampered {
                what: "version",
                ..
            })
        ),
        "{rolled_back:?}"
    );
}

#[test]
fn rekey_keeps_values_and_shreds_older_copies() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    put(&vault, &entry("runpod"), &SecretValue::api_key(SECRET));
    put(&vault, &entry("boxd"), &SecretValue::generic("boxd-key"));
    let before = vault.entry(&entry("runpod")).unwrap().unwrap();
    let saved_row = raw_vault_row(&store, "val/integration.runpod");
    let stats = vault.rekey(&Principal::User).unwrap();
    assert_eq!((stats.entries, stats.key_version), (2, 2));
    let used = vault.use_secret(&entry("runpod"), &call("runpod")).unwrap();
    assert_eq!(used.expose(), SECRET);
    let keys: Vec<Vec<u8>> = raw_rows(&store, cf::VAULT)
        .into_iter()
        .map(|(key, _)| key)
        .filter(|key| key.starts_with(b"vk/"))
        .collect();
    assert_eq!(keys, [b"vk/00000000000000000002".to_vec()]);
    let after = vault.entry(&entry("runpod")).unwrap().unwrap();
    assert_eq!(after.version, before.version);
    assert_ne!(
        after.fingerprint, before.fingerprint,
        "a new key, a new fingerprint"
    );
    write_raw_vault_row(&store, "val/integration.runpod", &saved_row);
    let old_copy = vault.use_secret(&entry("runpod"), &call("runpod"));
    assert!(
        matches!(old_copy, Err(VaultError::Unreadable { .. })),
        "{old_copy:?}"
    );
}
