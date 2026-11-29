//! Row keys; the formats are in the [module docs](super#key-formats).
//! Ids are checked by their newtypes (no `/`), so a key can't reach
//! outside its prefix.

use aura_core_workflows::{RunId, WorkflowId, WorkflowVersion};

pub(super) fn workflow(id: &WorkflowId) -> Vec<u8> {
    format!("w/{id}").into_bytes()
}

pub(super) const WORKFLOW_PREFIX: &[u8] = b"w/";

pub(super) fn version(id: &WorkflowId, version: WorkflowVersion) -> Vec<u8> {
    format!("v/{id}/{:010}", version.0).into_bytes()
}

pub(super) fn schedule(id: &WorkflowId) -> Vec<u8> {
    format!("t/{id}").into_bytes()
}

pub(super) fn runs_of(id: &WorkflowId) -> Vec<u8> {
    format!("r/{id}/").into_bytes()
}

pub(super) fn run(id: &WorkflowId, started_ms: u64, run_id: &RunId) -> Vec<u8> {
    format!("r/{id}/{started_ms:020}/{run_id}").into_bytes()
}

/// The `r/` key of a run started before `before_ms`, the end of a
/// backward scan.
pub(super) fn runs_before(id: &WorkflowId, before_ms: u64) -> Vec<u8> {
    format!("r/{id}/{before_ms:020}").into_bytes()
}

pub(super) const RUN_PREFIX: &[u8] = b"r/";

pub(super) fn run_index(run_id: &RunId) -> Vec<u8> {
    format!("i/{run_id}").into_bytes()
}

pub(super) fn events_of(run_id: &RunId) -> Vec<u8> {
    format!("{run_id}/").into_bytes()
}

pub(super) fn event(run_id: &RunId, seq: u64) -> Vec<u8> {
    format!("{run_id}/{seq:010}").into_bytes()
}

pub(super) fn hook(hook_id: &str) -> Vec<u8> {
    format!("h/{hook_id}").into_bytes()
}
