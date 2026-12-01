//! The memories against a real local store and a throwaway Postgres: the
//! first copy, edits and removals, verification and its sealed columns.

use crate::pg::TestDb;
use crate::sync::local;
use aura_core_types::memory::{MemoryAuthor, MemoryChange, MemoryPayload};
use aura_core_types::{AgentId, MemoryId, RecordEntry, Transaction};
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::{RocksStore, WriteStore as _};
use aura_store_shadow::stores::memories::{Memories, AGENT_MEMORIES};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::fmt::Write as _;
use std::sync::Arc;

/// Append `change` to `agent`'s record at `seq`, as the kernel commits it.
fn commit(store: &RocksStore, agent: AgentId, seq: u64, change: MemoryChange) {
    let payload = MemoryPayload::new(change, MemoryAuthor::User, None, seq * 10);
    let entry = RecordEntry::builder(seq, Transaction::memory(agent, &payload)).build();
    store.append_entry_direct(agent, seq, &entry).unwrap();
}

/// A memory whose text no column but the sealed body may hold.
fn add(id: MemoryId, n: u32) -> MemoryChange {
    MemoryChange::Add {
        id,
        text: format!("marker-{n}: the build uses nextest"),
        tags: Vec::new(),
    }
}

fn key(agent: AgentId, id: MemoryId) -> Vec<u8> {
    [agent.as_bytes().as_slice(), id.as_bytes().as_slice()].concat()
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let memories: Arc<dyn Domain> = Arc::new(Memories::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![memories])
}

/// `writer`'s copied memory rows.
async fn copied(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(AGENT_MEMORIES.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_memory_once_then_only_changes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (one, two) = (AgentId::generate(), AgentId::generate());
    let (kept, edited, removed) = (
        MemoryId::generate(),
        MemoryId::generate(),
        MemoryId::generate(),
    );
    commit(&store, one, 1, add(kept, 1));
    commit(&store, one, 2, add(edited, 2));
    commit(&store, two, 1, add(removed, 3));
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("memories", 3, 3));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing changed, nothing sent"
    );

    let edit = MemoryChange::Edit {
        id: edited,
        text: Some("marker-2: the build uses cargo test".into()),
        tags: None,
    };
    commit(&store, one, 3, edit);
    commit(&store, two, 2, MemoryChange::Remove { id: removed });
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (2, 1, 1));
    assert_eq!(copied(&db, writer).await, 2);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::generate();
    commit(&store, agent, 1, add(MemoryId::generate(), 1));
    commit(&store, agent, 2, add(MemoryId::generate(), 2));
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "memories");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 2));

    commit(&store, agent, 3, add(MemoryId::generate(), 3));
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 1);
    assert!(behind.is_clean(), "a copy behind is clean");

    sync.sync_domains().await.remove(0).unwrap();
    let caught_up = &sync.verify_all().await.domains[0];
    assert_eq!(
        (caught_up.finding(), caught_up.matching),
        (DomainFinding::Match, 3)
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_memory_is_bad_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::generate();
    let id = MemoryId::generate();
    commit(&store, agent, 1, add(id, 1));
    commit(&store, agent, 2, add(MemoryId::generate(), 2));
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(AGENT_MEMORIES.code())
    .bind(key(agent, id))
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let mut named = "memories/".to_string();
    for byte in key(agent, id) {
        write!(named, "{byte:02x}").unwrap();
    }
    assert_eq!(check.first_bad.as_deref(), Some(named.as_str()));
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the memories copy has 1 bad row(s)"), "{why}");

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_digests_are_keyed() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::generate();
    commit(&store, agent, 1, add(MemoryId::generate(), 1));
    commit(&store, agent, 2, add(MemoryId::generate(), 2));
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT row_key, digest, body FROM keyed_rows WHERE writer_id = $1 ORDER BY row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let local = Memories::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let cipher = store.cipher().unwrap();
    for ((row_key, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!(row_key, &row.key, "keys are as stored");
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        let shows = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(b"marker-"), "a body says what it holds");
        assert!(!digest.windows(7).any(|w| w == b"marker-"));
    }
    db.close().await;
}
