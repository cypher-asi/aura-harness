//! Errors from the database layer. None carries the connection string's
//! user or password: at most its redacted form.

use std::time::Duration;

/// A database call that did not produce a result.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// `DATABASE_URL` is not set.
    #[error(
        "DATABASE_URL is not set: add it to ~/.aura/.env (chmod 600) or this repo's .env \
         (see .env.example, \"Database (Postgres)\")"
    )]
    NotConfigured,

    /// A pool setting could not be read; names the variable, not its value.
    #[error("{var} {why}")]
    Config { var: &'static str, why: String },

    /// `DATABASE_URL` is not a Postgres connection string.
    #[error("DATABASE_URL is not a valid Postgres connection string: {why}")]
    BadUrl { why: String },

    /// The database did not answer in time.
    #[error("{what} on {target} timed out after {}s", after.as_secs_f32())]
    Timeout {
        what: &'static str,
        target: String,
        after: Duration,
    },

    /// The database could not be reached or refused the connection.
    #[error("could not connect to {target}: {why}")]
    Connect { target: String, why: String },

    /// A statement failed.
    #[error("{what} on {target} failed: {why}")]
    Query {
        what: &'static str,
        target: String,
        why: String,
    },
}

/// What a `sqlx` error says, without anything it might quote from the
/// connection string. `sqlx` errors never include the password, but a
/// configuration error can echo the URL it couldn't parse, so those are
/// reduced to their kind.
pub(crate) fn describe(err: &sqlx::Error) -> String {
    match err {
        sqlx::Error::Configuration(_) => "invalid connection settings".to_string(),
        sqlx::Error::Tls(e) => format!("TLS failed: {e}"),
        sqlx::Error::Io(e) => format!("network error: {e}"),
        sqlx::Error::PoolTimedOut => "no connection was free in time".to_string(),
        sqlx::Error::Database(e) => match e.code() {
            Some(code) => format!("{} (SQLSTATE {code})", e.message()),
            None => e.message().to_string(),
        },
        other => other.to_string(),
    }
}
