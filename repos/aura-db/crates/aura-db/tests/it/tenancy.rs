//! Tenancy against a real Postgres: personal orgs, orgs kept apart, and
//! row-level security behind the app's own scoping.

use crate::support::TestDb;
use aura_db::{ensure_personal_org, find_personal_org, members, org, TenantTx, Uuid};

#[tokio::test]
async fn a_first_sign_in_makes_a_personal_org_and_the_next_finds_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let first = ensure_personal_org(&db.app, "zos-alice")
        .await
        .expect("first");
    let again = ensure_personal_org(&db.app, "zos-alice")
        .await
        .expect("again");
    assert_eq!(first, again);
    assert_eq!(first.org_id.get_version_num(), 7, "UUIDv7");

    let mut tx = TenantTx::begin(&db.app, first).await.expect("begin");
    let found = org(&mut tx).await.expect("org");
    assert!(found.personal);
    let who = members(&mut tx).await.expect("members");
    assert_eq!(who.len(), 1);
    assert_eq!(
        (who[0].user_id, who[0].role.as_str()),
        (first.user_id, "owner")
    );
    tx.commit().await.expect("commit");
    db.close().await;
}

#[tokio::test]
async fn concurrent_first_sign_ins_make_one_org() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tasks: Vec<_> = (0..6)
        .map(|_| {
            let pool = db.app.clone();
            tokio::spawn(async move { ensure_personal_org(&pool, "zos-bob").await })
        })
        .collect();
    let mut tenants = Vec::new();
    for task in tasks {
        tenants.push(task.await.expect("task").expect("sign in"));
    }
    assert!(
        tenants.windows(2).all(|pair| pair[0] == pair[1]),
        "{tenants:?}"
    );
    let orgs: i64 = sqlx::query_scalar("SELECT count(*) FROM orgs")
        .fetch_one(&db.admin)
        .await
        .expect("count");
    assert_eq!(orgs, 1, "the losers made no orphan org");
    db.close().await;
}

#[tokio::test]
async fn one_org_sees_none_of_another_orgs_rows() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let alice = ensure_personal_org(&db.app, "zos-alice")
        .await
        .expect("alice");
    let bob = ensure_personal_org(&db.app, "zos-bob").await.expect("bob");
    assert_ne!(alice.org_id, bob.org_id);

    let mut tx = TenantTx::begin(&db.app, bob).await.expect("begin");
    assert_eq!(org(&mut tx).await.expect("org").org_id, bob.org_id);
    // Even a query that forgets its filter sees only Bob's rows: RLS.
    let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT org_id FROM orgs")
        .fetch_all(tx.raw())
        .await
        .expect("orgs");
    assert_eq!(orgs, [bob.org_id]);
    let users: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM users")
        .fetch_all(tx.raw())
        .await
        .expect("users");
    assert_eq!(users, [bob.user_id], "not Alice's identity");
    let theirs: i64 = sqlx::query_scalar("SELECT count(*) FROM org_members WHERE org_id = $1")
        .bind(alice.org_id)
        .fetch_one(tx.raw())
        .await
        .expect("members");
    assert_eq!(theirs, 0, "not Alice's membership");
    // Nor can it write into Alice's org.
    let refused =
        sqlx::query("INSERT INTO org_members (org_id, user_id, role) VALUES ($1, $2, 'member')")
            .bind(alice.org_id)
            .bind(bob.user_id)
            .execute(tx.raw())
            .await;
    assert!(refused.is_err(), "the policy refuses another org's row");
    drop(tx);
    db.close().await;
}

#[tokio::test]
async fn without_a_tenant_nothing_is_visible_or_writable() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    ensure_personal_org(&db.app, "zos-carol")
        .await
        .expect("carol");
    for table in ["orgs", "users", "org_members"] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
            .fetch_one(&db.app)
            .await
            .expect("count");
        assert_eq!(n, 0, "{table} without a tenant");
    }
    let refused = sqlx::query("INSERT INTO orgs (org_id, name) VALUES ($1, 'x')")
        .bind(Uuid::now_v7())
        .execute(&db.app)
        .await;
    assert!(
        refused.is_err(),
        "an insert without a tenant fails the policy"
    );
    db.close().await;
}

#[tokio::test]
async fn the_app_role_does_not_skip_row_level_security() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let bypass: bool = sqlx::query_scalar(
        "SELECT rolsuper OR rolbypassrls FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&db.app)
    .await
    .expect("role");
    assert!(!bypass);
    db.close().await;
}

#[tokio::test]
async fn finding_a_personal_org_creates_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let none = find_personal_org(&db.app, "zos-carol").await.expect("find");
    assert_eq!(none, None);
    let users: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&db.admin)
        .await
        .expect("count");
    assert_eq!(users, 0, "a lookup made no user");

    let made = ensure_personal_org(&db.app, "zos-carol")
        .await
        .expect("sign in");
    let found = find_personal_org(&db.app, "zos-carol").await.expect("find");
    assert_eq!(found, Some(made));
    db.close().await;
}
