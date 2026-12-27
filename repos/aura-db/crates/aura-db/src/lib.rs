//! The canonical Postgres database: one `sqlx` pool built from
//! `DATABASE_URL`, with timeouts and pool limits from config
//! (`docs/postgres-migration.md`).
//!
//! - [`DbConfig`]: the URL and the pool's limits, read from the env.
//! - [`DatabaseUrl`]: the connection string, which never prints its user
//!   or password.
//! - [`connect`] and [`check`]: a pool, and the server's version;
//!   [`connect_lazy`]: a pool that opens nothing until used.
//! - [`migrate`]: the schema, from the versioned files in `migrations/`.
//! - [`Tenant`], [`TenantTx`] and [`ensure_personal_org`]: who each query
//!   runs for (`docs/postgres-migration.md`, section 2.5).
//! - [`append`], [`head`], [`scan`] and the writer lease: the kernel
//!   record, with its invariants (section 3.1).
//! - [`put_keyed`], [`keyed_rows`] and [`Table`]: the small stores of
//!   phase 5, each row a sealed body under its key, per writer.
//! - [`put_blob_chunk`], [`blob_chunk_ids`] and [`BlobChunk`]: their
//!   large values, content-addressed, in chunks (section 2.4).
//! - [`note_libraries`], [`commit_notes`] and the note objects: each
//!   user's synced Notes, which aura-api serves.
//! - [`reserve_launch`], [`lease_launch`], [`swap_launch`] and the rest of
//!   `launches`: the cloud VM launch record (`vm_launches`).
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

mod agent_slots;
mod agents;
pub use agents::{
    account_vm, agent_bindings, attach_recovery, read_recovery, release_vm, reserve_member,
    reserve_vm, vm_grants, vm_slots, AgentBinding, VmSlot,
};
mod blobs;
mod codes;
mod launches;
pub use launches::{
    find_launch, launch, launch_generations, lease_launch, lease_launch_if_idle, open_launches,
    release_launch_lease, reserve_launch, stale_launches, swap_launch, LaunchRow, LaunchSwap,
    NewLaunch, Reservation,
};
mod config;
mod error;
mod fleet;
mod mode;
mod notes;
mod pool;
mod queries;
mod record;
mod rows;
mod runner_slots;
mod signin;
mod tenant;
mod url;

pub use agent_slots::{agent_slots, AgentSlot};
pub use blobs::{
    blob_chunk_body, blob_chunk_ids, delete_blobs, put_blob_chunk, BlobChunk, BlobChunkId,
};
pub use codes::ASSIGNED;
pub use config::{DbConfig, DATABASE_URL_ENV};
pub use error::DbError;
pub use fleet::{fleet_pin, fleet_selection, FleetChannel, FleetSelection};
pub use mode::{DbMode, DB_MODE_ENV};
pub use notes::{
    commit_notes, decide_commit, delete_note_objects, ensure_note_library, mark_note_object_stored,
    note_bytes_used, note_changes, note_libraries, stored_note_objects, sweep_note_objects,
    touch_note_object, unstore_note_objects, Decision, NoteChange, NoteCommit, NoteFile,
    NoteLibrary, NotePage,
};
pub use pool::{check, connect, connect_lazy, migrate, migrate_through, ServerInfo};
pub use record::{
    acquire_writer, append, head, heads, release_writer, scan, AgentKey, Head, Lease, RecordRow,
};
pub use rows::{delete_keyed, keyed_digests, keyed_rows, lock_keyed, put_keyed, KeyedRow, Table};
pub use runner_slots::{runner_slots, AutomaticRunner, RunnerSlot};
pub use signin::{ensure_personal_org, find_personal_org};
pub use tenant::{members, org, Member, Org, Tenant, TenantTx};
pub use url::DatabaseUrl;

/// Re-exported for tenant ids.
pub use uuid::Uuid;

/// Re-exported so callers name the pool without their own `sqlx`.
pub use sqlx::PgPool;
