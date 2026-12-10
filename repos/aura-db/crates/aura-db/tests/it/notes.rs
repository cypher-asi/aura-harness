//! Notes against a real Postgres: libraries, commits and the feed,
//! conflicts and tombstones, the object sweep, and one user never
//! reaching another's notes.

use crate::support::TestDb;
use aura_db::{
    commit_notes, delete_note_objects, ensure_note_library, ensure_personal_org,
    mark_note_object_stored, note_bytes_used, note_changes, note_libraries, stored_note_objects,
    sweep_note_objects, touch_note_object, unstore_note_objects, NoteChange, NoteCommit, NotePage,
    Tenant, TenantTx, Uuid,
};
use sqlx::Executor as _;
use std::time::Duration;

fn hash(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn put(path: &str, base_version: i32, sha256: &str) -> NoteChange {
    NoteChange {
        path: path.into(),
        base_version,
        sha256: Some(sha256.into()),
    }
}

fn delete(path: &str, base_version: i32) -> NoteChange {
    NoteChange {
        path: path.into(),
        base_version,
        sha256: None,
    }
}

fn committed(path: &str, version: i32, seq: i64) -> NoteCommit {
    NoteCommit::Committed {
        path: path.into(),
        version,
        seq,
    }
}

/// Keep the object `sha256` of `size` bytes as stored, as aura-api does.
async fn store(db: &TestDb, tenant: Tenant, sha256: &str, size: i64) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert!(!touch_note_object(&mut tx, sha256, size).await.unwrap());
    mark_note_object_stored(&mut tx, sha256).await.unwrap();
    tx.commit().await.unwrap();
}

async fn library(db: &TestDb, tenant: Tenant, name: &str) -> Uuid {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let (library, _) = ensure_note_library(&mut tx, name).await.unwrap();
    tx.commit().await.unwrap();
    library.library_id
}

async fn commit(
    db: &TestDb,
    tenant: Tenant,
    library: Uuid,
    changes: &[NoteChange],
) -> Option<Vec<NoteCommit>> {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let results = commit_notes(&mut tx, library, changes).await.unwrap();
    tx.commit().await.unwrap();
    results
}

async fn page(db: &TestDb, tenant: Tenant, library: Uuid, since: i64, limit: i64) -> NotePage {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    note_changes(&mut tx, library, since, limit)
        .await
        .unwrap()
        .unwrap()
}

/// Alice with a library holding `a.md` (version 1, seq 1, 5 bytes).
async fn alice_with_a_note(db: &TestDb) -> (Tenant, Uuid) {
    let alice = ensure_personal_org(&db.app, "zid-alice").await.unwrap();
    let id = library(db, alice, "Notes").await;
    store(db, alice, &hash(1), 5).await;
    let results = commit(db, alice, id, &[put("a.md", 0, &hash(1))]).await;
    assert_eq!(results.unwrap(), [committed("a.md", 1, 1)]);
    (alice, id)
}

#[tokio::test]
async fn a_library_is_found_by_name_and_made_once() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let alice = ensure_personal_org(&db.app, "zid-alice").await.unwrap();
    let id = library(&db, alice, "Notes").await;
    let mut tx = TenantTx::begin(&db.app, alice).await.unwrap();
    let (again, made) = ensure_note_library(&mut tx, "Notes").await.unwrap();
    assert_eq!((again.library_id, made), (id, false));
    let (other, made) = ensure_note_library(&mut tx, "Work").await.unwrap();
    assert!(made && other.library_id != id);
    let names: Vec<String> = note_libraries(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["Notes", "Work"]);
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn commits_land_in_the_feed_in_order_and_page() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, id) = alice_with_a_note(&db).await;
    store(&db, alice, &hash(2), 7).await;
    let batch = [put("b.md", 0, &hash(2)), put("a.md", 1, &hash(2))];
    let results = commit(&db, alice, id, &batch).await;
    assert_eq!(
        results.unwrap(),
        [committed("b.md", 1, 2), committed("a.md", 2, 3)]
    );

    let first = page(&db, alice, id, 0, 1).await;
    assert_eq!((first.files[0].path.as_str(), first.more), ("b.md", true));
    let rest = page(&db, alice, id, 2, 10).await;
    assert!(!rest.more);
    let a = &rest.files[0];
    assert_eq!((a.version, a.seq, a.size), (2, 3, 7));
    assert_eq!(a.sha256.as_deref(), Some(hash(2).as_str()));
    let mut tx = TenantTx::begin(&db.app, alice).await.unwrap();
    assert_eq!(note_bytes_used(&mut tx).await.unwrap(), 12);
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn a_batch_is_decided_change_by_change() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, id) = alice_with_a_note(&db).await;
    let batch = [
        put("a.md", 0, &hash(1)),
        put("c.md", 0, &hash(9)),
        delete("never.md", 0),
        delete("a.md", 1),
        put("a.md", 2, &hash(1)),
    ];
    let results = commit(&db, alice, id, &batch).await.unwrap();
    let NoteCommit::Conflict { current, .. } = &results[0] else {
        panic!("{results:?}");
    };
    assert_eq!(current.as_ref().map(|f| f.version), Some(1));
    assert_eq!(
        results[1],
        NoteCommit::MissingObject {
            path: "c.md".into()
        }
    );
    assert_eq!(results[2], committed("never.md", 0, 0), "nothing to delete");
    assert_eq!(results[3], committed("a.md", 2, 2));
    assert_eq!(
        results[4],
        committed("a.md", 3, 3),
        "builds on the one before"
    );
    let after = page(&db, alice, id, 1, 10).await;
    assert_eq!(after.files.len(), 1, "one row per path");
    assert_eq!(after.files[0].version, 3);
    db.close().await;
}

#[tokio::test]
async fn a_deletion_stays_as_a_tombstone() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, id) = alice_with_a_note(&db).await;
    let results = commit(&db, alice, id, &[delete("a.md", 1)]).await;
    assert_eq!(results.unwrap(), [committed("a.md", 2, 2)]);
    let tomb = &page(&db, alice, id, 1, 10).await.files[0];
    assert_eq!(
        (tomb.sha256.as_deref(), tomb.size, tomb.version),
        (None, 0, 2)
    );
    let mut tx = TenantTx::begin(&db.app, alice).await.unwrap();
    let gone = note_changes(&mut tx, Uuid::now_v7(), 0, 10).await.unwrap();
    assert!(gone.is_none(), "an unknown library");
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn the_sweep_takes_only_unused_untouched_unlocked_objects() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, id) = alice_with_a_note(&db).await;
    store(&db, alice, &hash(2), 1).await;
    store(&db, alice, &hash(3), 1).await;
    // A commit in flight holds hash(2): the sweep passes it over.
    let mut in_flight = TenantTx::begin(&db.app, alice).await.unwrap();
    let flying = [put("new.md", 0, &hash(2))];
    commit_notes(&mut in_flight, id, &flying).await.unwrap();

    let mut tx = TenantTx::begin(&db.app, alice).await.unwrap();
    let recent = sweep_note_objects(&mut tx, Duration::from_secs(3600), 10);
    assert!(recent.await.unwrap().is_empty(), "touched within the grace");
    let swept = sweep_note_objects(&mut tx, Duration::ZERO, 10)
        .await
        .unwrap();
    assert_eq!(swept, [hash(3)]);
    delete_note_objects(&mut tx, &swept).await.unwrap();
    tx.commit().await.unwrap();
    in_flight.commit().await.unwrap();

    let mut tx = TenantTx::begin(&db.app, alice).await.unwrap();
    let asked = [hash(1), hash(2), hash(3)];
    let held = stored_note_objects(&mut tx, &asked).await.unwrap();
    let held: Vec<String> = held.into_iter().map(|(h, _)| h).collect();
    assert_eq!(held, [hash(1), hash(2)]);
    unstore_note_objects(&mut tx, &[hash(2)]).await.unwrap();
    let held = stored_note_objects(&mut tx, &asked).await.unwrap();
    assert_eq!(held.len(), 1, "an unstored object reads as missing");
    drop(tx);
    db.close().await;
}

/// What `tenant` sees and may do of Alice's `library` holding `hash(1)`:
/// nothing.
async fn sees_nothing(db: &TestDb, tenant: Tenant, library: Uuid) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert!(note_libraries(&mut tx).await.unwrap().is_empty());
    assert!(note_changes(&mut tx, library, 0, 10)
        .await
        .unwrap()
        .is_none());
    let deleting = [delete("a.md", 1)];
    let deleted = commit_notes(&mut tx, library, &deleting).await.unwrap();
    assert!(deleted.is_none());
    assert!(stored_note_objects(&mut tx, &[hash(1)])
        .await
        .unwrap()
        .is_empty());
    assert_eq!(note_bytes_used(&mut tx).await.unwrap(), 0);
    let swept = sweep_note_objects(&mut tx, Duration::ZERO, 10);
    assert!(swept.await.unwrap().is_empty());
    let rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM note_libraries) + (SELECT count(*) FROM note_files) \
         + (SELECT count(*) FROM note_objects)",
    )
    .fetch_one(tx.raw())
    .await
    .unwrap();
    assert_eq!(rows, 0, "no row shows through, even unfiltered");
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn another_user_reaches_none_of_a_users_notes_even_in_their_org() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, id) = alice_with_a_note(&db).await;
    let bob = ensure_personal_org(&db.app, "zid-bob").await.unwrap();
    let forged = Tenant {
        org_id: alice.org_id,
        user_id: bob.user_id,
    };
    sees_nothing(&db, bob, id).await;
    sees_nothing(&db, forged, id).await;
    let kept = page(&db, alice, id, 0, 10).await;
    assert_eq!(kept.files[0].version, 1, "Alice's note is untouched");
    db.close().await;
}

#[tokio::test]
async fn without_a_tenant_no_note_shows_or_is_written() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (alice, _) = alice_with_a_note(&db).await;
    let mut app = db.app.acquire().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM note_files")
        .fetch_one(&mut *app)
        .await
        .unwrap();
    assert_eq!(count, 0, "no tenant, no rows");
    let forged = format!(
        "INSERT INTO note_objects (org_id, user_id, sha256, size) VALUES ('{}', '{}', '{}', 1)",
        alice.org_id,
        alice.user_id,
        hash(7)
    );
    let refused = app.execute(forged.as_str()).await;
    assert!(refused.is_err(), "the policy refuses it");
    drop(app);
    db.close().await;
}
