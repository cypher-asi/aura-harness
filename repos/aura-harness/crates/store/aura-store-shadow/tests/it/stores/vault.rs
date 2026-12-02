//! The secrets vault against a real local store and a throwaway
//! Postgres: copied as stored, the vault key left behind, no value in
//! the clear, and a delete followed.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::ensure_personal_org;
use aura_store_shadow::stores::vault::{self, VAULT_ENTRIES};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use aura_store_vault::{EntryName, FixedClock, NewMeta, Principal, SecretValue, UseContext, Vault};
use std::sync::Arc;

const SECRET: &str = "rnd_live_copy-test-7f6e5d4c";

/// A vault in `store` holding one used entry, and that entry's name.
fn filled(store: &aura_store_db::RocksStore) -> (Vault, EntryName) {
    let secrets = Vault::open(store, Arc::new(FixedClock::new(1_000))).unwrap();
    let name = EntryName::integration("runpod").unwrap();
    let value = SecretValue::api_key(SECRET);
    secrets
        .put(&name, &value, NewMeta::default(), &Principal::User)
        .unwrap();
    let call = UseContext {
        integration: "runpod".to_string(),
        agent: Some("a".to_string()),
        channel: None,
        cloud: false,
    };
    secrets.use_secret(&name, &call).unwrap();
    (secrets, name)
}

/// The keys of the copied entry rows.
async fn entry_keys(db: &TestDb) -> Vec<Vec<u8>> {
    let keys: Vec<(Vec<u8>,)> =
        sqlx::query_as("SELECT row_key FROM keyed_rows WHERE kind = $1 ORDER BY row_key")
            .bind(VAULT_ENTRIES.code())
            .fetch_all(&db.admin)
            .await
            .unwrap();
    keys.into_iter().map(|(key,)| key).collect()
}

/// Whether any copied body holds the value in the clear.
async fn a_body_holds_the_value(db: &TestDb) -> bool {
    let bodies: Vec<(Vec<u8>,)> = sqlx::query_as("SELECT body FROM keyed_rows")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    bodies
        .iter()
        .any(|(body,)| body.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()))
}

#[tokio::test]
async fn the_vault_is_copied_without_its_key_or_a_value_in_the_clear() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (secrets, name) = filled(&store);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(vault::Vault::of_store(Arc::clone(&store)));
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![domain]);

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((sent.domain, sent.rows, sent.sent), ("vault", 4, 4));
    let check = &sync.verify_all().await.domains[0];
    assert_eq!(check.finding(), DomainFinding::Match);
    assert_eq!(
        entry_keys(&db).await,
        [
            b"meta/integration.runpod".to_vec(),
            b"val/integration.runpod".to_vec()
        ]
    );
    assert!(!a_body_holds_the_value(&db).await);

    assert!(secrets.delete(&name, &Principal::User).unwrap());
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (3, 1, 2));
    let check = &sync.verify_all().await.domains[0];
    assert_eq!(check.finding(), DomainFinding::Match);
    db.close().await;
}
