//! [`Schema`] against a live Postgres: aura-api applies aura-db's
//! migrations itself, once, and a sign-in runs on what it made.
//!
//! Only with `AURA_DB_TEST_URL` set (a role that may create schemas);
//! otherwise each test returns early. Each runs in a fresh schema of its
//! own, dropped at the end, as the database's owner, like Neon's
//! `neondb_owner`: row-level security is forced on the tables, so it
//! applies to the owner too.

use aura_api::accounts::{Accounts, PgAccounts, RlsPolicy};
use aura_api::auth::ZosUserId;
use aura_api::schema::Schema;
use aura_db::{DatabaseUrl, DbConfig, PgPool, Uuid};
use sqlx::Executor;
use std::sync::Arc;

/// A fresh schema in the test database, and the config of a connection
/// whose `search_path` is it.
pub(crate) struct Scratch {
    root: PgPool,
    name: String,
    pub(crate) config: DbConfig,
}

impl Scratch {
    pub(crate) async fn open() -> Option<Self> {
        let Some(raw) = std::env::var("AURA_DB_TEST_URL")
            .ok()
            .filter(|v| !v.trim().is_empty())
        else {
            eprintln!("skipped: set AURA_DB_TEST_URL to run it against a Postgres");
            return None;
        };
        let root = aura_db::connect(&DbConfig::new(DatabaseUrl::parse(&raw).unwrap()))
            .await
            .unwrap();
        let name = format!("t_api_{}", Uuid::now_v7().simple());
        root.execute(format!("CREATE SCHEMA {name}").as_str())
            .await
            .unwrap();
        let separator = if raw.contains('?') { '&' } else { '?' };
        let scoped = format!("{raw}{separator}options=-c%20search_path%3D{name}");
        let config = DbConfig::new(DatabaseUrl::parse(&scoped).unwrap());
        Some(Self { root, name, config })
    }

    async fn tables(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM information_schema.tables WHERE table_schema = $1")
            .bind(&self.name)
            .fetch_one(&self.root)
            .await
            .unwrap()
    }

    async fn applied(&self) -> i64 {
        let query = format!("SELECT count(*) FROM {}._sqlx_migrations", self.name);
        sqlx::query_scalar(&query)
            .fetch_one(&self.root)
            .await
            .unwrap()
    }

    pub(crate) async fn close(self) {
        let drop = format!("DROP SCHEMA {} CASCADE", self.name);
        self.root.execute(drop.as_str()).await.unwrap();
        self.root.close().await;
    }
}

fn user() -> ZosUserId {
    ZosUserId::new(Uuid::now_v7().to_string()).unwrap()
}

#[tokio::test]
async fn an_empty_database_gets_the_schema_and_a_sign_in_runs_on_it() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    assert_eq!(scratch.tables().await, 0);
    let schema = Arc::new(Schema::new(scratch.config.clone()));
    let pool = aura_db::connect_lazy(&scratch.config);
    let accounts = PgAccounts::new(
        pool.clone(),
        scratch.config.clone(),
        schema,
        RlsPolicy::Warn,
    );
    assert!(accounts.bypasses_rls().await.unwrap().is_some());

    accounts.check_sign_in().await.unwrap();
    assert!(scratch.tables().await > 0);
    let user = user();
    assert_eq!(accounts.find(&user).await.unwrap(), None);
    let tenant = accounts.sign_in(&user).await.unwrap();
    assert_eq!(accounts.find(&user).await.unwrap(), Some(tenant));

    pool.close().await;
    scratch.close().await;
}

#[tokio::test]
async fn instances_starting_together_apply_each_migration_once() {
    let Some(scratch) = Scratch::open().await else {
        return;
    };
    let first = Schema::new(scratch.config.clone());
    let second = Schema::new(scratch.config.clone());
    let (a, b) = tokio::join!(first.ensure(), second.ensure());
    a.unwrap();
    b.unwrap();
    let applied = scratch.applied().await;
    assert!(applied > 0);

    // A later cold start finds them all applied and changes nothing.
    Schema::new(scratch.config.clone()).ensure().await.unwrap();
    assert_eq!(scratch.applied().await, applied);
    scratch.close().await;
}
