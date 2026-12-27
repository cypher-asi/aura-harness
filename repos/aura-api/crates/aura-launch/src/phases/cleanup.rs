//! Cleanup: undo what a failed or cancelled launch made, until it is
//! confirmed gone. Each step is recorded and skipped once confirmed:
//! remove the plan secret, destroy the machine of this generation and see
//! it absent, release the reservation of this generation, then mark the
//! launch `failed`.
//!
//! It never ends "uncertain": a step that fails leaves the launch
//! `cleanup_pending`, naming what remains, and it is retried. It never
//! destroys a machine without this launch's generation label, so a legacy
//! machine or a namesake is never touched. The original failure stays the
//! headline.

use super::{timed, Env, Step};
use crate::record::Launch;
use crate::wire::messages::{ProviderOp, Remaining};
use crate::wire::{Ident, LaunchState, Phase, PlanChoice};

/// Seconds the client waits before cleanup is tried again.
pub const RETRY_CLEANUP_SECS: u32 = 30;
const CALL_SECS: u32 = 10;

// The launch records a plan choice at reservation. No secret is written
// until Plans. Once Plans starts even a missing template is inconclusive:
// attaching the secret can succeed while its reply is lost.
pub(super) fn before_plans(launch: &Launch, phase: Phase) -> bool {
    matches!(phase, Phase::Create | Phase::Boot | Phase::Node)
        && launch.body.plan_templates.is_empty()
        && launch.body.claimed.is_none()
}

fn pending_plan(launch: &Launch) -> Option<PlanChoice> {
    // Old cleanup_pending records still carry the original failure phase.
    let failed_early = launch
        .body
        .failure
        .as_ref()
        .is_some_and(|failure| before_plans(launch, failure.phase));
    launch
        .body
        .plan
        .filter(|_| !launch.body.cleanup.plan_removed && !failed_early)
}

pub(crate) async fn cleanup(env: Env<'_>, mut launch: Launch) -> Step {
    if let Some(plan) = pending_plan(&launch) {
        let removal = env.provider.remove_plan(&launch.generation, plan);
        if timed(ProviderOp::DeleteSecret, CALL_SECS, removal)
            .await
            .is_err()
        {
            return Step::Wait(launch, RETRY_CLEANUP_SECS);
        }
    }
    launch.body.cleanup.plan_removed = true;
    if !launch.body.cleanup.vm_absent {
        if !gone(env, &launch).await {
            return Step::Wait(launch, RETRY_CLEANUP_SECS);
        }
        launch.body.cleanup.vm_absent = true;
    }
    if !launch.body.cleanup.released {
        if env
            .store
            .release_reservation(&launch.generation)
            .await
            .is_err()
        {
            return Step::Wait(launch, RETRY_CLEANUP_SECS);
        }
        launch.body.cleanup.released = true;
    }
    launch.phase = Phase::Cleanup;
    launch.state = LaunchState::Failed;
    Step::Done(launch)
}

/// Whether no machine of this generation is left: one that has it is
/// destroyed and looked up again; one that lacks it is not ours and is
/// left alone.
async fn gone(env: Env<'_>, launch: &Launch) -> bool {
    let lookup = || {
        timed(
            ProviderOp::GetVm,
            CALL_SECS,
            env.provider.get(&launch.machine),
        )
    };
    let ours = match lookup().await {
        Ok(Some(vm)) if vm.is_generation(&launch.generation) => vm,
        Ok(_) => return true,
        Err(_) => return false,
    };
    // Conflicting identity with the same generation needs reconciliation.
    // Keep the reservation and never destroy a different allocation.
    if !launch.assigned(&ours) {
        return false;
    }
    let destroyed = timed(
        ProviderOp::DestroyVm,
        CALL_SECS,
        env.provider.destroy(&ours.instance),
    )
    .await;
    if destroyed.is_err() {
        return false;
    }
    match lookup().await {
        Ok(found) => found.is_none_or(|vm| !vm.is_generation(&launch.generation)),
        Err(_) => false,
    }
}

/// What cleanup has yet to undo, for the user.
#[must_use]
pub fn remaining(launch: &Launch) -> Vec<Remaining> {
    let steps = launch.body.cleanup;
    let mut left = Vec::new();
    if pending_plan(launch).is_some() {
        left.push(Remaining::PlanSecret);
    }
    if !steps.vm_absent {
        left.push(Remaining::Vm(Ident::parse_or(
            &launch.machine,
            "this-machine",
        )));
    }
    if !steps.released {
        left.push(Remaining::Reservation);
    }
    left
}

#[cfg(test)]
mod tests;
