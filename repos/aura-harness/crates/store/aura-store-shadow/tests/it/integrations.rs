//! The integrations store against a real local store and a throwaway
//! Postgres: its first copy, resuming, verification, sealed columns, and
//! that no credential shows anywhere.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_engine_integrations::{IntegrationId, SealedSecrets, Secret, SecretStore as _};
use aura_store_db::{RocksStore, SealCipher};
use aura_store_shadow::{Domain, DomainFinding, Integrations, ShadowSync};
use std::path::Path;
use std::sync::Arc;

const GITHUB: &str = "ghp_live-test-github-credential-0123456789";
const BOXD: &str = "boxd_live-test-key-9876543210";
const BOXD_NEW: &str = "boxd_live-test-key-rotated-555";

/// The key `local()`'s store seals with, which the app's credentials
/// file is sealed with too.
const KEY: [u8; 32] = [7; 32];

fn folder(data_dir: &Path) -> std::path::PathBuf {
    data_dir.join(aura_store_shadow::integrations::DIR)
}

/// Store `secret` for `id` the way the app does.
fn put_secret(data_dir: &Path, id: &str, secret: &str) {
    let path = folder(data_dir).join(aura_engine_integrations::SECRETS_FILE);
    let secrets = SealedSecrets::new(path, &KEY);
    secrets
        .put(&IntegrationId::new(id).unwrap(), &Secret::new(secret))
        .unwrap();
}

/// Write the settings of `ids`, in the shape the app's `config.json` has.
fn put_settings(data_dir: &Path, ids: &[&str]) {
    let entries: serde_json::Map<String, serde_json::Value> = ids
        .iter()
        .map(|id| {
            let entry = serde_json::json!({
                "config": { "account": format!("{id}-account") },
                "access": { "kind": "all_agents" },
            });
            ((*id).to_string(), entry)
        })
        .collect();
    let file = serde_json::json!({ "integrations": entries });
    let path = folder(data_dir).join(aura_engine_integrations::SETTINGS_FILE);
    std::fs::create_dir_all(folder(data_dir)).unwrap();
    std::fs::write(path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, data_dir: &Path) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let integrations: Arc<dyn Domain> = Arc::new(Integrations::new(store, data_dir));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(Uuid::now_v7())
        .with_domains(vec![integrations])
}

/// Every copied integrations row, as `(kind, row_key, digest, body)`.
async fn copied(db: &TestDb) -> Vec<(i16, Vec<u8>, Vec<u8>, Vec<u8>)> {
    sqlx::query_as(
        "SELECT kind, row_key, digest, body FROM keyed_rows \
         WHERE kind IN ($1, $2) ORDER BY kind, row_key",
    )
    .bind(Table::Integrations.code())
    .bind(Table::IntegrationSecrets.code())
    .fetch_all(&db.admin)
    .await
    .unwrap()
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// Assert no credential is in `text`.
fn assert_no_secret(what: &str, text: &str) {
    for secret in [GITHUB, BOXD, BOXD_NEW] {
        assert!(!text.contains(secret), "{what} shows a credential: {text}");
    }
}

#[test]
fn the_file_names_are_the_apps() {
    use aura_store_shadow::integrations;
    assert_eq!(
        integrations::SETTINGS_FILE,
        aura_engine_integrations::SETTINGS_FILE
    );
    assert_eq!(
        integrations::SECRETS_FILE,
        aura_engine_integrations::SECRETS_FILE
    );
}

#[tokio::test]
async fn the_first_copy_is_sealed_and_sent_once() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    put_settings(dir.path(), &["github", "boxd"]);
    put_secret(dir.path(), "github", GITHUB);
    put_secret(dir.path(), "boxd", BOXD);
    let sync = syncing(&db, &store, dir.path()).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("integrations", 4, 4)
    );
    assert_no_secret("the report", &format!("{first:?}"));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing changed, nothing sent"
    );

    let cipher = SealCipher::new(&KEY);
    let rows = copied(&db).await;
    assert_eq!(rows.len(), 4);
    for (kind, key, digest, body) in &rows {
        assert!(SealCipher::is_sealed(body), "kind {kind}: body sealed");
        let plain = cipher.open(body).unwrap();
        assert_eq!(digest.as_slice(), cipher.digest(&plain).as_slice());
        for column in [key, digest, body] {
            assert!(!contains(column, GITHUB) && !contains(column, BOXD));
        }
    }
    let github = rows
        .iter()
        .find(|(kind, key, ..)| *kind == Table::IntegrationSecrets.code() && key == b"github")
        .unwrap();
    assert_eq!(cipher.open(&github.3).unwrap(), GITHUB.as_bytes());
    assert_eq!(
        github.2.as_slice(),
        cipher.digest(GITHUB.as_bytes()).as_slice()
    );
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    put_settings(dir.path(), &["github"]);
    put_secret(dir.path(), "github", GITHUB);
    let sync = syncing(&db, &store, dir.path()).await;
    let part = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(part.sent, 2);

    put_settings(dir.path(), &["github", "boxd"]);
    put_secret(dir.path(), "boxd", BOXD);
    let rest = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (rest.rows, rest.sent, rest.deleted),
        (4, 2, 0),
        "only the rest"
    );
    let keys: Vec<(i16, Vec<u8>)> = copied(&db)
        .await
        .into_iter()
        .map(|(kind, key, ..)| (kind, key))
        .collect();
    let mut unique = keys.clone();
    unique.dedup();
    assert_eq!((keys.len(), unique.len()), (4, 4), "no row twice");

    // A credentials file that won't open fails the pass: nothing lands,
    // and the copy's credentials are not taken for deleted.
    let path = folder(dir.path()).join(aura_engine_integrations::SECRETS_FILE);
    let good = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"not sealed").unwrap();
    put_settings(dir.path(), &["github"]);
    let err = sync.sync_domains().await.remove(0).unwrap_err();
    assert_no_secret("the error", &format!("{err} {err:?}"));
    assert_eq!(
        copied(&db).await.len(),
        4,
        "the failed pass deleted nothing"
    );

    std::fs::write(&path, good).unwrap();
    let after = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (after.sent, after.deleted),
        (0, 1),
        "only boxd's settings went"
    );
    db.close().await;
}

#[tokio::test]
async fn verify_finds_a_clean_copy_one_behind_and_a_bad_row() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    put_settings(dir.path(), &["github", "boxd"]);
    put_secret(dir.path(), "github", GITHUB);
    put_secret(dir.path(), "boxd", BOXD);
    let sync = syncing(&db, &store, dir.path()).await;
    sync.sync_domains().await.remove(0).unwrap();
    let clean = sync.verify_all().await;
    assert!(clean.is_clean(), "{clean:?}");
    assert_eq!(clean.domains[0].finding(), DomainFinding::Match);
    assert_eq!(clean.domains[0].matching, 4);

    put_secret(dir.path(), "boxd", BOXD_NEW);
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert!(behind.is_clean(), "a copy behind is clean");
    assert_no_secret("verify", &format!("{behind:?}"));
    sync.sync_domains().await.remove(0).unwrap();

    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 30, get_byte(body, 30) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(Table::IntegrationSecrets.code())
    .bind(&b"github"[..])
    .execute(&db.admin)
    .await
    .unwrap();
    let bad = sync.verify_all().await;
    assert!(!bad.is_clean());
    let check = &bad.domains[0];
    assert_eq!(check.finding(), DomainFinding::Bad);
    let named = check.first_bad.clone().unwrap();
    assert_eq!(named, format!("integration_secrets/{}", hex(b"github")));
    let why = sync.primary_check().await.unwrap_err();
    assert_no_secret("verify", &format!("{bad:?} {why}"));

    let quick = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(quick.sent, 0, "a pass by digests can't see it");
    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
