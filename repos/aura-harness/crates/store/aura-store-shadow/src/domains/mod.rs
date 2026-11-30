//! Domains: the stores besides the record that the sync copies to
//! Postgres (`docs/postgres-migration.md`, section 8, phase 5), as
//! keyed rows (`aura_db::put_keyed`).
//!
//! A [`Domain`] lists its local rows, each a plain body under its key in
//! one of its [`Table`]s. The sync seals each body, keys it by
//! [`SealCipher::digest`] of the plain body, and each pass sends the rows
//! whose digest Postgres doesn't have and deletes the ones gone locally,
//! one transaction per table; [`ShadowSync::verify_domains`] compares the
//! two, opening every row.
//!
//! # Invariants
//!
//! - Nothing here writes locally; a domain's listing only reads.
//! - Rows are this writer's (`ShadowSync::with_writer`): one data
//!   directory never touches another's copy.
//! - The copy is the import: a pass sends only what differs, so an
//!   interrupted one resumes and repeats nothing.
//! - A copy that is behind (rows not sent yet, changed or deleted since)
//!   verifies clean; only a row that isn't what its digest says does not.

// The shared code: one per line, sorted by name.
mod blobs;
mod sync;
mod verify;

pub use blobs::{BlobSource, LocalBlob, MAX_CHUNK};
pub use sync::DomainReport;
pub use verify::{DomainCheck, DomainFinding};

// The stores, one slot each, sorted by code (`aura_db::Table`). A store
// adds its `mod` and `pub use` lines under its own slot's comment and
// changes no other line, so stores landing in parallel merge cleanly;
// `lib.rs` re-exports all of it, so it needs no line there.

// 1-3: registry
mod registry;
pub use registry::Registry;

// 4-5: agent settings
mod families;
pub use families::{Families, FamilyTable, SETTINGS};

// 6: memories
mod memories;
pub use memories::Memories;

// 7-9: channels
mod channels;
pub use channels::Channels;

// 10-12: workflows
mod workflows;
pub use workflows::Workflows;

// 13-14: process history and approval rules
mod history;
pub use history::{HistoryAndRules, APPROVALS_FILE, PROCESS_HISTORY_FILE, RULES_KEY};

// 15: owed reports
mod owed;
pub use owed::OwedReports;

// 16-17: integrations
pub mod integrations;
pub use integrations::Integrations;

// 18-19: Gate's learning data
mod gate;
pub use gate::GateLearning;

// 20-21: sessions and chat notes
mod sessions;
pub use sessions::{Limits, Sessions};

// 22: file checkpoints
mod checkpoints;
pub use checkpoints::FileCheckpointMeta;

// 25-27: cloud state
mod cloud;
pub use cloud::CloudState;

// 40-41: merge queue
mod merge_queue;
pub use merge_queue::MergeQueues;

// 110-112: traces
mod traces;
pub use traces::{RecordRowOf, Traces, RETENTION as TRACE_RETENTION};

#[cfg(doc)]
use crate::ShadowSync;
use aura_db::Table;
#[cfg(doc)]
use aura_store_db::SealCipher;

/// One local row of a domain: its table, key and plain body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalRow {
    pub table: Table,
    pub key: Vec<u8>,
    pub plain: Vec<u8>,
}

/// A local store the sync copies to Postgres besides the record.
pub trait Domain: Send + Sync {
    /// Its name in verify's report and the logs: `registry`.
    fn name(&self) -> &'static str;

    /// The tables its rows go in.
    fn tables(&self) -> &'static [Table];

    /// Every local row, read from one consistent view. Blocking: the sync
    /// calls it on the blocking pool.
    ///
    /// # Errors
    /// Why the local store couldn't be read.
    fn rows(&self) -> Result<Vec<LocalRow>, String>;

    /// Where its rows keep their large values, if anywhere
    /// (`docs/postgres-migration.md`, section 2.4): their blobs are sent
    /// before the rows, pruned after them, and verified with them.
    fn blobs(&self) -> Option<&dyn BlobSource> {
        None
    }
}
