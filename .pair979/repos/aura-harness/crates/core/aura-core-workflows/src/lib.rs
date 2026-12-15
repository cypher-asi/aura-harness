//! # aura-core-workflows
//!
//! Layer: core
//!
//! Workflows as data: a [`Workflow`] is a versioned [`Graph`] of one
//! ignition node (what starts a run) and agent nodes (instances of
//! permanent agents) joined by edges. This crate holds the types, the
//! pure validation ([`Graph::validate`]) and the prompt templates
//! ([`Template`]). Running them is `aura-engine-workflows`'; storing them
//! is `aura-store-db`'s. See `docs/workflows.md`.
//!
//! # Invariants
//!
//! * Ids are checked where they come in ([`WorkflowId::new`] and kin):
//!   non-empty, at most [`MAX_ID_LEN`] bytes, no `/`, so they are safe in
//!   store keys.
//! * Validation is pure and returns every problem at once.
//! * Rendering a template is pure: the same inputs give the same prompt,
//!   which replay relies on.
#![forbid(unsafe_code)]

mod schedule;
pub use schedule::CronSchedule;

mod events;
mod graph;
mod ids;
mod ignition;
mod node;
mod problem;
mod run;
mod template;
mod validate;

pub use events::{fold, RunEvent};
pub use graph::{Edge, Graph, Node, NodeKind, Position, Workflow};
pub use ids::{EdgeId, IdError, NodeId, RunId, WorkflowId, WorkflowVersion, MAX_ID_LEN};
pub use ignition::{AppEventKind, CatchUp, EventFilter, Ignition, DEFAULT_CATCH_UP_MS};
pub use node::{AgentNode, Placement, Retry, DEFAULT_TIMEOUT_MS, MAX_ATTEMPTS, MAX_TIMEOUT_MS};
pub use problem::{GraphProblem, Target};
pub use run::{
    summary, AgentRef, IgnitionFireKind, RunLog, RunStatus, RunStep, RunSummary, StepStatus,
    SUMMARY_BYTES,
};
pub use template::{RenderInputs, Slot, Template};
pub use validate::{is_timezone, GraphError, ValidGraph};

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it. This crate has no other workspace
// dependency that would resolve it, so without this import cargo's
// `unused_dependencies` lint warns about it.
#[cfg(not(target_arch = "wasm32"))]
use workspace_hack as _;

#[cfg(test)]
mod tests;
