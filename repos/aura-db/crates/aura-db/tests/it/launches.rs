//! The launch record (`vm_launches`, migration 0012): reservation with its
//! `account_vms` row, idempotency, one open launch per member, the lease
//! compare-and-swap, stale launches, tenancy, and the migration over
//! existing rows. Live: needs `AURA_DB_TEST_URL`.

use crate::support::TestDb;
use aura_db::{
    ensure_personal_org, find_launch, launch, launch_generations, lease_launch,
    lease_launch_if_idle, open_launches, release_launch_lease, release_vm, reserve_launch,
    reserve_vm, stale_launches, swap_launch, vm_slots, LaunchRow, LaunchSwap, NewLaunch, PgPool,
    Reservation, Tenant, TenantTx, Uuid,
};

fn new_launch(key: &str, member: char, ordinal: i16) -> NewLaunch {
    let suffix = if ordinal == 0 {
        String::new()
    } else {
        format!("-{ordinal}")
    };
    NewLaunch {
        id: Uuid::now_v7(),
        idempotency_key: key.into(),
        member: member.to_string().repeat(64),
        install: "desktop".into(),
        ordinal,
        // Names are unique across tenants, so each test launch has its own.
        machine: format!("aura-vm-{}{suffix}", Uuid::now_v7().simple()),
        generation: format!("{}{}", "0".repeat(32), Uuid::now_v7().simple()),
        node_token_hash: "9".repeat(64),
        phase: "reserve".into(),
        state: "running".into(),
        body: r#"{"release":{"build":"b"}}"#.into(),
        lease_until_ms: None,
    }
}

async fn reserve(pool: &PgPool, tenant: Tenant, new: &NewLaunch) -> Reservation {
    let mut tx = TenantTx::begin(pool, tenant).await.unwrap();
    let reservation = reserve_launch(&mut tx, new).await.unwrap();
    tx.commit().await.unwrap();
    reservation
}

fn created(reservation: Reservation) -> LaunchRow {
    match reservation {
        Reservation::Created(row) => row,
        other => panic!("expected a new launch, got {other:?}"),
    }
}

/// `row` is found by its key alone and by its member alone.
async fn found_by_key_and_member(pool: &PgPool, tenant: Tenant, row: &LaunchRow) {
    let mut tx = TenantTx::begin(pool, tenant).await.unwrap();
    let other = "f".repeat(64);
    let by_key = find_launch(&mut tx, &row.idempotency_key, &other)
        .await
        .unwrap();
    let by_member = find_launch(&mut tx, "key-9", &row.member).await.unwrap();
    assert_eq!(
        (by_key.as_ref(), by_member.as_ref()),
        (Some(row), Some(row))
    );
    assert_eq!(find_launch(&mut tx, "key-9", &other).await.unwrap(), None);
}

#[tokio::test]
async fn a_launch_is_written_with_its_reservation_and_found_again() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let first = new_launch("key-1", 'a', 0);
    let row = created(reserve(&db.app, one, &first).await);
    assert_eq!(
        (row.phase.as_str(), row.state.as_str()),
        ("reserve", "running")
    );
    assert_eq!(row.body, first.body);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    let slots = vm_slots(&mut tx).await.unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].generation, first.generation);
    assert_eq!(
        slots[0].binding,
        Some((first.member.clone(), "desktop".into()))
    );
    drop(tx);
    // The same key, or another key for the same member, finds this launch.
    let again = new_launch("key-1", 'b', 1);
    assert_eq!(
        reserve(&db.app, one, &again).await,
        Reservation::Existing(row.clone())
    );
    let same_member = new_launch("key-2", 'a', 1);
    assert_eq!(
        reserve(&db.app, one, &same_member).await,
        Reservation::Existing(row.clone())
    );
    found_by_key_and_member(&db.app, one, &row).await;
    // Another member: slot 0 is taken; slot 1 needs no grant, and nor
    // does an ordinal past 63 (migration 0013).
    let other = new_launch("key-3", 'c', 0);
    assert_eq!(reserve(&db.app, one, &other).await, Reservation::SlotTaken);
    created(reserve(&db.app, one, &new_launch("key-3", 'c', 1)).await);
    created(reserve(&db.app, one, &new_launch("key-4", 'd', 64)).await);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert_eq!(vm_slots(&mut tx).await.unwrap().len(), 3);
    assert_eq!(open_launches(&mut tx).await.unwrap().len(), 3);
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn other_tenants_see_and_change_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "other").await.unwrap();
    let row = created(reserve(&db.app, one, &new_launch("key", 'a', 0)).await);
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert_eq!(launch(&mut tx, row.id).await.unwrap(), None);
    assert!(open_launches(&mut tx).await.unwrap().is_empty());
    assert!(launch_generations(&mut tx).await.unwrap().is_empty());
    assert_eq!(
        lease_launch(&mut tx, row.id, "x", 0, 30_000).await.unwrap(),
        None
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM vm_launches")
        .fetch_one(tx.raw())
        .await
        .unwrap();
    assert_eq!(count, 0, "RLS hides other tenants' launches");
    // The same key in another tenant is its own launch.
    drop(tx);
    created(reserve(&db.app, other, &new_launch("key", 'a', 0)).await);
    db.close().await;
}

fn swap<'a>(row: &'a LaunchRow, owner: &'a str, now_ms: i64, phase: &'a str) -> LaunchSwap<'a> {
    LaunchSwap {
        id: row.id,
        expected_phase: &row.phase,
        owner,
        now_ms,
        phase,
        state: "running",
        instance: Some("instance-1"),
        body: "{}",
    }
}

#[tokio::test]
async fn only_the_lease_holder_records_a_phase_and_only_once() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let row = created(reserve(&db.app, one, &new_launch("key", 'a', 0)).await);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    let held = lease_launch(&mut tx, row.id, "a", 1_000, 31_000)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(held.lease_owner.as_deref(), Some("a"));
    // Another request is turned away while the lease holds.
    let busy = lease_launch(&mut tx, row.id, "b", 2_000, 32_000)
        .await
        .unwrap();
    assert!(busy.is_none());
    assert!(!swap_launch(&mut tx, &swap(&held, "b", 2_000, "create"))
        .await
        .unwrap());
    let mut stale_phase = swap(&held, "a", 2_000, "create");
    stale_phase.expected_phase = "boot";
    assert!(!swap_launch(&mut tx, &stale_phase).await.unwrap());
    assert!(swap_launch(&mut tx, &swap(&held, "a", 2_000, "create"))
        .await
        .unwrap());
    // The same swap again finds the phase moved on.
    assert!(!swap_launch(&mut tx, &swap(&held, "a", 2_000, "create"))
        .await
        .unwrap());
    let now = launch(&mut tx, row.id).await.unwrap().unwrap();
    assert_eq!(
        (now.phase.as_str(), now.instance.as_deref()),
        ("create", Some("instance-1"))
    );
    // A holder whose lease ran out writes nothing; the next request takes it.
    assert!(!swap_launch(&mut tx, &swap(&now, "a", 40_000, "boot"))
        .await
        .unwrap());
    let taken = lease_launch(&mut tx, row.id, "b", 40_000, 70_000)
        .await
        .unwrap()
        .unwrap();
    let mut keep = swap(&taken, "b", 41_000, "boot");
    keep.instance = Some("instance-2");
    assert!(!swap_launch(&mut tx, &keep).await.unwrap(), "cannot rebind");
    keep.instance = None;
    assert!(swap_launch(&mut tx, &keep).await.unwrap());
    let now = launch(&mut tx, row.id).await.unwrap().unwrap();
    assert_eq!(now.instance.as_deref(), Some("instance-1"), "never cleared");
    assert!(!release_launch_lease(&mut tx, row.id, "a").await.unwrap());
    assert!(release_launch_lease(&mut tx, row.id, "b").await.unwrap());
    tx.commit().await.unwrap();
    db.close().await;
}

/// A fresh reservation looked abandoned to one connection. A second
/// connection resumes it, commits a phase and releases its lease before
/// the sweep can write. The stale selection must be rechecked on update.
#[tokio::test]
async fn a_sweep_cannot_take_a_launch_resumed_on_another_connection() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "one").await.unwrap();
    let row = created(reserve(&db.app, tenant, &new_launch("key", 'a', 0)).await);
    let mut sweep = TenantTx::begin(&db.app, tenant).await.unwrap();
    let selected = stale_launches(&mut sweep, 5_000).await.unwrap();
    assert_eq!(selected, std::slice::from_ref(&row));
    let mut resume = TenantTx::begin(&db.app, tenant).await.unwrap();
    let held = lease_launch(&mut resume, row.id, "resume", 8_000, 68_000)
        .await
        .unwrap()
        .unwrap();
    assert!(
        swap_launch(&mut resume, &swap(&held, "resume", 8_001, "boot"))
            .await
            .unwrap()
    );
    assert!(release_launch_lease(&mut resume, row.id, "resume")
        .await
        .unwrap());

    let (attempt, committed) = tokio::join!(
        lease_launch_if_idle(&mut sweep, row.id, "sweep", 9_000, 69_000, Some(5_000)),
        resume.commit(),
    );
    committed.unwrap();
    assert!(
        attempt.unwrap().is_none(),
        "new activity invalidates the sweep"
    );
    let current = launch(&mut sweep, row.id).await.unwrap().unwrap();
    assert_eq!(current.phase, "boot");
    assert_eq!(
        (current.lease_owner, current.lease_until_ms),
        (None, Some(68_000))
    );
    assert!(
        lease_launch_if_idle(&mut sweep, row.id, "sweep", 700_000, 760_000, Some(100_000))
            .await
            .unwrap()
            .is_some(),
        "eventual idle cleanup still works"
    );
    sweep.commit().await.unwrap();
    db.close().await;
}

#[tokio::test]
async fn a_failed_launch_frees_its_member_and_only_mid_way_launches_are_stale() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let first = new_launch("key-1", 'a', 0);
    let row = created(reserve(&db.app, one, &first).await);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert_eq!(stale_launches(&mut tx, 0).await.unwrap(), vec![row.clone()]);
    let held = lease_launch(&mut tx, row.id, "a", 0, 30_000)
        .await
        .unwrap()
        .unwrap();
    assert!(stale_launches(&mut tx, 10_000).await.unwrap().is_empty());
    assert_eq!(stale_launches(&mut tx, 40_000).await.unwrap().len(), 1);
    let mut failed = swap(&held, "a", 1_000, "cleanup");
    failed.state = "failed";
    assert!(swap_launch(&mut tx, &failed).await.unwrap());
    release_vm(&mut tx, &first.generation).await.unwrap();
    tx.commit().await.unwrap();
    // The member may launch again; the failed launch stays readable.
    let second = created(reserve(&db.app, one, &new_launch("key-2", 'a', 0)).await);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert_eq!(open_launches(&mut tx).await.unwrap(), vec![second.clone()]);
    assert_eq!(
        launch(&mut tx, row.id).await.unwrap().unwrap().state,
        "failed"
    );
    let ready = lease_launch(&mut tx, second.id, "a", 0, 30_000)
        .await
        .unwrap()
        .unwrap();
    let mut done = swap(&ready, "a", 1_000, "probe");
    done.state = "ready";
    assert!(swap_launch(&mut tx, &done).await.unwrap());
    assert!(stale_launches(&mut tx, i64::MAX).await.unwrap().is_empty());
    tx.commit().await.unwrap();
    db.close().await;
}

/// A launch is written dated by its reserve time and held by no one: it
/// is not stale before then, and any request may lease it.
#[tokio::test]
async fn a_new_launch_is_dated_so_it_is_not_stale_at_once() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let mut dated = new_launch("key", 'a', 0);
    dated.lease_until_ms = Some(5_000);
    let row = created(reserve(&db.app, one, &dated).await);
    assert_eq!((row.lease_owner, row.lease_until_ms), (None, Some(5_000)));
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert!(stale_launches(&mut tx, 5_000).await.unwrap().is_empty());
    assert_eq!(stale_launches(&mut tx, 5_001).await.unwrap().len(), 1);
    let held = lease_launch(&mut tx, row.id, "x", 1_000, 31_000)
        .await
        .unwrap();
    assert!(held.is_some(), "no one holds it");
    tx.commit().await.unwrap();
    db.close().await;
}

#[tokio::test]
async fn concurrent_reserves_of_one_slot_make_one_launch() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let (a, b) = (new_launch("key-a", 'a', 0), new_launch("key-b", 'b', 0));
    let (left, right) = tokio::join!(reserve(&db.app, one, &a), reserve(&db.app, one, &b));
    let made = [&left, &right]
        .iter()
        .filter(|r| matches!(r, Reservation::Created(_)))
        .count();
    assert_eq!(made, 1, "{left:?} {right:?}");
    assert!([&left, &right].contains(&&Reservation::SlotTaken));
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert_eq!(vm_slots(&mut tx).await.unwrap().len(), 1);
    assert_eq!(open_launches(&mut tx).await.unwrap().len(), 1);
    drop(tx);
    db.close().await;
}

/// EXP294's case: a sleeping VM reserved before 0012 has an `account_vms`
/// row and no launch. The migration leaves it as it was, it stays a
/// legacy row, and it keeps its slot.
#[tokio::test]
async fn migration_0012_keeps_existing_reservations_as_legacy_rows() {
    let Some(db) = TestDb::open_through(11).await else {
        return;
    };
    let one = ensure_personal_org(&db.app, "one").await.unwrap();
    let legacy_generation = "e".repeat(64);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert!(reserve_vm(
        &mut tx,
        &format!("aura-vm-{}", Uuid::now_v7().simple()),
        &legacy_generation
    )
    .await
    .unwrap());
    let before = vm_slots(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    db.migrate_rest().await;
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    let after = vm_slots(&mut tx).await.unwrap();
    assert_eq!(format!("{before:?}"), format!("{after:?}"));
    assert!(launch_generations(&mut tx).await.unwrap().is_empty());
    drop(tx);
    assert_eq!(
        reserve(&db.app, one, &new_launch("key", 'a', 0)).await,
        Reservation::SlotTaken,
        "the legacy row keeps slot 0"
    );
    let row = created(reserve(&db.app, one, &new_launch("key", 'a', 1)).await);
    let mut tx = TenantTx::begin(&db.app, one).await.unwrap();
    assert_eq!(
        launch_generations(&mut tx).await.unwrap(),
        vec![row.generation]
    );
    let slots = vm_slots(&mut tx).await.unwrap();
    assert_eq!(slots[0].generation, legacy_generation, "untouched");
    drop(tx);
    db.close().await;
}
