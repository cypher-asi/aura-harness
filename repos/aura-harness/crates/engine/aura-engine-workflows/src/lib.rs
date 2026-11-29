//! # aura-engine-workflows
//!
//! Layer: engine
//!
//! Runs a workflow: walks its graph in order from the ignition, renders
//! each agent node's prompt from the ignition payload and the outputs
//! before it, has a [`NodeRunner`] run the node's agent, and records each
//! step as a [`aura_core_workflows::RunEvent`] through a [`RunSink`].
//! The app supplies both: its runner starts real agents through their
//! kernels, its sink stores the events and tells the UI.
//!
//! # Invariants
//!
//! * Only a graph that validates runs; one that doesn't is refused before
//!   anything is recorded.
//! * Every attempt is bounded by its node's timeout, and a run by the sum
//!   of its nodes' timeouts and backoffs: nothing waits forever.
//! * A node is tried at most `retry.max_attempts` times, `backoff_ms`
//!   apart; a timeout or failure on the last attempt fails the run, and
//!   the nodes after it are skipped.
//! * Cancelling stops the node running and fails nothing else: the run
//!   ends `Cancelled`, the rest skipped.
//! * Events only add, and a run always ends with `Finished`.
#![forbid(unsafe_code)]

mod run;
mod runner;
mod schedule;

pub use run::{run_workflow, RunError, RunRequest};
pub use runner::{NodeJob, NodeOutcome, NodeOutput, NodeRunner, RunSink};
pub use schedule::{FireKind, Schedule, Tick, ON_TIME_MS};

#[cfg(test)]
mod tests;
