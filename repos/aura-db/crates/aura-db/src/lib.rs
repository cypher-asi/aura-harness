//! The canonical Postgres database: one `sqlx` pool built from
//! `DATABASE_URL`, with timeouts and pool limits from config
//! (`docs/postgres-migration.md`).
//!
//! - [`DbConfig`]: the URL and the pool's limits, read from the env.
//! - [`DatabaseUrl`]: the connection string, which never prints its user
//!   or password.
//! - [`connect`] and [`check`]: a pool, and the server's version;
//!   [`connect_lazy`]: a pool that opens nothing until used.
//! - [`migrate`]: the schema, from the versioned files in `migrations/`;
//!   [`migrate_serialized`]: the same, safe for many runners at once
//!   behind a transaction-mode pooler.
//! - [`Tenant`], [`TenantTx`] and [`ensure_personal_org`]: who each query
//!   runs for (`docs/postgres-migration.md`, section 2.5).
//! - [`append`], [`head`], [`scan`] and the writer lease: the kernel
//!   record, with its invariants (section 3.1).
//! - [`put_keyed`], [`keyed_rows`] and [`Table`]: the small stores of
//!   phase 5, each row a sealed body under its key, per writer.
//! - [`put_blob_chunk`], [`blob_chunk_ids`] and [`BlobChunk`]: their
//!   large values, content-addressed, in chunks (section 2.4).
//!
//! This is the Postgres layer; `aura-store-db` is the local RocksDB store.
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

mod blobs;
mod codes;
mod config;
mod error;
mod mode;
mod pool;
mod queries;
mod record;
mod rows;
mod schema;
mod signin;
mod tenant;
mod url;

pub use blobs::{
    blob_chunk_body, blob_chunk_ids, delete_blobs, put_blob_chunk, BlobChunk, BlobChunkId,
};
pub use codes::ASSIGNED;
pub use config::{DbConfig, DATABASE_URL_ENV};
pub use error::DbError;
pub use mode::{DbMode, DB_MODE_ENV};
pub use pool::{check, connect, connect_lazy, ServerInfo};
pub use record::{
    acquire_writer, append, head, heads, release_writer, scan, AgentKey, Head, Lease, RecordRow,
};
pub use rows::{delete_keyed, keyed_digests, keyed_rows, put_keyed, KeyedRow, Table};
pub use schema::{migrate, migrate_serialized, SchemaState, NO_CREATE_PRIVILEGE};
pub use signin::{ensure_personal_org, find_personal_org};
pub use tenant::{members, org, Member, Org, Tenant, TenantTx};
pub use url::DatabaseUrl;

/// Re-exported for tenant ids.
pub use uuid::Uuid;

/// Re-exported so callers name the pool without their own `sqlx`.
pub use sqlx::PgPool;
