//! Sleep and wake of a launched machine (`phases.md`, sleep and wake),
//! claiming its node again, and closing a launch whose reservation is
//! gone.
//!
//! Both only ever act on the instance the launch recorded, carrying its
//! generation. Neither fails into cleanup: a machine that will not sleep
//! or wake belongs to a placed member and is kept, with the failure
//! reported.

use super::{done, provider_failure, timed, vm_ident, Env, Failed, Step, LEASE_MS, RETRY_SECS};
use crate::provider::{NodeClaim, Vm, VmStatus};
use crate::record::Launch;
use crate::wire::messages::{self, ClaimField, ProviderOp};
use crate::wire::{
    ClaimRequest, LaunchState, LaunchView, LifecycleRequest, NodeToken, NodeView, Phase,
};
use uuid::Uuid;

/// How long a woken machine may take for its node to answer.
pub const WAKE_DEADLINE_SECS: u32 = 180;
const CALL_SECS: u32 = 10;

/// Put the launched machine to sleep.
///
/// # Errors
/// [`Failed::NotFound`], a store failure, or the provider's refusal; the
/// machine and record are as they were.
pub async fn sleep(
    env: Env<'_>,
    id: Uuid,
    request: &LifecycleRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    let Some(held) = hold(
        env,
        id,
        owner,
        &[LaunchState::Ready, LaunchState::ReadyServer],
    )
    .await?
    else {
        return super::view(env, id).await;
    };
    let result = asleep(env, &held).await;
    let outcome = match result {
        Ok(()) => {
            let mut next = held.clone();
            next.phase = Phase::Sleep;
            next.state = LaunchState::Sleeping;
            record(env, &held, &next, owner).await
        }
        Err(failure) => Err(failure.for_launch(id).into()),
    };
    release(env, id, owner).await;
    outcome
}

async fn asleep(env: Env<'_>, launch: &Launch) -> Result<(), crate::wire::LaunchFailure> {
    let vm = vm_ident(launch);
    let instance = ours(env, launch).await?;
    timed(
        ProviderOp::HibernateVm,
        CALL_SECS,
        env.provider.hibernate(&instance),
    )
    .await
    .map_err(|e| provider_failure(Phase::Sleep, e, &vm))
}

/// Wake the launched machine: it answers `pending` (phase `wake`) until
/// the node answers, and the client advances it until `ready`.
///
/// # Errors
/// As [`sleep`].
pub async fn wake(
    env: Env<'_>,
    id: Uuid,
    request: &LifecycleRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    let awake_states = [
        LaunchState::Sleeping,
        LaunchState::Ready,
        LaunchState::ReadyServer,
    ];
    let Some(held) = hold(env, id, owner, &awake_states).await? else {
        return super::view(env, id).await;
    };
    let vm = vm_ident(&held);
    let started = match ours(env, &held).await {
        Ok(instance) => timed(
            ProviderOp::StartVm,
            CALL_SECS,
            env.provider.start(&instance),
        )
        .await
        .map_err(|e| provider_failure(Phase::Wake, e, &vm)),
        Err(failure) => Err(failure),
    };
    let outcome = match started {
        Ok(()) => {
            let mut next = held.clone();
            next.phase = Phase::Wake;
            next.state = LaunchState::Pending;
            next.body.woke_ms = Some(env.clock.now_ms());
            next.body.failure = None;
            record(env, &held, &next, owner)
                .await
                .map(|view| LaunchView {
                    retry_after: Some(RETRY_SECS),
                    ..view
                })
        }
        Err(failure) => Err(failure.for_launch(id).into()),
    };
    release(env, id, owner).await;
    outcome
}

/// Claim the node of `request.agent`'s launched machine again, with the
/// token the request brings. The launch is the member's open one. Its
/// machine must be the one the launch made and be running: a launch
/// recorded asleep is claimed too when its machine is up, since a client
/// that restarted wakes a machine without its launch. The node's answer
/// is checked as at the launch's own claim, and the record keeps it. The
/// token is handed to the node and never recorded: the hash the launch
/// started with stays, since advances of a wake still carry that token.
///
/// # Errors
/// [`Failed::NotFound`] when the member has no launch with a machine;
/// `SLOT_CONFLICT` for a machine that is not the launch's;
/// `NODE_UNREACHABLE` when the machine is not running or its node did not
/// answer; `CLAIM_REJECTED` for an answer that is not this node's;
/// `RECORD_UNAVAILABLE` while another request holds the launch. The
/// machine and the record are as they were.
pub async fn reclaim(
    env: Env<'_>,
    request: &ClaimRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    // No key is empty, so this finds the member's open launch.
    let found = env.store.find("", &request.agent).await?;
    let launch = found.ok_or(Failed::NotFound)?;
    let id = launch.id;
    let made = [
        LaunchState::Ready,
        LaunchState::ReadyServer,
        LaunchState::Sleeping,
    ];
    if !made.contains(&launch.state) {
        // Still being made, or being undone: no node to claim.
        return Err(Failed::NotFound);
    }
    let Some(held) = hold(env, id, owner, &made).await? else {
        // Another request holds it. Nothing was claimed, so the caller's
        // token opens nothing yet: it asks again.
        let busy = messages::record_unavailable(Phase::Claim);
        return Err(busy.for_launch(id).into());
    };
    let outcome = match claimed_again(env, &held, &request.node_token).await {
        Ok(node) => {
            let mut next = held.clone();
            next.body.claimed = Some(node);
            record(env, &held, &next, owner).await
        }
        Err(failure) => Err(failure.for_launch(id).into()),
    };
    release(env, id, owner).await;
    outcome
}

/// Hand `token` to the node of `launch`'s machine and check its answer.
async fn claimed_again(
    env: Env<'_>,
    launch: &Launch,
    token: &NodeToken,
) -> Result<NodeView, crate::wire::LaunchFailure> {
    let vm = vm_ident(launch);
    let unreachable = || messages::node_unreachable(Phase::Claim, &vm);
    let machine = found(env, launch).await?;
    if machine.status != VmStatus::Running {
        return Err(unreachable());
    }
    // Model selection replaces the launch secret, even on a same-plan renewal.
    // Renew identity only: live nodes retain their selected routes, restarted
    // nodes get a fresh grant from the next revision-checked selection.
    let plans = match machine.labels.get("aura.model_revision") {
        None => launch.body.plan_templates.clone(),
        Some(value)
            if value
                .parse::<u64>()
                .is_ok_and(|n| n > 0 && n.to_string() == *value) =>
        {
            Vec::new()
        }
        Some(_) => return Err(messages::slot_conflict(Phase::Claim, &vm)),
    };
    let domain = launch.body.domain.as_deref();
    let domain = domain.ok_or_else(|| messages::slot_conflict(Phase::Claim, &vm))?;
    let claim = NodeClaim {
        node_id: launch.machine.clone(),
        node_token: token.clone(),
        mesh_token: hex::encode(env.entropy.bytes32()),
        owner: launch.body.owner.clone(),
        public_url: format!("https://{domain}"),
        plans,
    };
    let asked = env.provider.claim(&machine.instance, &claim);
    match timed(ProviderOp::Exec, super::claim::CLAIM_SECS, asked).await {
        Ok(Some(answer)) => super::claim::checked(&answer, launch)
            .map_err(|field| messages::claim_rejected(&vm, field)),
        Ok(None) => Err(messages::claim_rejected(&vm, ClaimField::Receipt)),
        Err(error) if error.is_unanswered() => Err(unreachable()),
        Err(error) => Err(provider_failure(Phase::Claim, error, &vm)),
    }
}

/// The `wake` phase, run by an advance: done when the machine runs and its
/// node answers; waits otherwise, until the deadline.
pub(crate) async fn woken(env: Env<'_>, launch: Launch) -> Step {
    let vm = vm_ident(&launch);
    let now = env.clock.now_ms();
    let deadline = launch.body.woke_ms.unwrap_or(now) + i64::from(WAKE_DEADLINE_SECS) * 1000;
    let wait = |launch: Launch| {
        if now >= deadline {
            Step::Fail(launch, messages::node_unreachable(Phase::Wake, &vm))
        } else {
            Step::Wait(launch, RETRY_SECS)
        }
    };
    let instance = match ours(env, &launch).await {
        Ok(instance) => instance,
        Err(failure) => return Step::Fail(launch, failure),
    };
    let found = timed(
        ProviderOp::GetVm,
        CALL_SECS,
        env.provider.get(&launch.machine),
    )
    .await;
    if !matches!(&found, Ok(Some(vm)) if vm.status == VmStatus::Running && !vm.domain.is_empty()) {
        return wait(launch);
    }
    match timed(
        ProviderOp::Exec,
        CALL_SECS,
        env.provider.node_health(&instance),
    )
    .await
    {
        Ok(true) => {
            let mut launch = done(launch, Phase::Wake).into_launch();
            launch.state = LaunchState::Ready;
            Step::Done(launch)
        }
        _ => wait(launch),
    }
}

/// The recorded instance, if the provider still has it under the launch's
/// name with its generation.
async fn ours(env: Env<'_>, launch: &Launch) -> Result<String, crate::wire::LaunchFailure> {
    Ok(found(env, launch).await?.instance)
}

/// The provider's machine of the launch's name, if it is the recorded
/// instance with the launch's generation.
async fn found(env: Env<'_>, launch: &Launch) -> Result<Vm, crate::wire::LaunchFailure> {
    let vm = vm_ident(launch);
    let phase = launch.phase;
    let instance = launch
        .instance
        .as_deref()
        .ok_or_else(|| messages::slot_conflict(phase, &vm))?;
    let asked = env.provider.get(&launch.machine);
    match timed(ProviderOp::GetVm, CALL_SECS, asked).await {
        Ok(Some(found))
            if found.instance == instance && found.is_generation(&launch.generation) =>
        {
            Ok(found)
        }
        Ok(_) => Err(messages::slot_conflict(phase, &vm)),
        Err(error) => Err(provider_failure(phase, error, &vm)),
    }
}

/// The launch, leased for `owner`, if it is in one of `states`.
async fn hold(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    states: &[LaunchState],
) -> Result<Option<Launch>, Failed> {
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    if !states.contains(&launch.state) {
        return Ok(None);
    }
    let now = env.clock.now_ms();
    Ok(env.store.lease(id, owner, now, now + LEASE_MS).await?)
}

async fn record(
    env: Env<'_>,
    held: &Launch,
    next: &Launch,
    owner: &str,
) -> Result<LaunchView, Failed> {
    let swapped = env
        .store
        .swap(held.phase, owner, env.clock.now_ms(), next)
        .await?;
    Ok(if swapped { next } else { held }.view(None))
}

async fn release(env: Env<'_>, id: Uuid, owner: &str) {
    // Unreported: the lease expires by itself.
    let _ = env.store.release_lease(id, owner).await;
}

/// Close a launch found by `start` whose reservation is gone (the old
/// path destroyed its machine): it is recorded `failed`, so a new launch
/// is made. `false` when it still has its reservation, or another request
/// holds it.
///
/// # Errors
/// A store failure.
pub(crate) async fn close_if_released(
    env: Env<'_>,
    launch: &Launch,
    owner: &str,
) -> Result<bool, Failed> {
    let made = matches!(
        launch.state,
        LaunchState::Ready | LaunchState::ReadyServer | LaunchState::Sleeping
    );
    let reserved = env
        .store
        .slots()
        .await?
        .iter()
        .any(|s| s.generation == launch.generation);
    if !made || reserved {
        return Ok(false);
    }
    let now = env.clock.now_ms();
    let Some(held) = env
        .store
        .lease(launch.id, owner, now, now + LEASE_MS)
        .await?
    else {
        return Ok(false);
    };
    let mut next = held.clone();
    next.phase = Phase::Cleanup;
    next.state = LaunchState::Failed;
    next.body.cleanup = crate::record::Cleanup {
        plan_removed: true,
        vm_absent: true,
        released: true,
    };
    let closed = env.store.swap(held.phase, owner, now, &next).await?;
    release(env, launch.id, owner).await;
    Ok(closed)
}

#[cfg(test)]
mod tests;
