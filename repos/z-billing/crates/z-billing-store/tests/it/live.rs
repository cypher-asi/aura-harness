//! A live Postgres for one test: a fresh schema, migrated, dropped after.

use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use z_billing_store::{PgStore, Store};

/// The variables that name a test database, in order. Never
/// `DATABASE_URL`: it may point at production.
const URL_VARS: [&str; 2] = ["Z_BILLING_TEST_DATABASE_URL", "AURA_DB_TEST_URL"];

/// Connections per test: enough to contend, few enough that every test of
/// the suite fits the server's `max_connections` at once.
const POOL_SIZE: u32 = 4;

pub fn live_url() -> Option<String> {
    URL_VARS
        .into_iter()
        .find_map(|var| std::env::var(var).ok().filter(|v| !v.trim().is_empty()))
}

/// A migrated schema of its own on the test database.
pub struct TestDb {
    admin: PgPool,
    schema: String,
    store: PgStore,
}

impl TestDb {
    /// `None` (and a `skipped` line) without a test database URL.
    pub async fn create() -> Option<Self> {
        let Some(url) = live_url() else {
            eprintln!("skipped: set Z_BILLING_TEST_DATABASE_URL to run it against a Postgres");
            return None;
        };
        let options: PgConnectOptions = url.parse().expect("a Postgres URL");
        let admin = pool(options.clone()).await;
        let schema = format!("zb_test_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&admin)
            .await
            .expect("CREATE SCHEMA");
        let scoped = options.options([("search_path", schema.as_str())]);
        let store = PgStore::new(pool(scoped).await);
        store.migrate().await.expect("migrate");
        Some(Self {
            admin,
            schema,
            store,
        })
    }

    /// The options of a connection to this test's schema.
    pub fn options(&self) -> PgConnectOptions {
        let url = live_url().expect("a test database URL");
        let options: PgConnectOptions = url.parse().expect("a Postgres URL");
        options.options([("search_path", self.schema.as_str())])
    }

    pub fn store(&self) -> Arc<dyn Store> {
        Arc::new(self.store.clone())
    }

    pub fn pg_store(&self) -> &PgStore {
        &self.store
    }

    pub async fn drop_schema(self) {
        self.store.pool().close().await;
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.admin)
            .await
            .expect("DROP SCHEMA");
        self.admin.close().await;
    }
}

async fn pool(options: PgConnectOptions) -> PgPool {
    PgPoolOptions::new()
        .max_connections(POOL_SIZE)
        .acquire_timeout(Duration::from_secs(60))
        .connect_with(options)
        .await
        .expect("connect to the test database")
}

/// `PgStore::connect_with` sets the statement timeout, and migrating twice
/// is a no-op.
#[tokio::test]
async fn connect_sets_the_statement_timeout_and_migrate_is_idempotent() {
    let Some(db) = TestDb::create().await else {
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
    db.pg_store().pool().close().await;
    db.drop_schema().await;
}
