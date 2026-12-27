//! The server phases and the loop that runs them
//! (`docs/cloud-boot/phases.md`).
//!
//! [`start`] runs authorize, preflight and reserve and records the launch.
//! [`advance`] runs the next phases under the launch's lease until one
//! waits, the request's time budget is spent, or the server phases are done
//! (`ready_server`). A failed phase records its failure and hands over to
//! [`cleanup`], which runs until the machine and reservation are confirmed
//! gone.
//!
//! # Invariants
//!
//! - Every phase looks before it acts, so running it again after a lost
//!   reply or a killed request is safe.
//! - A phase's result is written with one compare-and-swap on phase and
//!   lease; a lost swap means another request owns the launch, and this one
//!   returns the launch as it is.
//! - A phase starts only if it fits the budget: under [`START_WITHIN_MS`]
//!   used, and its worst case within [`HARD_LIMIT_MS`].
//! - Only the instance recorded at `create`, carrying this launch's
//!   generation, is ever mutated.

mod authorize;
mod boot;
mod claim;
pub mod cleanup;
mod create;
mod lease;
pub mod lifecycle;
mod node;
mod plans;
mod preflight;
mod reserve;
mod run;
mod secure;
mod start;
pub mod sweep;

pub use authorize::{Access, Caller};
pub use lifecycle::{reclaim, sleep, wake};
pub use preflight::{Prerequisites, SCHEMA_NEEDED};
pub use run::{advance, cancel, enroll, mark_ready, view, Failed};
pub use start::start;
pub use sweep::sweep;

use crate::env::{Clock, Entropy};
use crate::provider::{Fault, Provider, ProviderError};
use crate::record::Launch;
use crate::store::LaunchStore;
use crate::wire::messages::{self, ProviderFault};
use crate::wire::{Ident, LaunchFailure, NodeToken, Phase, PlanAccess};
use std::future::Future;
use std::time::Duration;

/// A new phase starts only while the request has used less than this.
pub const START_WITHIN_MS: i64 = 20_000;
/// No phase may run past this, well inside Vercel's 60 s.
pub const HARD_LIMIT_MS: i64 = 55_000;
/// One lease covers the whole bounded advance, including all its phases.
pub const LEASE_MS: i64 = 60_000;
/// Seconds a client waits before advancing a pending launch.
pub const RETRY_SECS: u32 = 2;
/// Unanswered provider calls in a row before a phase gives up.
pub const MAX_UNANSWERED: u32 = 3;

/// What the phases run against.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub provider: &'a dyn Provider,
    pub store: &'a dyn LaunchStore,
    pub clock: &'a dyn Clock,
    pub entropy: &'a dyn Entropy,
}

/// What an advance request brings: the node token, and plan access when
/// the launch attaches a plan. Neither is ever recorded.
#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    pub node_token: Option<&'a NodeToken>,
    pub plan: Option<&'a PlanAccess>,
}

/// How a phase ended.
#[derive(Debug)]
pub(crate) enum Step {
    /// Done; the launch carries its next phase and state.
    Done(Launch),
    /// Not yet; advance again after the seconds given. Progress is kept.
    Wait(Launch, u32),
    /// Failed; cleanup runs next.
    Fail(Launch, LaunchFailure),
}

impl Step {
    /// The launch the step carries, however it ended.
    pub(crate) fn into_launch(self) -> Launch {
        match self {
            Self::Done(launch) | Self::Wait(launch, _) | Self::Fail(launch, _) => launch,
        }
    }
}

/// The phase is done and `next` runs next.
pub(crate) fn done(mut launch: Launch, next: Phase) -> Step {
    launch.phase = next;
    launch.state = crate::wire::LaunchState::Running;
    launch.body.unanswered = 0;
    Step::Done(launch)
}

/// The worst case of one run of `phase`, in ms (`phases.md`, "Request
/// budget").
pub(crate) const fn worst_case_ms(phase: Phase) -> i64 {
    match phase {
        Phase::Create => 35_000,
        Phase::Cleanup => 40_000,
        Phase::Wake => 20_000,
        Phase::Node => 23_000,
        Phase::Secure => 20_000,
        Phase::Plans => 10_000,
        _ => 5_000,
    }
}

/// `call`, given `secs` to answer.
pub(crate) async fn timed<T>(
    op: messages::ProviderOp,
    seconds: u32,
    call: impl Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    tokio::time::timeout(Duration::from_secs(u64::from(seconds)), call)
        .await
        .unwrap_or(Err(ProviderError::new(op, Fault::Timeout { seconds })))
}

/// The failure for a provider call that failed in `phase` about `vm`.
pub(crate) fn provider_failure(phase: Phase, error: ProviderError, vm: &Ident) -> LaunchFailure {
    match error.fault {
        Fault::Refused(status) => messages::provider_refused(phase, error.op, status, vm),
        Fault::Timeout { seconds } => {
            messages::provider_unavailable(phase, error.op, ProviderFault::Timeout { seconds }, vm)
        }
        Fault::Unreachable => {
            messages::provider_unavailable(phase, error.op, ProviderFault::Unreachable, vm)
        }
    }
}

/// A provider call failed: an unanswered one is tried again on the next
/// advance, up to [`MAX_UNANSWERED`] in a row; a refusal fails the phase.
/// `give_up` is the failure once retrying ends.
pub(crate) fn retry_or_fail(
    mut launch: Launch,
    error: ProviderError,
    give_up: impl FnOnce(ProviderError) -> LaunchFailure,
) -> Step {
    if error.is_unanswered() {
        launch.body.unanswered += 1;
        if launch.body.unanswered < MAX_UNANSWERED {
            return Step::Wait(launch, RETRY_SECS);
        }
    }
    Step::Fail(launch, give_up(error))
}

/// The launch's machine name as a message value. `reserve` makes names
/// from safe parts; a damaged record shows as `this-machine`.
pub(crate) fn vm_ident(launch: &Launch) -> Ident {
    Ident::parse_or(&launch.machine, "this-machine")
}

#[cfg(test)]
mod tests;
