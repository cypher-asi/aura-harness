//! The subset of SQLx used by Aura, backed solely by the Postgres driver.
//! Keep the upstream types and functions, without resolving the optional
//! drivers and procedural macros of the multi-database facade.

pub use sqlx_core::{
    connection::Connection, error::Error, executor::Executor, migrate, query::query,
    query_as::query_as, query_scalar::query_scalar, raw_sql::raw_sql, transaction::Transaction,
};
pub use sqlx_postgres::{self as postgres, PgConnection, PgPool, Postgres};
