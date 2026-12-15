//! The vault over a sealed store: what persists, what is copied, and the
//! fallback for a store without a key.

use crate::support::{call, contains, entry, put, raw_rows, sealed_store, vault, SECRET, START};
use aura_store_db::{cf, RocksStore, SealCipher};
use aura_store_vault::{
    AuditAction, AuditFilter, Clock, CloudDelivery, EntryMeta, FixedClock, NewMeta, Principal,
    SecretKind, SecretValue, Vault,
};
use std::sync::Arc;

#[test]
fn every_kind_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let values = [
        ("api", SecretValue::api_key(SECRET)),
        ("login", SecretValue::login("alice", SECRET)),
        ("token", SecretValue::token(SECRET, Some(START + 1))),
        ("generic", SecretValue::generic(SECRET)),
    ];
    {
        let store = sealed_store(dir.path());
        let vault = vault(&store);
        assert!(vault.is_persistent());
        for (id, value) in &values {
            put(&vault, &entry(id), value);
        }
    }
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    for (id, value) in &values {
        let back = vault.use_secret(&entry(id), &call(id)).unwrap();
        assert_eq!(back.kind(), value.kind());
        assert_eq!(back.expose(), SECRET);
        assert_eq!(back.username(), value.username());
        assert_eq!(back.expires_at_ms(), value.expires_at_ms());
    }
    let token = vault.entry(&entry("token")).unwrap().unwrap();
    assert_eq!(token.kind, SecretKind::Token);
    assert_eq!(token.expires_at_ms, Some(START + 1));
}

#[test]
fn the_audit_continues_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = sealed_store(dir.path());
        put(
            &vault(&store),
            &entry("runpod"),
            &SecretValue::api_key(SECRET),
        );
    }
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    vault.use_secret(&entry("runpod"), &call("runpod")).unwrap();
    let events = vault.audit(&AuditFilter::default()).unwrap();
    let seqs: Vec<(u64, AuditAction)> = events.iter().map(|e| (e.seq, e.action)).collect();
    assert_eq!(seqs, [(2, AuditAction::Use), (1, AuditAction::Create)]);
    let only = AuditFilter {
        name: Some(entry("runpod")),
        limit: Some(1),
    };
    assert_eq!(vault.audit(&only).unwrap().len(), 1);
}

#[test]
fn the_postgres_copy_reads_rows_that_hold_no_value() {
    let dir = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let vault = vault(&store);
    let meta = NewMeta {
        label: "transfer".to_string(),
        cloud: CloudDelivery::HostBound {
            env: "RENDER_TRANSFER_TOKEN".to_string(),
            hosts: vec!["render.x.io".to_string()],
        },
        ..NewMeta::default()
    };
    let name = aura_store_vault::EntryName::new("integration.render-network.transfer").unwrap();
    vault
        .put(
            &name,
            &SecretValue::login("alice", SECRET),
            meta,
            &Principal::User,
        )
        .unwrap();
    vault.use_secret(&name, &call("render-network")).unwrap();
    // What a shadow domain sees: every row opened by the store key.
    let rows = store.family_values(cf::VAULT).unwrap();
    let keys: Vec<String> = rows
        .iter()
        .map(|(key, _)| String::from_utf8_lossy(key).into_owned())
        .collect();
    assert_eq!(keys[0], "meta/integration.render-network.transfer");
    assert!(keys[1].starts_with("val/") && keys[2].starts_with("vk/"));
    let meta: EntryMeta = serde_json::from_slice(&rows[0].1).unwrap();
    assert_eq!(meta.version, 1);
    for (key, value) in rows
        .iter()
        .chain(&store.family_values(cf::VAULT_AUDIT).unwrap())
    {
        assert!(!contains(value, SECRET), "{}", String::from_utf8_lossy(key));
        if !key.starts_with(b"val/") {
            assert!(
                !contains(value, "alice"),
                "{}",
                String::from_utf8_lossy(key)
            );
        }
    }
}

#[test]
fn a_store_without_a_key_keeps_the_vault_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    let store = RocksStore::open(dir.path(), false).unwrap();
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(START));
    let vault = Vault::open(&store, clock).unwrap();
    assert!(!vault.is_persistent());
    put(&vault, &entry("runpod"), &SecretValue::api_key(SECRET));
    let used = vault.use_secret(&entry("runpod"), &call("runpod")).unwrap();
    assert_eq!(used.expose(), SECRET);
    assert!(raw_rows(&store, cf::VAULT).is_empty());
    assert!(raw_rows(&store, cf::VAULT_AUDIT).is_empty());
}

#[test]
fn the_store_lists_and_seals_both_families() {
    for family in [cf::VAULT, cf::VAULT_AUDIT] {
        assert!(
            aura_store_db::migrate::ALL_CFS.contains(&family),
            "{family}"
        );
        assert!(
            aura_store_db::SEALED_VALUE_CFS.contains(&family),
            "{family}"
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let store =
        RocksStore::open_sealed(dir.path(), false, Some(Arc::new(SealCipher::new(&[1; 32]))));
    assert!(store
        .unwrap()
        .db_handle()
        .cf_handle(cf::VAULT_AUDIT)
        .is_some());
}

#[test]
fn a_read_only_vault_beside_the_writer_reads_but_never_writes() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let store = sealed_store(dir.path());
    let writer = vault(&store);
    put(&writer, &entry("boxd"), &SecretValue::api_key(SECRET));
    let cipher = Arc::new(SealCipher::new(&[9; 32]));
    let secondary = RocksStore::open_secondary(dir.path(), scratch.path(), Some(cipher)).unwrap();
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(START));
    let reader = Vault::open_read_only(&secondary, clock).unwrap();
    let call = aura_store_vault::UseContext::for_user("boxd");
    assert_eq!(
        reader.use_secret(&entry("boxd"), &call).unwrap().expose(),
        SECRET
    );
    let refused = reader.put(
        &entry("runpod"),
        &SecretValue::api_key("k"),
        NewMeta::default(),
        &Principal::User,
    );
    assert!(matches!(
        refused,
        Err(aura_store_vault::VaultError::ReadOnly)
    ));
    let events = writer.audit(&AuditFilter::default()).unwrap();
    assert_eq!(events.len(), 1, "the read-only use wasn't audited");
}
