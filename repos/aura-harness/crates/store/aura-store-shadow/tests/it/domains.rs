//! Domains against a real local store and a throwaway Postgres: the
//! registry's copy, its passes and its verification.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_store_db::agents::{derive_agent_id, AgentRecord, AgentStore, RegistryDiff};
use aura_store_db::RocksStore;
use aura_store_shadow::{Domain, DomainFinding, Registry, ShadowSync};
use chrono::DateTime;
use std::sync::Arc;

fn agent(zns: &str, position: u64) -> AgentRecord {
    AgentRecord {
        agent_id: derive_agent_id(zns),
        zns_id: zns.to_string(),
        name: format!("agent {zns}"),
        created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        position,
        definition: None,
        parent: None,
        project_id: None,
        folder: None,
        archived: false,
        removed: false,
        title: None,
        code: None,
        subtitle: None,
        archived_at: None,
        spawned_by: None,
    }
}

fn put_agents(store: &RocksStore, agents: Vec<AgentRecord>) {
    let diff = RegistryDiff {
        agents_put: agents,
        ..RegistryDiff::default()
    };
    AgentStore::for_store(store).apply(&diff).unwrap();
}

fn delete_agent(store: &RocksStore, zns: &str) {
    let diff = RegistryDiff {
        agents_del: vec![derive_agent_id(zns)],
        ..RegistryDiff::default()
    };
    AgentStore::for_store(store).apply(&diff).unwrap();
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let registry: Arc<dyn Domain> = Arc::new(Registry::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![registry])
}

#[tokio::test]
async fn the_registry_is_copied_once_and_follows_edits_and_deletes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    put_agents(&store, vec![agent("a", 0), agent("b", 1)]);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.rows, first.sent, first.deleted), (2, 2, 0));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing changed, nothing sent"
    );
    let check = sync.verify_all().await;
    assert!(check.is_clean(), "{check:?}");
    assert_eq!(check.domains[0].finding(), DomainFinding::Match);
    assert_eq!(check.domains[0].matching, 2);

    let mut renamed = agent("a", 0);
    renamed.title = Some("A new title".to_string());
    put_agents(&store, vec![renamed]);
    delete_agent(&store, "b");
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert!(behind.is_clean(), "a copy behind is clean");
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (1, 1, 1));
    assert_eq!(
        sync.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_bad_refuses_primary_and_a_repair_puts_it_right() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    put_agents(&store, vec![agent("a", 0)]);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query("UPDATE keyed_rows SET body = overlay(body PLACING '\\x00'::bytea FROM 30 FOR 1)")
        .execute(&db.admin)
        .await
        .unwrap();
    let report = sync.verify_all().await;
    assert_eq!(report.domains[0].finding(), DomainFinding::Bad);
    let first = report.domains[0].first_bad.clone().unwrap();
    assert!(first.starts_with("agents/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the registry copy has 1 bad row(s)"), "{why}");

    // A pass by digests can't see it; a repairing pass sends it again.
    let quick = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(quick.sent, 0);
    assert!(sync.primary_check().await.is_err());
    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn each_writer_keeps_its_own_copy() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_one, first) = local();
    let (_two, second) = local();
    put_agents(&first, vec![agent("a", 0), agent("b", 1)]);
    put_agents(&second, vec![agent("c", 0)]);
    let one = syncing(&db, &first, Uuid::now_v7()).await;
    let two = syncing(&db, &second, Uuid::now_v7()).await;
    one.sync_domains().await.remove(0).unwrap();
    two.sync_domains().await.remove(0).unwrap();

    assert_eq!(one.verify_all().await.domains[0].matching, 2);
    assert_eq!(two.verify_all().await.domains[0].matching, 1);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE kind = $1")
        .bind(Table::Agents.code())
        .fetch_one(&db.admin)
        .await
        .unwrap();
    assert_eq!(rows, 3, "no copy deleted another's rows");
    db.close().await;
}

#[tokio::test]
async fn a_secondary_lists_the_same_registry_rows() {
    let (dir, store) = local();
    put_agents(&store, vec![agent("a", 0), agent("b", 1)]);
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let from_primary = Registry::new(Arc::clone(&store)).rows().unwrap();
    let from_secondary = Registry::secondary(Arc::new(secondary)).rows().unwrap();
    assert_eq!(from_primary.len(), 2);
    assert_eq!(from_primary, from_secondary);
}

#[tokio::test]
async fn the_agent_settings_are_copied_and_follow_a_delete() {
    use aura_store_db::ReadStore as _;
    use aura_store_shadow::Families;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let defaults = aura_core_types::UserToolDefaults::default();
    store.put_user_tool_defaults("u1", &defaults).unwrap();
    store.put_user_tool_defaults("u2", &defaults).unwrap();
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let settings: Arc<dyn Domain> = Arc::new(Families::settings(Arc::clone(&store)));
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![settings]);

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((sent.domain, sent.rows, sent.sent), ("settings", 2, 2));
    assert_eq!(
        sync.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    store.delete_user_tool_defaults("u2").unwrap();
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (1, 0, 1));
    let check = &sync.verify_all().await.domains[0];
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 1));
    db.close().await;
}

#[tokio::test]
async fn memories_are_copied_as_the_record_folds_them() {
    use aura_core_types::memory::{MemoryAuthor, MemoryChange, MemoryPayload};
    use aura_core_types::{AgentId, MemoryId, RecordEntry, Transaction};
    use aura_store_db::WriteStore as _;
    use aura_store_shadow::Families;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([8; 32]);
    let change = MemoryChange::Add {
        id: MemoryId::generate(),
        text: "the build uses nextest".into(),
        tags: Vec::new(),
    };
    let payload = MemoryPayload::new(change, MemoryAuthor::User, None, 10);
    let entry = RecordEntry::builder(1, Transaction::memory(agent, &payload)).build();
    store.append_entry_direct(agent, 1, &entry).unwrap();
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let memories: Arc<dyn Domain> = Arc::new(Families::memories(Arc::clone(&store)));
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![memories]);

    let sent = sync.sync_domains().await.remove(0).unwrap();
    assert!(sent.rows >= 1 && sent.sent == sent.rows, "{sent:?}");
    let check = &sync.verify_all().await.domains[0];
    assert_eq!(
        (check.domain, check.finding()),
        ("memories", DomainFinding::Match)
    );
    let bodies: Vec<Vec<u8>> = sqlx::query_scalar("SELECT body FROM keyed_rows")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    assert!(bodies
        .iter()
        .all(|b| !String::from_utf8_lossy(b).contains("nextest")));
    db.close().await;
}
