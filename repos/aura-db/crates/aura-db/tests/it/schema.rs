//! `migrate_serialized` against a real Postgres: a fresh schema, many
//! runners at once, a role that can't create tables, and one that only
//! uses a schema its owner keeps up to date.

use crate::support::TestDb;
use aura_db::{migrate, migrate_serialized, DbError, SchemaState, NO_CREATE_PRIVILEGE};
use sqlx::Executor;

/// How many migrations `migrations/` holds.
async fn recorded(db: &TestDb) -> Vec<(i64, i64)> {
    sqlx::query_as("SELECT version, count(*) FROM _sqlx_migrations GROUP BY version ORDER BY 1")
        .fetch_all(&db.admin)
        .await
        .expect("read _sqlx_migrations")
}

#[tokio::test]
async fn a_fresh_schema_is_migrated_once_then_found_current() {
    let Some(db) = TestDb::open_empty().await else {
        return;
    };
    let first = migrate_serialized(&db.admin).await.expect("first");
    let SchemaState::Migrated { applied } = first else {
        panic!("expected a migration, got {first:?}");
    };
    assert!(applied > 0);
    let versions = recorded(&db).await;
    assert_eq!(versions.len(), applied);
    assert!(versions.iter().all(|(_, n)| *n == 1));

    let again = migrate_serialized(&db.admin).await.expect("again");
    assert_eq!(again, SchemaState::Current);
    // What `aura db migrate` reads is the same bookkeeping.
    migrate(&db.admin).await.expect("aura db migrate after it");
    db.close().await;
}

#[tokio::test]
async fn concurrent_runners_apply_each_migration_once() {
    let Some(db) = TestDb::open_empty().await else {
        return;
    };
    let pool = db.admin_pool(10).await;
    let runs: Vec<_> = (0..8)
        .map(|_| {
            let pool = pool.clone();
            tokio::spawn(async move { migrate_serialized(&pool).await })
        })
        .collect();
    let mut migrated = 0;
    for run in runs {
        match run.await.expect("join").expect("migrate") {
            SchemaState::Migrated { .. } => migrated += 1,
            SchemaState::Current => {}
            SchemaState::Unverified => panic!("the admin can read its migrations"),
        }
    }
    assert_eq!(migrated, 1, "one runner applies, the others find it done");
    assert!(recorded(&db).await.iter().all(|(_, n)| *n == 1));
    pool.close().await;
    db.close().await;
}

#[tokio::test]
async fn a_role_that_cant_create_tables_is_told_so_plainly() {
    let Some(db) = TestDb::open_empty().await else {
        return;
    };
    let err = migrate_serialized(&db.app).await.unwrap_err();
    let DbError::Query { what, .. } = &err else {
        panic!("expected a query error, got {err}");
    };
    assert_eq!(*what, NO_CREATE_PRIVILEGE);
    let tables: i64 =
        sqlx::query_scalar("SELECT count(*) FROM pg_tables WHERE schemaname = current_schema()")
            .fetch_one(&db.admin)
            .await
            .expect("count tables");
    assert_eq!(tables, 0, "nothing was applied");
    db.close().await;
}

#[tokio::test]
async fn a_schema_its_owner_migrated_needs_no_create_privilege() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let state = migrate_serialized(&db.app).await.expect("as the app role");
    assert_eq!(state, SchemaState::Current);

    let revoke = format!(
        "REVOKE SELECT ON {}._sqlx_migrations FROM {}",
        db.schema(),
        db.role()
    );
    db.admin.execute(revoke.as_str()).await.expect("revoke");
    let state = migrate_serialized(&db.app).await.expect("can't read");
    assert_eq!(state, SchemaState::Unverified);
    db.close().await;
}
