//! [`connect`] and [`check`]: a pool, and what the server says it is.

use crate::error::describe;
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
    let statement_ms = config.statement_timeout.as_millis();
    let pool = PgPoolOptions::new()
        .max_connections(config.max_connections)
        .min_connections(config.min_connections)
        .acquire_timeout(config.acquire_timeout)
        .idle_timeout(Some(config.idle_timeout))
        .after_connect(move |conn, _meta| {
            Box::pin(async move {
                conn.execute(format!("SET statement_timeout = {statement_ms}").as_str())
                    .await?;
                Ok(())
            })
        })
        .connect_lazy_with(options);
    tracing::info!(database = %target, "connected to the database");
    Ok(pool)
}

/// `SELECT version()` on `pool`, under `config`'s statement timeout.
///
/// # Errors
/// [`DbError::Timeout`] past the statement timeout; [`DbError::Query`]
/// when the query fails.
pub async fn check(pool: &PgPool, config: &DbConfig) -> Result<ServerInfo, DbError> {
    let target = config.url.redacted().to_string();
    let started = Instant::now();
    let query = sqlx::query_scalar::<_, String>("SELECT version()").fetch_one(pool);
    // A little past the server's own limit, so its error wins when both fire.
    let limit = config.statement_timeout + Duration::from_secs(1);
    let version = match tokio::time::timeout(limit, query).await {
        Ok(Ok(version)) => version,
        Ok(Err(err)) => {
            return Err(DbError::Query {
                what: "SELECT version()",
                target,
                why: describe(&err),
            })
        }
        Err(_) => {
            return Err(DbError::Timeout {
                what: "SELECT version()",
                target,
                after: limit,
            })
        }
    };
    Ok(ServerInfo {
        version,
        round_trip: started.elapsed(),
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
