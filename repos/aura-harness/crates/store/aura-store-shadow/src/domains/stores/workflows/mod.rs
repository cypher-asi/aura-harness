//! [`Workflows`]: the workflows and their runs (#238), the three
//! `RocksDB` families `workflows`, `workflow_runs` and
//! `workflow_run_events`, the store section 7.1 copies fifth.
//!
//! # Rows
//!
//! Each family's rows go in the table of the same name, keyed as stored
//! and with the value opened, as stored (the key formats are
//! `aura_store_db::workflows`'): a workflow with its versions, schedule
//! and webhooks; each run's summary and its index row; each run's events.
//! A run that moves on changes its summary and adds events, so a pass
//! sends those and nothing else; a pruned run's rows, and a deleted
//! workflow's `w/` and `t/` rows, leave the copy with the next pass. Runs
//! of a deleted workflow stay, locally and in the copy.
//!
//! # Size
//!
//! A row's body is one write. Large values belong in `blobs` (section
//! 2.4), chunked at [`MAX_ROW_BYTES`], which isn't built yet. A run's
//! events hold summaries cut to `aura_core_workflows::SUMMARY_BYTES`, its
//! full output staying in the agent's record (`record_seqs`), so no row
//! comes near that; one over it fails the listing, naming its table and
//! key, instead of going out as a single large write. The pass lands
//! nothing and the next one tries again.
//!
//! # Failure modes
//!
//! A family that can't be read, or a value that doesn't open, fails the
//! listing, so the pass fails and nothing of the copy is deleted. The
//! families are read one after another without a snapshot (which a
//! secondary can't take): a run recorded between two reads shows as its
//! events ahead of its summary, each row still as stored, and the next
//! pass catches up. Nothing here writes or deletes a local row.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;
use crate::domains::{Opening, Store};

/// The workflows, with their versions and schedules.
pub const WORKFLOWS: Table = Table::new(10, "workflows");
/// The workflows' runs.
pub const WORKFLOW_RUNS: Table = Table::new(11, "workflow_runs");
/// The workflow runs' events, by run and seq.
pub const WORKFLOW_RUN_EVENTS: Table = Table::new(12, "workflow_run_events");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "workflows",
    tables: &[WORKFLOWS, WORKFLOW_RUNS, WORKFLOW_RUN_EVENTS],
    open,
};

/// Which family goes in which table.
pub const FAMILIES: &[(&str, Table)] = &[
    (cf::WORKFLOWS, WORKFLOWS),
    (cf::WORKFLOW_RUNS, WORKFLOW_RUNS),
    (cf::WORKFLOW_RUN_EVENTS, WORKFLOW_RUN_EVENTS),
];


/// The largest row body copied inline: one `blobs` chunk (section 2.4).
pub const MAX_ROW_BYTES: usize = 8 * 1024 * 1024;

/// The workflows and runs of one local store.
pub struct Workflows {
    store: Arc<RocksStore>,
}

impl Workflows {
    /// The workflows of `store`, a primary or a secondary alike.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self { store }
    }
}

impl Domain for Workflows {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for &(family, table) in FAMILIES {
            let values = self
                .store
                .family_values(family)
                .map_err(|e| format!("reading {family}: {e}"))?;
            for (key, plain) in values {
                check_size(table, &key, plain.len(), MAX_ROW_BYTES)?;
                rows.push(LocalRow { table, key, plain });
            }
        }
        Ok(rows)
    }
}

/// Refuse a body of `len` bytes over `limit`, naming its row.
///
/// # Errors
/// When `len` is over `limit`.
fn check_size(table: Table, key: &[u8], len: usize, limit: usize) -> Result<(), String> {
    if len <= limit {
        return Ok(());
    }
    Err(format!(
        "{}/{} is {len} bytes, over the {limit} copied inline; not copied until blobs",
        table.name(),
        String::from_utf8_lossy(key)
    ))
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Workflows::new(Arc::clone(at.store)))
}

#[cfg(test)]
mod tests;
