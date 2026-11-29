//! Workflows and their runs in the shared agent-state `RocksDB`.
//!
//! # Key formats
//!
//! * `workflows` CF: `w/{workflow_id}` the current
//!   [`aura_core_workflows::Workflow`]; `v/{workflow_id}/{version:010}`
//!   each version, so a run can be shown with the graph it ran;
//!   `t/{workflow_id}` its [`ScheduleState`]; `h/{hook_id}` its webhook's
//!   [`WebhookRecord`] (a hash of the secret, never the secret).
//! * `workflow_runs` CF: `r/{workflow_id}/{started_ms:020}/{run_id}` a
//!   [`aura_core_workflows::RunSummary`]; `i/{run_id}` that row's key.
//! * `workflow_run_events` CF: `{run_id}/{seq:010}` a
//!   [`aura_core_workflows::RunEvent`].
//!
//! Every value is JSON, sealed at rest in sealed mode.
//!
//! # Invariants
//!
//! * A run's summary row is the fold of its events: [`WorkflowStore::record`]
//!   writes new events and the summary they fold to in one batch, so the
//!   two never disagree.
//! * A save names the version it was based on and is refused when the
//!   workflow has moved on ([`SaveError::Stale`]); the version and its
//!   `v/` row land together.
//! * At most [`MAX_RUNS_KEPT`] runs are kept per workflow: the batch that
//!   starts a run deletes the oldest past that, with their events.
//! * Deleting a workflow keeps its runs; they still show in history.
//!
//! # Failure modes
//!
//! * Every change is one `WriteBatch`: all of it lands or none of it does.
//! * A value that fails to unseal or decode fails the read (fail closed).
//!
//! Every method is synchronous and blocking; async callers run them on
//! `spawn_blocking`.

mod error;
mod hooks;
mod keys;
mod runs;
mod store;

pub use error::{SaveError, WorkflowStoreError};
pub use hooks::WebhookRecord;
pub use store::{ScheduleState, WorkflowStore, MAX_RUNS_KEPT};

#[cfg(test)]
mod tests;
