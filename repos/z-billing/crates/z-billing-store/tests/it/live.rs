//! The live-Postgres check of the store itself; the schema-per-test setup
//! is `z_billing_store::testing::TestDb`.

use z_billing_store::testing::TestDb;
use z_billing_store::PgStore;

/// `PgStore::connect_with` sets the statement timeout, and migrating twice
/// is a no-op.
#[tokio::test]
async fn connect_sets_the_statement_timeout_and_migrate_is_idempotent() {
    let Some(db) = TestDb::create().await.unwrap() else {
        return;
    };
    let store = PgStore::connect_with(db.options()).await.expect("connect");
    store.migrate().await.expect("second migrate");
    let timeout: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(store.pool())
        .await
        .expect("SHOW statement_timeout");
    assert_eq!(timeout, z_billing_store::postgres::STATEMENT_TIMEOUT);
    store.pool().close().await;
    db.drop_schema().await.unwrap();
}
