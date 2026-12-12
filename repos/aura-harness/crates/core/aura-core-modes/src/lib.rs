//! # aura-core-modes
//!
//! Layer: core
//!
//! Closed-enum mode primitives. Every external effect dispatches off
//! [`AgentMode`] before consulting user permissions.
//!
//! ## Closed-enum invariant
//!
//! Adding a variant to [`AgentMode`], [`KernelMode`], [`SpawnMode`],
//! [`ReplayMode`], or [`SandboxMode`] is a breaking
//! change. Plugins and downstream consumers cannot extend these enums.
//! All match arms in this crate must be exhaustive (no `_` wildcard)
//! so the compiler catches missing cases when a new variant is
//! introduced.
//!
//! ## Mode-narrowing invariant
//!
//! [`AgentMode::default_capability_profile`] is the per-mode ceiling.
//! Effective permissions are always `mode ∩ user_grants` — mode can
//! only NARROW user grants, never widen them. The intersection is
//! computed by `aura-core-permissions::effective`.
//!
//! ## Action gate
//!
//! [`ModeGate::check`] returns [`ModeViolation`] for every effect that
//! is disallowed in the current mode. The gate fires BEFORE any
//! permission check so the mode is always the outer wrapper.
//!
//! ## Failure modes
//!
//! - [`ModeViolation`] — one variant per blocked action class. Wire
//!   format is stable (`#[serde(tag = "kind", rename_all = "snake_case")]`).
//! - Replay mismatch: detected by higher-layer kernel; this crate has
//!   no I/O and cannot itself fail.
//!
//! ## Assumptions
//!
//! - Mode is resolved once per session by the surface binary and
//!   threaded explicitly through every call site. Library crates
//!   never re-resolve mode.
//! - `CapabilityProfile` lists capability discriminants as
//!   `&'static str` to keep this crate a leaf (zero `aura-*` deps).
//!   The permissions crate maps these back to its richer `Capability`
//!   enum.

#![forbid(unsafe_code)]

mod approval;
mod capability_profile;
mod gate;
mod modes;
mod profile;
mod resolution;
mod violation;

pub use approval::{ApprovalLevel, APPROVAL_LEVEL_NAMES};
pub use capability_profile::CapabilityProfile;
pub use gate::{DefaultModeGate, GatedAction, ModeGate};
pub use modes::{AgentMode, AgentRole, KernelMode, ReplayMode, SandboxMode, SpawnMode};
pub use profile::ModeProfile;
pub use resolution::{resolve_session_mode, AgentModeInputs};
pub use violation::ModeViolation;

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it. This crate has no other workspace
// dependency that would resolve it, so without this import cargo's
// `unused_dependencies` lint warns about it.
#[cfg(not(target_arch = "wasm32"))]
use workspace_hack as _;
