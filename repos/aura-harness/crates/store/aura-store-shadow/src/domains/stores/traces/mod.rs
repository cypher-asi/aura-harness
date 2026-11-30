//! [`Traces`]: the run traces (`trace_runs`, `trace_steps`,
//! `trace_index`), each family's rows as stored, with two changes made
//! on the way (D6):
//!
//! - **Retention**: a run that started more than [`RETENTION`] ago isn't
//!   listed, so the pass deletes it from the copy. The local store keeps
//!   it; nothing here writes locally.
//! - **Dedupe**: a record row equal to what its record entry derives to
//!   is listed as a reference to that entry (see `dedupe`).
//!
//! The index is copied too, so the copy holds every local row without
//! the agent-layer code that wrote it.

mod dedupe;
mod keys;
mod retention;


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(Traces::new(Arc::clone(at.store), at.record_row))
}

#[cfg(test)]
mod tests;

use crate::domains::RecordRowOf;
pub use retention::RETENTION;

use crate::domains::{Domain, LocalRow};
use aura_core_types::AgentId;
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use dedupe::{Dedupe, Pass};
use keys::{index_key, run_key, step_key};
use retention::{cutoff_ms, RunStarts};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use crate::domains::{Opening, Store};

/// Each trace run's metadata and scorecard, keyed `meta/{run}` and
/// `summary/{run}`.
pub const TRACE_RUNS: Table = Table::new(110, "trace_runs");
/// Each trace run's steps, rewards and record rows, keyed
/// `{run}/{kind}/{n}`.
pub const TRACE_STEPS: Table = Table::new(111, "trace_steps");
/// The runs of each owner, keyed `{owner}/{run}`, empty bodies.
pub const TRACE_INDEX: Table = Table::new(112, "trace_index");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "traces",
    tables: &[TRACE_RUNS, TRACE_STEPS, TRACE_INDEX],
    open,
};

/// A family's rows: each key and its opened value.
type FamilyRows = Vec<(Vec<u8>, Vec<u8>)>;

/// The run traces of one local store, as one domain.
pub struct Traces {
    store: Arc<RocksStore>,
    retention: Duration,
    clock: fn() -> SystemTime,
    dedupe: Dedupe,
}

impl Traces {
    /// The traces of `store`, kept for [`RETENTION`], with record rows
    /// deduped by `record_row`.
    #[must_use]
    pub fn new(store: Arc<RocksStore>, record_row: RecordRowOf) -> Self {
        Self {
            store,
            retention: RETENTION,
            clock: SystemTime::now,
            dedupe: Dedupe::new(record_row),
        }
    }

    /// Keep runs in the copy for `retention` instead.
    #[must_use]
    pub const fn with_retention(mut self, retention: Duration) -> Self {
        self.retention = retention;
        self
    }

    /// Tell the time with `clock`: for tests.
    #[must_use]
    pub fn with_clock(mut self, clock: fn() -> SystemTime) -> Self {
        self.clock = clock;
        self
    }

    fn family(&self, family: &str) -> Result<FamilyRows, String> {
        self.store
            .family_values(family)
            .map_err(|e| format!("reading {family}: {e}"))
    }
}

impl Domain for Traces {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let runs = self.family(cf::TRACE_RUNS)?;
        let steps = self.family(cf::TRACE_STEPS)?;
        let index = self.family(cf::TRACE_INDEX)?;
        let kept = Kept {
            starts: RunStarts::of(&runs),
            cutoff_ms: cutoff_ms((self.clock)(), self.retention),
        };
        let owners = owners_of(&index);
        let mut rows = Vec::with_capacity(runs.len() + steps.len() + index.len());
        rows.extend(
            runs.into_iter()
                .filter(|(key, _)| kept.run(run_key(key).map(|(run, _)| run)))
                .map(|(key, plain)| row(TRACE_RUNS, key, plain)),
        );
        let mut pass = self.dedupe.pass(&self.store);
        step_rows(steps, &kept, &owners, &mut pass, &mut rows)?;
        pass.finish();
        rows.extend(
            index
                .into_iter()
                .filter(|(key, _)| kept.run(index_key(key).map(|(_, run)| run)))
                .map(|(key, plain)| row(TRACE_INDEX, key, plain)),
        );
        Ok(rows)
    }
}

/// Which runs are still within retention.
struct Kept {
    starts: RunStarts,
    cutoff_ms: u64,
}

impl Kept {
    /// Whether a row of `run` is listed: a key with no run always is.
    fn run(&self, run: Option<&str>) -> bool {
        !run.is_some_and(|run| self.starts.expired(run, self.cutoff_ms))
    }
}

/// `steps` within retention into `rows`, record rows deduped.
fn step_rows(
    steps: FamilyRows,
    kept: &Kept,
    owners: &HashMap<String, Vec<AgentId>>,
    pass: &mut Pass<'_>,
    rows: &mut Vec<LocalRow>,
) -> Result<(), String> {
    for (key, plain) in steps {
        let step = step_key(&key);
        if !kept.run(step.map(|(run, _)| run)) {
            continue;
        }
        let plain = match step {
            Some((run, true)) => {
                let owners = owners.get(run).map_or(&[][..], Vec::as_slice);
                pass.listed(&key, plain, owners)?
            }
            _ => plain,
        };
        rows.push(row(TRACE_STEPS, key, plain));
    }
    Ok(())
}

/// The agents each run is listed under, by run id. An owner that isn't
/// an agent id (an eval's, a test's) names no record to dedupe against.
fn owners_of(index: &FamilyRows) -> HashMap<String, Vec<AgentId>> {
    let mut owners: HashMap<String, Vec<AgentId>> = HashMap::new();
    for (key, _) in index {
        let Some((owner, run)) = index_key(key) else {
            continue;
        };
        if let Ok(agent) = AgentId::from_hex(owner) {
            owners.entry(run.to_string()).or_default().push(agent);
        }
    }
    owners
}

const fn row(table: Table, key: Vec<u8>, plain: Vec<u8>) -> LocalRow {
    LocalRow { table, key, plain }
}
