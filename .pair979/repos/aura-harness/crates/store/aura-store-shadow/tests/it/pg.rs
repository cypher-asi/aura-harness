//! A copy of aura-db's live-test helper (tests/it/support.rs there).
//! A throwaway database for the live tests: a fresh schema, migrated, and
//! an ordinary role to query it as, since a superuser (the local dev
//! Postgres user) would skip row-level security.
//!
//! Only when a test database is named; [`TestDb::open`] returns `None`
//! otherwise, and the test returns early. Setup (a schema, a role,
//! migrations) runs as `AURA_DB_TEST_ADMIN_URL` when set (the merge
//! queue's superuser), else as `AURA_DB_TEST_URL` / `DATABASE_URL`,
//! whose user must then be able to create roles (the local dev Postgres).

use aura_db::{DatabaseUrl, DbConfig, PgPool};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::Executor as _;
use std::str::FromStr;

pub struct TestDb {
    /// As the admin (migrations, setup), in the schema
    pub admin: PgPool,
    /// As the ordinary role, in the schema: what the app is
    pub app: PgPool,
    /// How to connect as the ordinary role, in the schema
    pub app_options: PgConnectOptions,
    schema: String,
    role: String,
    root: PgPool,
}

fn first_set(vars: &[&str]) -> Option<String> {
    vars.iter()
        .find_map(|var| std::env::var(var).ok().filter(|v| !v.trim().is_empty()))
}

fn live_url() -> Option<String> {
    first_set(&["AURA_DB_TEST_URL", "DATABASE_URL"])
}

/// Who sets the database up: the admin URL when given, else the test URL.
fn admin_url() -> Option<String> {
    live_url()?;
    first_set(&["AURA_DB_TEST_ADMIN_URL"]).or_else(live_url)
}

impl TestDb {
    /// A fresh schema and role, or `None` when no test database is named.
    pub async fn open() -> Option<Self> {
        let Some(raw) = admin_url() else {
            eprintln!("skipped: set AURA_DB_TEST_URL to run it against a Postgres");
            return None;
        };
        // Parsed by aura-db first, so a bad URL fails with no secret shown.
        DatabaseUrl::parse(&raw).expect("a Postgres URL");
        let base = PgConnectOptions::from_str(&raw).expect("options");
        let root = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(base.clone())
            .await
            .expect("connect as admin");
        let id = aura_db::Uuid::now_v7().simple().to_string();
        let (schema, role) = (format!("t_{id}"), format!("t_{id}_app"));
        let setup = format!(
            "CREATE SCHEMA {schema}; \
             CREATE ROLE {role} LOGIN PASSWORD 'test' NOSUPERUSER NOBYPASSRLS; \
             GRANT USAGE ON SCHEMA {schema} TO {role}"
        );
        root.execute(setup.as_str())
            .await
            .expect("create schema and role");
        let in_schema =
            |options: PgConnectOptions| options.options([("search_path", schema.as_str())]);
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(in_schema(base.clone()))
            .await
            .expect("admin in schema");
        aura_db::migrate(&admin).await.expect("migrate");
        let grant = format!(
            "GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA {schema} TO {role}; \
             GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA {schema} TO {role}"
        );
        admin.execute(grant.as_str()).await.expect("grant");
        let app_options = in_schema(base.username(&role).password("test"));
        let app = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(app_options.clone())
            .await
            .expect("connect as the app role");
        Some(Self {
            admin,
            app,
            app_options,
            schema,
            role,
            root,
        })
    }

    /// The config `aura_db::connect` would get for the app role.
    #[allow(dead_code)]
    pub fn url(&self) -> Option<DbConfig> {
        live_url()
            .and_then(|raw| DatabaseUrl::parse(&raw).ok())
            .map(DbConfig::new)
    }

    /// Drop the schema and the role.
    pub async fn close(self) {
        self.app.close().await;
        self.admin.close().await;
        let drop = format!(
            "DROP SCHEMA {} CASCADE; DROP ROLE {}",
            self.schema, self.role
        );
        let _ = self.root.execute(drop.as_str()).await;
        self.root.close().await;
    }
}
