//! [`connect`] and [`check`]: a pool, and what the server says it is.

use crate::error::describe;
use crate::queries;
use crate::{DbConfig, DbError, PgPool};
use sqlx::postgres::PgPoolOptions;
use sqlx::{Connection, Executor};
use std::time::{Duration, Instant};

/// What [`check`] learned of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerInfo {
    /// `SELECT version()`
    pub version: String,
    /// How long the query took, connection included
    pub round_trip: Duration,
    /// Whether the connected role skips row-level security (a superuser,
    /// or `BYPASSRLS`): tenancy then rests on the app's scoping alone
    pub bypasses_rls: bool,
}

/// A pool for `config`'s database, with its limits, once one connection
/// opened to prove it answers. Every connection gets the statement
/// timeout.
///
/// The proving connection is made directly: the pool itself retries a
/// refused connect until its acquire timeout, which would hide why.
///
/// # Errors
/// [`DbError::Timeout`] past [`DbConfig::connect_timeout`];
/// [`DbError::Connect`] when it can't be reached or refuses the sign-in.
pub async fn connect(config: &DbConfig) -> Result<PgPool, DbError> {
    let target = config.url.redacted().to_string();
    let options = config.url.options();
    let first = sqlx::PgConnection::connect_with(&options);
    match tokio::time::timeout(config.connect_timeout, first).await {
        Ok(Ok(conn)) => {
            // Only proof it answers; a close that fails changes nothing.
            let _ = conn.close().await;
        }
        Ok(Err(err)) => {
            return Err(DbError::Connect {
                target,
                why: describe(&err),
            })
        }
        Err(_) => {
            return Err(DbError::Timeout {
                what: "connecting",
                target,
                after: config.connect_timeout,
            })
        }
    }
    let pool = connect_lazy(config);
    tracing::info!(database = %target, "connected to the database");
    Ok(pool)
}

/// A pool for `config`'s database, with its limits, that opens no
/// connection until the first query: for a serverless function, whose
/// cold start then costs no database round trip and which still serves
/// what needs no database while it is down. Every connection gets the
/// statement timeout, and is checked before each use, so one left idle
/// while the function was frozen is replaced, not handed out broken.
///
/// A connection that can't be opened shows up as the first query's
/// error, within [`DbConfig::acquire_timeout`].
#[must_use]
pub fn connect_lazy(config: &DbConfig) -> PgPool {
    let statement_ms = config.statement_timeout.as_millis();
    PgPoolOptions::new()
        .max_connections(config.max_connections)
        .min_connections(config.min_connections)
        .acquire_timeout(config.acquire_timeout)
        .idle_timeout(Some(config.idle_timeout))
        .test_before_acquire(true)
        .after_connect(move |conn, _meta| {
            Box::pin(async move {
                conn.execute(format!("{}{statement_ms}", queries::STATEMENT_TIMEOUT).as_str())
                    .await?;
                Ok(())
            })
        })
        .connect_lazy_with(config.url.options())
}

/// The applied schema: run every migration in `migrations/` that `pool`'s
/// database doesn't have yet, in order, each in its own transaction.
/// Returns the latest version.
///
/// # Errors
/// [`DbError::Query`] when a migration fails; the ones before it stay.
pub async fn migrate(pool: &PgPool) -> Result<i64, DbError> {
    migrate_through(pool, i64::MAX).await
}

/// Apply the migrations up to and including `version`: for tests that
/// show a migration applies on top of rows written by the ones before it.
///
/// # Errors
/// As [`migrate`].
#[doc(hidden)]
pub async fn migrate_through(pool: &PgPool, version: i64) -> Result<i64, DbError> {
    use sqlx::migrate::{Migration, MigrationType, Migrator};
    use std::borrow::Cow;

    static ALL: &[Migration] = include!(concat!(env!("OUT_DIR"), "/migrations.rs"));
    let migrator = Migrator {
        migrations: Cow::Owned(
            ALL.iter()
                .filter(|m| m.version <= version)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    };
    migrator.run(pool).await.map_err(|err| DbError::Query {
        what: "migrate",
        target: "the database".to_string(),
        why: err.to_string(),
    })?;
    Ok(migrator.iter().map(|m| m.version).max().unwrap_or(0))
}

/// `SELECT version()` on `pool`, under `config`'s statement timeout.
///
/// # Errors
/// [`DbError::Timeout`] past the statement timeout; [`DbError::Query`]
/// when the query fails.
pub async fn check(pool: &PgPool, config: &DbConfig) -> Result<ServerInfo, DbError> {
    let target = config.url.redacted().to_string();
    let started = Instant::now();
    let query = sqlx::query_scalar::<_, String>(queries::VERSION).fetch_one(pool);
    // A little past the server's own limit, so its error wins when both fire.
    let limit = config.statement_timeout + Duration::from_secs(1);
    let version = match tokio::time::timeout(limit, query).await {
        Ok(Ok(version)) => version,
        Ok(Err(err)) => {
            return Err(DbError::Query {
                what: queries::VERSION,
                target,
                why: describe(&err),
            })
        }
        Err(_) => {
            return Err(DbError::Timeout {
                what: queries::VERSION,
                target,
                after: limit,
            })
        }
    };
    let round_trip = started.elapsed();
    let bypasses_rls = sqlx::query_scalar::<_, bool>(queries::BYPASSES_RLS)
        .fetch_optional(pool)
        .await
        .map_err(|err| DbError::Query {
            what: "read the role's attributes",
            target: config.url.redacted().to_string(),
            why: describe(&err),
        })?
        .unwrap_or(false);
    Ok(ServerInfo {
        version,
        round_trip,
        bypasses_rls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DatabaseUrl;

    /// A port nothing listens on: bound, then let go.
    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        drop(listener);
        port
    }

    #[tokio::test]
    async fn a_database_nobody_runs_fails_fast_with_no_password_shown() {
        let url = format!("postgres://aura:hunter2@127.0.0.1:{}/aura", closed_port());
        let mut config = DbConfig::new(DatabaseUrl::parse(&url).expect("url"));
        config.connect_timeout = Duration::from_secs(5);
        let err = connect(&config).await.expect_err("nothing listens");
        assert!(
            matches!(err, DbError::Connect { .. }),
            "refused, not timed out: {err:?}"
        );
        let text = err.to_string();
        assert!(text.contains("127.0.0.1"), "{text}");
        assert!(!text.contains("hunter2"), "{text}");
    }

    #[tokio::test]
    async fn a_server_that_never_answers_times_out() {
        // Accepts the TCP connection and then says nothing.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let held = tokio::spawn(async move {
            let mut kept = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                kept.push(socket);
            }
        });
        let url = format!("postgres://aura:hunter2@127.0.0.1:{port}/aura");
        let mut config = DbConfig::new(DatabaseUrl::parse(&url).expect("url"));
        config.connect_timeout = Duration::from_millis(300);
        let err = connect(&config).await.expect_err("silent server");
        assert!(matches!(err, DbError::Timeout { .. }), "{err:?}");
        held.abort();
    }
}
