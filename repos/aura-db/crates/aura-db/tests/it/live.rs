//! Against a real Postgres, only when one is named: `AURA_DB_TEST_URL`,
//! else `DATABASE_URL`. Without either it does nothing, so CI and the
//! merge queue, which set neither, skip it.
//!
//! ```sh
//! docker compose -f scripts/dev-postgres/compose.yaml up -d
//! AURA_DB_TEST_URL=postgres://aura:aura@127.0.0.1:5432/aura cargo test -p aura-db
//! ```

use aura_db::{check, connect, DatabaseUrl, DbConfig};

fn live_url() -> Option<String> {
    ["AURA_DB_TEST_URL", "DATABASE_URL"]
        .into_iter()
        .find_map(|var| std::env::var(var).ok().filter(|v| !v.trim().is_empty()))
}

#[tokio::test]
async fn connects_and_reads_the_server_version() {
    let Some(raw) = live_url() else {
        eprintln!("skipped: set AURA_DB_TEST_URL to run it against a Postgres");
        return;
    };
    let config = DbConfig::new(DatabaseUrl::parse(&raw).expect("a Postgres URL"));
    let pool = connect(&config).await.expect("connect");
    let info = check(&pool, &config).await.expect("SELECT version()");
    assert!(info.version.starts_with("PostgreSQL"), "{}", info.version);

    // The statement timeout is set on the pool's connections.
    let timeout: String = sqlx::query_scalar("SHOW statement_timeout")
        .fetch_one(&pool)
        .await
        .expect("SHOW statement_timeout");
    assert_eq!(timeout, "30s");
    pool.close().await;
}
