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

mod blobs;
mod channels;
mod checkpoints;
mod cloud;
mod families;
mod gate;
mod history;
pub mod integrations;
mod merge_queue;
mod owed;
mod registry;
mod sessions;
mod sync;
mod traces;
mod verify;
mod workflows;

pub use blobs::{BlobSource, LocalBlob, MAX_CHUNK};
pub use channels::Channels;
pub use checkpoints::FileCheckpointMeta;
pub use cloud::CloudState;
pub use families::{Families, FamilyTable, SETTINGS};
pub use gate::GateLearning;
pub use history::{HistoryAndRules, APPROVALS_FILE, PROCESS_HISTORY_FILE, RULES_KEY};
pub use integrations::Integrations;
pub use merge_queue::MergeQueues;
pub use owed::OwedReports;
pub use registry::Registry;
pub use sessions::{Limits, Sessions};
pub use sync::DomainReport;
pub use traces::{RecordRowOf, Traces, RETENTION as TRACE_RETENTION};
pub use verify::{DomainCheck, DomainFinding};
pub use workflows::Workflows;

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
