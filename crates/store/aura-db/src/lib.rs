//! The canonical Postgres database: one `sqlx` pool built from
//! `DATABASE_URL`, with timeouts and pool limits from config
//! (`docs/postgres-migration.md`).
//!
//! - [`DbConfig`]: the URL and the pool's limits, read from the env.
//! - [`DatabaseUrl`]: the connection string, which never prints its user
//!   or password.
//! - [`connect`] and [`check`]: a pool, and the server's version.
//!
//! Layer: store
//!
//! # Invariants
//!
//! - The connection string's user and password appear in no log, error
//!   or `Debug` output: only [`DatabaseUrl::redacted`] is ever shown.
//! - Every boundary has a timeout: connecting
//!   ([`DbConfig::connect_timeout`]), taking a connection from the pool
//!   ([`DbConfig::acquire_timeout`]) and each statement
//!   ([`DbConfig::statement_timeout`], set on every connection).

mod config;
mod error;
mod pool;
mod url;

pub use config::{DbConfig, DATABASE_URL_ENV};
pub use error::DbError;
pub use pool::{check, connect, ServerInfo};
pub use url::DatabaseUrl;

/// Re-exported so callers name the pool without their own `sqlx`.
pub use sqlx::PgPool;
