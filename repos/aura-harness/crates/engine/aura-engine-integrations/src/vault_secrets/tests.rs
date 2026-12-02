use super::*;
use aura_store_db::RocksStore;
use aura_store_vault::{Access, FixedClock, Policy};

fn vault() -> Arc<Vault> {
    Arc::new(Vault::in_memory(Arc::new(FixedClock::new(1_000))))
}

fn id(id: &str) -> IntegrationId {
    IntegrationId::new(id).unwrap()
}

fn agent(agent: &str) -> Reader {
    Reader::Agent {
        agent: agent.to_string(),
        channel: None,
    }
}

#[test]
fn connect_rotate_and_disconnect_go_through_the_vault() {
    let secrets = VaultSecrets::new(vault());
    let runpod = id("runpod");
    assert!(!secrets.has(&runpod).unwrap());
    assert!(secrets.get(&runpod).unwrap().is_none());
    secrets.put(&runpod, &Secret::new("rp_first")).unwrap();
    secrets.put(&runpod, &Secret::new("rp_second")).unwrap();
    assert!(secrets.has(&runpod).unwrap());
    assert_eq!(secrets.get(&runpod).unwrap().unwrap().expose(), "rp_second");
    let name = EntryName::integration("runpod").unwrap();
    assert_eq!(secrets.vault().entry(&name).unwrap().unwrap().version, 2);
    assert!(secrets.remove(&runpod).unwrap());
    assert!(!secrets.remove(&runpod).unwrap());
}

#[test]
fn an_agent_reads_only_through_the_entry_policy() {
    let secrets = VaultSecrets::new(vault());
    let runpod = id("runpod");
    secrets.put(&runpod, &Secret::new("rp_key")).unwrap();
    let only_a = NewMeta {
        policy: Some(Policy {
            integrations: vec!["runpod".to_string()],
            access: Access::Only {
                agents: vec!["a".to_string()],
                channels: Vec::new(),
            },
        }),
        ..NewMeta::default()
    };
    let name = EntryName::integration("runpod").unwrap();
    secrets
        .vault()
        .update(&name, only_a, &Principal::User)
        .unwrap();
    assert!(secrets.get_for(&runpod, &agent("a")).unwrap().is_some());
    assert!(matches!(
        secrets.get_for(&runpod, &agent("b")),
        Err(IntegrationError::Denied { .. })
    ));
    assert!(
        secrets.get(&runpod).unwrap().is_some(),
        "the user still can"
    );
}

fn sealed_file(dir: &std::path::Path, entries: &[(&str, &str)]) -> SealedSecrets {
    let file = SealedSecrets::new(dir.join(crate::SECRETS_FILE), &[3; 32]);
    for (integration, secret) in entries {
        file.put(&id(integration), &Secret::new(*secret)).unwrap();
    }
    file
}

#[test]
fn the_sealed_file_moves_into_the_vault_and_is_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let file = sealed_file(dir.path(), &[("github", "ghp_x"), ("boxd", "bxd_file")]);
    let secrets = VaultSecrets::new(vault());
    secrets.put(&id("boxd"), &Secret::new("bxd_vault")).unwrap();
    assert_eq!(migrate_sealed_file(&file, secrets.vault()).unwrap(), 1);
    assert!(!file.path().exists());
    assert!(dir.path().join(MIGRATED_FILE).exists());
    assert_eq!(
        secrets.get(&id("github")).unwrap().unwrap().expose(),
        "ghp_x"
    );
    let boxd = secrets.get(&id("boxd")).unwrap().unwrap();
    assert_eq!(boxd.expose(), "bxd_vault", "the vault's wins");
    assert_eq!(migrate_sealed_file(&file, secrets.vault()).unwrap(), 0);
}

#[test]
fn a_failed_migration_keeps_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = sealed_file(dir.path(), &[("github", "ghp_x")]);
    let unsealed = tempfile::tempdir().unwrap();
    let store = RocksStore::open(unsealed.path(), false).unwrap();
    let read_only = Vault::open_read_only(&store, Arc::new(FixedClock::new(1))).unwrap();
    let error = migrate_sealed_file(&file, &read_only).unwrap_err();
    assert!(!error.to_string().contains("ghp_x"), "{error}");
    assert!(file.path().exists());
    assert_eq!(file.entries().unwrap().len(), 1);
}
