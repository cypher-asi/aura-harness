//! Shadow sync against a real local store and a throwaway Postgres.

use crate::pg::TestDb;
use aura_core_types::{AgentId, RecordEntry, Transaction, TransactionType};
use aura_db::ensure_personal_org;
use aura_store_db::{ReadStore, RocksStore, SealCipher, WriteStore};
use aura_store_shadow::{ShadowError, ShadowSync};
use std::sync::Arc;

/// A sealed local store in a temporary folder.
pub fn local() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[7; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

/// Append `n` chained entries to `agent`'s local record after its head.
pub fn commit(store: &RocksStore, agent: AgentId, n: u64) {
    commit_saying(store, agent, n, "prompt");
}

/// [`commit`] with entries saying `what`: equal payloads chain to equal
/// hashes, so two histories differ only if what they say does.
pub fn commit_saying(store: &RocksStore, agent: AgentId, n: u64, what: &str) {
    let head = store.get_head_seq(agent).unwrap();
    let mut prev = (head > 0).then(|| store.get_record_entry(agent, head).unwrap().tx.hash);
    for seq in head + 1..=head + n {
        let tx = Transaction::new_chained(
            agent,
            TransactionType::UserPrompt,
            format!("{what} {seq}").into_bytes(),
            prev.as_ref(),
        );
        prev = Some(tx.hash);
        let entry = RecordEntry::builder(seq, tx).build();
        store.append_entry_direct(agent, seq, &entry).unwrap();
    }
}

#[tokio::test]
async fn a_shadow_sync_copies_every_record_and_the_checker_agrees() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (a, b) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    commit(&store, a, 1_203);
    commit(&store, b, 4);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();

    let reports: Vec<_> = sync
        .sync_all()
        .await
        .into_iter()
        .map(Result::unwrap)
        .collect();
    let sent: u64 = reports.iter().map(|r| r.sent).sum();
    assert_eq!(sent, 1_207, "in batches of 500 and less");
    for agent in [a, b] {
        let check = sync.verify_agent(agent).await.unwrap();
        assert!(check.is_complete(), "{check:?}");
    }

    // A second pass sends nothing; new local entries follow on.
    let again = sync.sync_agent(a).await.unwrap();
    assert_eq!(again.sent, 0);
    commit(&store, a, 3);
    let more = sync.sync_agent(a).await.unwrap();
    assert_eq!((more.sent, more.remote_head), (3, 1_206));
    assert!(sync.verify_agent(a).await.unwrap().is_complete());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_open_to_the_local_entries() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([3; 32]);
    commit(&store, agent, 2);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    sync.sync_agent(agent).await.unwrap();

    let bodies: Vec<Vec<u8>> = sqlx::query_scalar("SELECT body FROM record_entries ORDER BY seq")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    assert_eq!(bodies.len(), 2);
    for body in &bodies {
        assert!(SealCipher::is_sealed(body), "sealed in the app");
        let text = String::from_utf8_lossy(body);
        assert!(!text.contains("prompt"), "no plaintext reaches Postgres");
    }
    db.close().await;
}

#[tokio::test]
async fn a_store_without_a_cipher_is_refused() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let plain = Arc::new(RocksStore::open(dir.path().join("db"), false).unwrap());
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let refused = ShadowSync::new(plain, db.app.clone(), tenant);
    assert!(matches!(refused, Err(ShadowError::NotSealed)));
    db.close().await;
}

#[tokio::test]
async fn a_local_record_that_disagrees_with_postgres_stops_the_sync() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([4; 32]);
    let (_one, first) = local();
    commit(&first, agent, 3);
    let sync = ShadowSync::new(Arc::clone(&first), db.app.clone(), tenant).unwrap();
    sync.sync_agent(agent).await.unwrap();
    drop(sync);

    // Another store with a different history for the same agent.
    let (_two, other) = local();
    commit_saying(&other, agent, 5, "another prompt");
    let sync = ShadowSync::new(Arc::clone(&other), db.app.clone(), tenant).unwrap();
    // Its lease waits for the first writer's to lapse; give it back.
    sqlx::query("UPDATE agent_heads SET writer_id = NULL")
        .execute(&db.admin)
        .await
        .unwrap();
    let err = sync.sync_agent(agent).await.unwrap_err();
    assert!(
        matches!(err, ShadowError::Diverged { seq: 3, .. }),
        "{err:?}"
    );
    let check = sync.verify_agent(agent).await.unwrap();
    assert_eq!(check.first_mismatch, Some(1));
    db.close().await;
}

#[tokio::test]
async fn a_second_writer_on_the_same_agent_is_refused() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([5; 32]);
    let (_one, store) = local();
    commit(&store, agent, 2);
    let first = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    let second = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    first.sync_agent(agent).await.unwrap();
    let err = second.sync_agent(agent).await.unwrap_err();
    assert!(
        matches!(err, ShadowError::Db(aura_db::DbError::NotWriter { .. })),
        "{err:?}"
    );
    db.close().await;
}
