//! Shadow sync: a background task copies the local store's records to
//! Postgres (`AURA_DB_MODE=shadow`, `docs/postgres-migration.md` section
//! 8, phase 2), and, in `AURA_DB_MODE=read`, the app's record scans come
//! back from that copy where it is known to be right (phase 3). The local
//! store stays the truth and the only thing written.
//!
//! - [`ShadowSync::sync_agent`] sends the entries Postgres doesn't have
//!   yet, in order, in batches, through `aura-db`'s record store, which
//!   keeps the invariants (one transaction per batch, no gap or
//!   duplicate, the hash chain, one writer through its lease).
//! - [`ShadowSync::verify_agent`] is the checker: it compares the two,
//!   entry by entry, down to the bytes. [`ShadowSync::verify_all`] runs
//!   it on every agent either side has, for `aura db verify`; neither
//!   writes anything.
//! - [`ShadowSync::run`] syncs on a timer until told to stop; with
//!   [`ShadowSync::with_checked`] it verifies each agent before trusting
//!   it, and keeps [`CheckedHeads`] for the reader.
//! - [`PgReads`] is the local store as a `ReadStore`, with scans below an
//!   agent's checked head read from Postgres, falling back to local on
//!   any error.
//! - [`Domain`]s (phase 5) are the stores besides the record: each pass
//!   of [`DOMAIN_EVERY`] sends their changed rows as keyed rows, and
//!   [`ShadowSync::verify_all`] compares them too.
//! - [`ShadowSync::primary`] (`AURA_DB_MODE=primary`, phase 4) keeps a
//!   [`SyncStatus`] each pass: which agents this device may write, whether
//!   Postgres answers and how much waits in the local buffer. The status
//!   is the local store's write gate; [`ShadowSync::primary_check`] is
//!   the verify the mode starts only after.
//!
//! # Invariants
//!
//! - Nothing here writes to the local store or slows its commits: local
//!   reads run on the blocking pool, and a failed sync only logs.
//! - Bodies are sealed before they leave (D4): a store without a cipher
//!   is refused. They are sealed with the local store's key for now, so
//!   only the device that sent them can read them back, which is all
//!   read mode does; the per-org data key replaces it before another
//!   device reads them.
//! - The sync is idempotent: entries already in Postgres are not sent
//!   again, and a retried batch is skipped there.
//! - A read returns what the local store would; see [`PgReads`].
//!
//! Layer: store

mod checked;
mod domains;
mod kind;
mod primary;
mod reads;
mod status;
mod sync;
mod verify;

pub use checked::CheckedHeads;
pub use domains::{
    APPROVALS_FILE, BlobSource, CloudState, Domain, DomainCheck, DomainFinding, DomainReport, Families, FamilyTable, GateLearning, HistoryAndRules, Limits, LocalBlob, LocalRow, MAX_CHUNK, MergeQueues, PROCESS_HISTORY_FILE, RULES_KEY, RecordRowOf, Registry, SETTINGS, Sessions, TRACE_RETENTION, Traces,
    integrations, CloudState, Domain, DomainCheck, DomainFinding, DomainReport, Families,
    FamilyTable, GateLearning, HistoryAndRules, Integrations, LocalRow, MergeQueues, Registry,
    APPROVALS_FILE, PROCESS_HISTORY_FILE, RULES_KEY, SETTINGS,
    Domain, DomainCheck, DomainFinding, DomainReport, Families, FamilyTable, GateLearning,
    HistoryAndRules, LocalRow, MergeQueues, OwedReports, Registry, APPROVALS_FILE,
    Channels, CloudState, Domain, DomainCheck, DomainFinding, DomainReport, Families, FamilyTable,
    GateLearning, HistoryAndRules, LocalRow, MergeQueues, Registry, APPROVALS_FILE,
    CloudState, Domain, DomainCheck, DomainFinding, DomainReport, Families, FamilyTable,
    GateLearning, HistoryAndRules, LocalRow, MergeQueues, Registry, Workflows, APPROVALS_FILE,
    PROCESS_HISTORY_FILE, RULES_KEY, SETTINGS,
    CloudState, Domain, DomainCheck, DomainFinding, DomainReport, Families, FamilyTable,
    FileCheckpointMeta, GateLearning, HistoryAndRules, LocalRow, MergeQueues, Registry,
    APPROVALS_FILE, PROCESS_HISTORY_FILE, RULES_KEY, SETTINGS,
};
pub use reads::{PgReads, PAUSE};
pub use status::{ReadOnly, SyncStatus, BUFFER_CAP};
pub use sync::{AgentReport, ShadowSync, DOMAIN_EVERY, PRIMARY_LEASE};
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

    /// A domain's local rows couldn't be read or sealed.
    #[error("the {domain} store: {why}")]
    Domain { domain: &'static str, why: String },

    /// A blocking local read was cancelled or panicked.
    #[error("a local read stopped: {0}")]
    Task(String),
}
