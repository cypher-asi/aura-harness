//! A normal runtime role may use but not issue or recycle runner capacity.
use crate::support::TestDb;
use aura_db::{ensure_personal_org, runner_slots, PgPool, RunnerSlot, Tenant, TenantTx};

async fn claim(db: &PgPool, tenant: Tenant, grant: &RunnerSlot, id: i64) -> bool {
    let mut tx = TenantTx::begin(db, tenant).await.unwrap();
    let won = grant
        .bind(&mut tx, id, &format!("acme/repo{id}"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    won
}

async fn check_release(tx: &mut TenantTx, sha: &str) {
    assert_eq!(
        aura_db::fleet_pin(tx, Some(7)).await.unwrap().as_deref(),
        Some(sha)
    );
    assert!(aura_db::fleet_pin(tx, Some(8)).await.unwrap().is_none());
    assert!(aura_db::fleet_pin(tx, None).await.unwrap().is_none());
}

#[tokio::test]
async fn grants_are_scoped_and_only_one_racing_repository_can_win() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "two").await.unwrap();
    let sha = "a".repeat(64);
    let mut admin = TenantTx::begin(&db.admin, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_seed ON runner_grants FOR INSERT WITH CHECK (true)")
        .execute(admin.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO runner_grants
        (nonce,org_id,user_id,github_id,owner_login,target,release_sha,snapshot,enabled)
        VALUES ('abcdef00',$1,$2,7,'acme','main',$3,'clean',true)",
    )
    .bind(tenant.org_id)
    .bind(tenant.user_id)
    .bind(&sha)
    .execute(admin.raw())
    .await
    .unwrap();
    sqlx::query("DROP POLICY fixture_seed ON runner_grants")
        .execute(admin.raw())
        .await
        .unwrap();
    admin.commit().await.unwrap();

    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    check_release(&mut tx, &sha).await;
    let grant = runner_slots(&mut tx, 7, &sha).await.unwrap().pop().unwrap();
    assert!(runner_slots(&mut tx, 8, &sha).await.unwrap().is_empty());
    assert!(runner_slots(&mut tx, 7, &"b".repeat(64))
        .await
        .unwrap()
        .is_empty());
    assert!(!grant.bind(&mut tx, 1, "elsewhere/repo").await.unwrap());
    tx.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert!(runner_slots(&mut tx, 7, &sha).await.unwrap().is_empty());
    assert!(!grant.bind(&mut tx, 1, "acme/repo").await.unwrap());
    tx.commit().await.unwrap();
    let (a, b) = tokio::join!(
        claim(&db.app, tenant, &grant, 1),
        claim(&db.app, tenant, &grant, 2)
    );
    assert_ne!(a, b);
    assert!(!claim(&db.app, tenant, &grant, 3).await);
    verify_immutable(&db, tenant).await;
    db.close().await;
}

async fn verify_immutable(db: &TestDb, tenant: Tenant) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    for statement in [
        "UPDATE runner_grants SET enabled=false",
        "UPDATE runner_bindings SET repo_id=5",
        "DELETE FROM runner_bindings",
    ] {
        let result = sqlx::query(statement).execute(tx.raw()).await.unwrap();
        assert_eq!(result.rows_affected(), 0);
    }
    let grant = runner_slots(&mut tx, 7, &"a".repeat(64))
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert!(grant.repository.is_some());
}

#[tokio::test]
async fn automatic_assignments_are_scoped_immutable_and_revocable() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "one").await.unwrap();
    let other = ensure_personal_org(&db.app, "two").await.unwrap();
    let candidate = RunnerSlot::automatic(
        tenant,
        7,
        "abcdef00".into(),
        "acme".into(),
        "main".into(),
        "a".repeat(64),
        "clean".into(),
    );
    let mut second = candidate.clone();
    second.nonce = "abcdef01".into();
    let (a, b) = tokio::join!(
        claim(&db.app, tenant, &candidate, 1),
        claim(&db.app, tenant, &second, 1)
    );
    assert_ne!(a, b);
    let mut tx = TenantTx::begin(&db.app, other).await.unwrap();
    assert!(RunnerSlot::assignments(&mut tx, 7)
        .await
        .unwrap()
        .is_empty());
    assert!(!candidate.bind(&mut tx, 2, "acme/repo2").await.unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM automatic_runners")
            .fetch_one(tx.raw())
            .await
            .unwrap(),
        0
    );
    tx.commit().await.unwrap();
    verify_revocation(&db, tenant).await;
    assert!(!claim(&db.app, tenant, &second, 1).await);
    db.close().await;
}

async fn verify_revocation(db: &TestDb, tenant: Tenant) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert!(RunnerSlot::assignments(&mut tx, 7).await.unwrap()[0].eligible);
    assert!(!RunnerSlot::assignments(&mut tx, 8).await.unwrap()[0].eligible);
    for sql in [
        "UPDATE automatic_runners SET enabled=false",
        "DELETE FROM automatic_runners",
    ] {
        assert_eq!(
            sqlx::query(sql)
                .execute(tx.raw())
                .await
                .unwrap()
                .rows_affected(),
            0
        );
    }
    tx.commit().await.unwrap();
    let mut admin = TenantTx::begin(&db.admin, tenant).await.unwrap();
    sqlx::query("CREATE POLICY fixture_revoke ON automatic_runners FOR UPDATE USING (true)")
        .execute(admin.raw())
        .await
        .unwrap();
    sqlx::query("UPDATE automatic_runners SET enabled=false")
        .execute(admin.raw())
        .await
        .unwrap();
    sqlx::query("DROP POLICY fixture_revoke ON automatic_runners")
        .execute(admin.raw())
        .await
        .unwrap();
    admin.commit().await.unwrap();
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert!(!RunnerSlot::assignments(&mut tx, 7).await.unwrap()[0].eligible);
    tx.commit().await.unwrap();
}
