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

mod families;
mod files;
mod gate;
mod merge_queue;
mod registry;
mod stamps;
mod sync;
mod tree;
mod verify;

pub use families::{
    Families, FamilyGroup, FamilyTable, CHANNELS, GROUPS, MEMORIES, SETTINGS, WORKFLOWS,
};
pub use files::{
    FileGroup, FileTable, Files, DATA_DIR_GROUPS, HUB_FILES, INTEGRATIONS, MAX_FILE, OWED_REPORTS,
};
pub use gate::GateLearning;
pub use merge_queue::MergeQueues;
pub use registry::Registry;
pub(crate) use stamps::StampCache;
pub use stamps::Stamped;
pub use sync::DomainReport;
pub use tree::{Tree, TreeGroup, TreeRule, SESSIONS, TREE_GROUPS};
pub use verify::{DomainCheck, DomainFinding};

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

    /// Every local row's key and a stamp that changes whenever its body
    /// does, without the bodies; for a large store, whose passes then
    /// read only the rows whose stamp is new ([`Self::read`]). `None`, the
    /// default, lists with [`Self::rows`] every pass.
    fn stamps(&self) -> Option<Result<Vec<Stamped>, String>> {
        None
    }

    /// The body of the row [`Self::stamps`] listed under `table` and
    /// `key`; `None` when it is gone.
    ///
    /// # Errors
    /// Why it couldn't be read; by default, that the domain lists whole
    /// rows only.
    fn read(&self, table: Table, key: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let _ = (table, key);
        Err(format!("the {} store lists whole rows only", self.name()))
    }
}
