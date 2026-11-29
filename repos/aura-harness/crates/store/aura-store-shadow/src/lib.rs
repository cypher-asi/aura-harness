//! Shadow sync: the local store stays the truth and the only thing read,
//! and a background task copies its records to Postgres
//! (`AURA_DB_MODE=shadow`, `docs/postgres-migration.md` section 8,
//! phase 2).
//!
//! - [`ShadowSync::sync_agent`] sends the entries Postgres doesn't have
//!   yet, in order, in batches, through `aura-db`'s record store, which
//!   keeps the invariants (one transaction per batch, no gap or
//!   duplicate, the hash chain, one writer through its lease).
//! - [`ShadowSync::verify_agent`] is the checker: it compares the two,
//!   entry by entry, down to the bytes. [`ShadowSync::verify_all`] runs
//!   it on every agent either side has, for `aura db verify`; neither
//!   writes anything.
//! - [`ShadowSync::run`] does both on a timer until told to stop.
//!
//! # Invariants
//!
//! - Nothing here writes to the local store or slows its commits: local
//!   reads run on the blocking pool, and a failed sync only logs.
//! - Bodies are sealed before they leave (D4): a store without a cipher
//!   is refused. They are sealed with the local store's key for now; the
//!   per-org data key replaces it before anything reads them back.
//! - The sync is idempotent: entries already in Postgres are not sent
//!   again, and a retried batch is skipped there.
//!
//! Layer: store

mod kind;
mod sync;
mod verify;

pub use sync::{AgentReport, ShadowSync};
pub use verify::{Finding, Verification, VerifyReport};

use aura_core_types::AgentId;
use aura_db::DbError;
use aura_store_record::StoreError;

/// Why a shadow sync of an agent stopped.
#[derive(Debug, thiserror::Error)]
pub enum ShadowError {
    /// The local store has no cipher, so bodies would leave unsealed.
    #[error("the local store is not sealed; shadow sync sends only sealed bodies")]
    NotSealed,

    /// The local store couldn't be read.
    #[error("reading the local store: {0}")]
    Local(#[from] StoreError),

    /// Postgres refused or failed.
    #[error(transparent)]
    Db(#[from] DbError),

    /// The two disagree about an entry that both have: the sync stops for
    /// that agent rather than guess which is right.
    #[error("agent {agent}: Postgres and the local store disagree at entry {seq}")]
    Diverged { agent: AgentId, seq: u64 },

    /// Postgres has more of the agent's record than the local store.
    #[error("agent {agent}: Postgres is at entry {remote}, ahead of the local store at {local}")]
    Ahead {
        agent: AgentId,
        local: u64,
        remote: u64,
    },

    /// An entry couldn't be encoded or sealed.
    #[error("agent {agent}: entry {seq} could not be encoded: {why}")]
    Encode {
        agent: AgentId,
        seq: u64,
        why: String,
    },

    /// A blocking local read was cancelled or panicked.
    #[error("a local read stopped: {0}")]
    Task(String),
}
