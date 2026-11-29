//! The record's invariants against a real Postgres: ordering, the hash
//! chain, one writer, atomic commits, retried batches, concurrent
//! appends, replay, and tenancy.

use crate::support::TestDb;
use aura_db::{
    acquire_writer, append, ensure_personal_org, head, heads, release_writer, scan, AgentKey,
    DbError, Lease, RecordRow, Tenant, TenantTx, Uuid,
};
use std::time::Duration;

const LEASE: Duration = Duration::from_secs(60);

fn hash(seq: u64) -> Vec<u8> {
    let mut out = vec![0_u8; 32];
    out[..8].copy_from_slice(&seq.to_be_bytes());
    out[31] = 0xa5;
    out
}

/// Entries `from..=to`, chained, each body naming its seq.
fn rows(from: u64, to: u64) -> Vec<RecordRow> {
    (from..=to)
        .map(|seq| RecordRow {
            seq,
            tx_hash: hash(seq),
            prev_hash: (seq > 1).then(|| hash(seq - 1)),
            kind: 3,
            body: format!("sealed body {seq}").into_bytes(),
        })
        .collect()
}

async fn writer(db: &TestDb, tenant: Tenant, agent: AgentKey) -> Lease {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let lease = acquire_writer(&mut tx, agent, Uuid::now_v7(), LEASE)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    lease
}

async fn commit(
    db: &TestDb,
    tenant: Tenant,
    lease: Lease,
    batch: &[RecordRow],
) -> Result<u64, DbError> {
    let mut tx = TenantTx::begin(&db.app, tenant).await?;
    let head = append(&mut tx, lease, batch).await?;
    tx.commit().await?;
    Ok(head)
}

async fn all(db: &TestDb, tenant: Tenant, agent: AgentKey) -> Vec<RecordRow> {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    scan(&mut tx, agent, 1, 10_000).await.unwrap()
}

#[tokio::test]
async fn appends_run_on_from_the_head_and_replay_the_exact_bytes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([7; 32]);
    let lease = writer(&db, tenant, agent).await;
    assert_eq!(commit(&db, tenant, lease, &rows(1, 3)).await.unwrap(), 3);
    assert_eq!(commit(&db, tenant, lease, &rows(4, 10)).await.unwrap(), 10);

    let replayed = all(&db, tenant, agent).await;
    assert_eq!(replayed, rows(1, 10), "the exact rows, in seq order");
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let now = head(&mut tx, agent).await.unwrap();
    assert_eq!((now.seq, now.hash), (10, Some(hash(10))));
    let page = scan(&mut tx, agent, 4, 3).await.unwrap();
    assert_eq!(page.iter().map(|r| r.seq).collect::<Vec<_>>(), [4, 5, 6]);
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn a_gap_or_a_broken_chain_is_refused_and_nothing_lands() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([1; 32]);
    let lease = writer(&db, tenant, agent).await;
    commit(&db, tenant, lease, &rows(1, 2)).await.unwrap();

    let gap = commit(&db, tenant, lease, &rows(4, 5)).await;
    assert!(
        matches!(
            gap,
            Err(DbError::OutOfOrder {
                head: 2,
                got: 4,
                ..
            })
        ),
        "{gap:?}"
    );
    let mut forged = rows(3, 3);
    forged[0].prev_hash = Some(hash(99));
    let broken = commit(&db, tenant, lease, &forged).await;
    assert!(
        matches!(broken, Err(DbError::ChainBroken { seq: 3, .. })),
        "{broken:?}"
    );
    let first_again = commit(
        &db,
        tenant,
        lease,
        &[RecordRow {
            seq: 1,
            ..rows(1, 1)[0].clone()
        }],
    )
    .await;
    assert!(
        first_again.is_ok(),
        "a repeat of a stored entry is skipped: {first_again:?}"
    );
    assert_eq!(all(&db, tenant, agent).await, rows(1, 2));
    db.close().await;
}

#[tokio::test]
async fn a_retried_batch_is_skipped_and_a_different_one_is_split_brain() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([2; 32]);
    let lease = writer(&db, tenant, agent).await;
    commit(&db, tenant, lease, &rows(1, 5)).await.unwrap();

    // A flush retried after its commit wasn't acknowledged, plus more.
    assert_eq!(commit(&db, tenant, lease, &rows(3, 7)).await.unwrap(), 7);
    assert_eq!(all(&db, tenant, agent).await, rows(1, 7), "no duplicates");

    let mut other = rows(6, 8);
    other[0].tx_hash = vec![0xee; 32];
    other[1].prev_hash = Some(vec![0xee; 32]);
    let diverged = commit(&db, tenant, lease, &other).await;
    assert!(
        matches!(diverged, Err(DbError::SplitBrain { seq: 6, .. })),
        "{diverged:?}"
    );
    assert_eq!(
        all(&db, tenant, agent).await,
        rows(1, 7),
        "nothing of it landed"
    );
    db.close().await;
}

#[tokio::test]
async fn a_commit_that_fails_partway_leaves_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([3; 32]);
    let lease = writer(&db, tenant, agent).await;
    commit(&db, tenant, lease, &rows(1, 2)).await.unwrap();

    // The append succeeds, then the same transaction fails: all rolls back.
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    append(&mut tx, lease, &rows(3, 6)).await.unwrap();
    let failed = sqlx::query("SELECT 1 / 0").execute(tx.raw()).await;
    assert!(failed.is_err());
    drop(tx);
    // A crash before the commit: dropped, so rolled back too.
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    append(&mut tx, lease, &rows(3, 4)).await.unwrap();
    drop(tx);

    assert_eq!(all(&db, tenant, agent).await, rows(1, 2));
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert_eq!(
        head(&mut tx, agent).await.unwrap().seq,
        2,
        "the head didn't move"
    );
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn a_second_writer_is_refused_until_the_lease_is_given_back_or_lapses() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([4; 32]);
    let first = writer(&db, tenant, agent).await;

    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let second = acquire_writer(&mut tx, agent, Uuid::now_v7(), LEASE).await;
    assert!(
        matches!(second, Err(DbError::NotWriter { .. })),
        "{second:?}"
    );
    drop(tx);
    let impostor = Lease {
        writer_id: Uuid::now_v7(),
        ..first
    };
    let refused = commit(&db, tenant, impostor, &rows(1, 1)).await;
    assert!(
        matches!(refused, Err(DbError::NotWriter { .. })),
        "{refused:?}"
    );
    commit(&db, tenant, first, &rows(1, 1)).await.unwrap();

    // Given back: another writer takes it, and the first may not write.
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    release_writer(&mut tx, first).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let next = acquire_writer(&mut tx, agent, Uuid::now_v7(), Duration::ZERO)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let stale = commit(&db, tenant, first, &rows(2, 2)).await;
    assert!(matches!(stale, Err(DbError::NotWriter { .. })), "{stale:?}");

    // `next` took a lease that lapsed at once: a third writer takes it.
    let third = writer(&db, tenant, agent).await;
    assert_ne!(third.writer_id, next.writer_id);
    commit(&db, tenant, third, &rows(2, 2)).await.unwrap();
    db.close().await;
}

/// Append entries of task `task`'s own hash until the head reaches
/// `target`; how many of them it committed.
async fn race(pool: aura_db::PgPool, tenant: Tenant, lease: Lease, task: u8, target: u64) -> u64 {
    let mut won = 0_u64;
    loop {
        let mut tx = TenantTx::begin(&pool, tenant).await.unwrap();
        let now = head(&mut tx, lease.agent).await.unwrap();
        if now.seq >= target {
            return won;
        }
        let mine = RecordRow {
            seq: now.seq + 1,
            tx_hash: vec![task; 32],
            prev_hash: now.hash.clone(),
            kind: 3,
            body: vec![task],
        };
        match append(&mut tx, lease, &[mine]).await {
            Ok(_) => {
                tx.commit().await.unwrap();
                won += 1;
            }
            // It read a head another task moved: read it again.
            Err(
                DbError::OutOfOrder { .. }
                | DbError::ChainBroken { .. }
                | DbError::SplitBrain { .. },
            ) => {}
            Err(other) => panic!("{other:?}"),
        }
    }
}

/// Each task writes its own entry for the next seq: a loser that read a
/// stale head is refused (out of order, or split brain once the winner's
/// entry is there), never stored beside it.
#[tokio::test]
async fn concurrent_appends_serialize_with_no_gap_or_duplicate() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentKey([5; 32]);
    let lease = writer(&db, tenant, agent).await;
    let target = 40_u64;
    let tasks: Vec<_> = (0_u8..4)
        .map(|task| tokio::spawn(race(db.app.clone(), tenant, lease, task, target)))
        .collect();
    let mut total = 0;
    for task in tasks {
        total += task.await.unwrap();
    }
    assert_eq!(total, target, "each seq committed exactly once");
    let stored = all(&db, tenant, agent).await;
    let seqs: Vec<u64> = stored.iter().map(|r| r.seq).collect();
    assert_eq!(seqs, (1..=target).collect::<Vec<_>>());
    for pair in stored.windows(2) {
        assert_eq!(
            pair[1].prev_hash.as_ref(),
            Some(&pair[0].tx_hash),
            "a chain"
        );
    }
    db.close().await;
}

#[tokio::test]
async fn one_org_never_sees_or_moves_another_orgs_record() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let alice = ensure_personal_org(&db.app, "zos-alice").await.unwrap();
    let bob = ensure_personal_org(&db.app, "zos-bob").await.unwrap();
    let agent = AgentKey([6; 32]);
    let lease = writer(&db, alice, agent).await;
    commit(&db, alice, lease, &rows(1, 3)).await.unwrap();

    assert!(all(&db, bob, agent).await.is_empty(), "Bob sees none of it");
    let mut tx = TenantTx::begin(&db.app, bob).await.unwrap();
    assert_eq!(head(&mut tx, agent).await.unwrap().seq, 0);
    let raw: i64 = sqlx::query_scalar("SELECT count(*) FROM record_entries_p00")
        .fetch_one(tx.raw())
        .await
        .unwrap_or(0);
    let all_parts: i64 = sqlx::query_scalar("SELECT count(*) FROM record_entries")
        .fetch_one(tx.raw())
        .await
        .unwrap();
    assert_eq!(
        (raw, all_parts),
        (0, 0),
        "not even through a partition by name"
    );
    // Alice's lease is no lease in Bob's org.
    let refused = append(&mut tx, lease, &rows(4, 4)).await;
    assert!(
        matches!(refused, Err(DbError::NotWriter { .. })),
        "{refused:?}"
    );
    drop(tx);
    assert_eq!(all(&db, alice, agent).await, rows(1, 3));
    db.close().await;
}

#[tokio::test]
async fn heads_lists_each_agent_of_the_org_and_no_other_org() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let mine = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let theirs = ensure_personal_org(&db.app, "zos-b").await.unwrap();
    let (a, b, c) = (AgentKey([1; 32]), AgentKey([2; 32]), AgentKey([3; 32]));
    let lease = writer(&db, mine, a).await;
    commit(&db, mine, lease, &rows(1, 4)).await.unwrap();
    writer(&db, mine, b).await;
    let lease = writer(&db, theirs, c).await;
    commit(&db, theirs, lease, &rows(1, 2)).await.unwrap();

    let mut tx = TenantTx::begin(&db.app, mine).await.unwrap();
    let found = heads(&mut tx).await.unwrap();
    assert_eq!(
        found,
        [
            (
                a,
                aura_db::Head {
                    seq: 4,
                    hash: Some(hash(4))
                }
            ),
            (b, aura_db::Head { seq: 0, hash: None }),
        ],
        "both of mine, by id, and none of theirs"
    );
    drop(tx);
    db.close().await;
}
