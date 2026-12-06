//! A live Postgres for one test: a fresh schema, migrated, dropped after.
//!
//! Test support for this crate's tests and the service's, compiled in and
//! hidden from the docs (no test-only feature). It reads
//! `Z_BILLING_TEST_DATABASE_URL`, else `AURA_DB_TEST_URL`, and never
//! `DATABASE_URL`, which may name a real database.

use std::sync::Arc;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;

use crate::error::{Result, StoreError};
use crate::{PgStore, Store};

/// The variables that name a test database, in order.
pub const URL_VARS: [&str; 2] = ["Z_BILLING_TEST_DATABASE_URL", "AURA_DB_TEST_URL"];

/// Connections per test: enough to contend, few enough that every test of
/// a suite fits the server's `max_connections` at once.
const POOL_SIZE: u32 = 4;

/// The test database URL, when one is set.
#[must_use]
pub fn live_url() -> Option<String> {
    URL_VARS
        .into_iter()
        .find_map(|var| std::env::var(var).ok().filter(|v| !v.trim().is_empty()))
}

/// A migrated schema of its own on the test database.
pub struct TestDb {
    admin: PgPool,
    options: PgConnectOptions,
    schema: String,
    store: PgStore,
}

impl TestDb {
    /// A fresh schema, or `None` (and a `skipped` line) without a test
    /// database URL.
    ///
    /// # Errors
    ///
    /// When the URL doesn't parse, the database can't be reached, or the
    /// schema can't be made or migrated.
    pub async fn create() -> Result<Option<Self>> {
        let Some(url) = live_url() else {
            eprintln!("skipped: set Z_BILLING_TEST_DATABASE_URL to run it against a Postgres");
            return Ok(None);
        };
        let options: PgConnectOptions = url.parse().map_err(StoreError::db("test_db"))?;
        let admin = pool(options.clone()).await?;
        let schema = format!("zb_test_{}", uuid::Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE SCHEMA {schema}"))
            .execute(&admin)
            .await
            .map_err(StoreError::db("test_db"))?;
        let options = options.options([("search_path", schema.as_str())]);
        let store = PgStore::new(pool(options.clone()).await?);
        store.migrate().await?;
        Ok(Some(Self {
            admin,
            options,
            schema,
            store,
        }))
    }

    /// The options of a connection to this test's schema.
    #[must_use]
    pub fn options(&self) -> PgConnectOptions {
        self.options.clone()
    }

    /// The store on this test's schema.
    #[must_use]
    pub fn store(&self) -> Arc<dyn Store> {
        Arc::new(self.store.clone())
    }

    /// The `PgStore` on this test's schema.
    #[must_use]
    pub fn pg_store(&self) -> &PgStore {
        &self.store
    }

    /// Close the pools and drop the schema.
    ///
    /// # Errors
    ///
    /// When the schema can't be dropped.
    pub async fn drop_schema(self) -> Result<()> {
        self.store.pool().close().await;
        sqlx::query(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .execute(&self.admin)
            .await
            .map_err(StoreError::db("test_db"))?;
        self.admin.close().await;
        Ok(())
    }
}

async fn pool(options: PgConnectOptions) -> Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(POOL_SIZE)
        .acquire_timeout(Duration::from_secs(60))
        .connect_with(options)
        .await
        .map_err(StoreError::db("test_db"))
}
