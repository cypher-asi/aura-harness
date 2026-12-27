//! Sleep and wake of a launched machine (`phases.md`, sleep and wake),
//! claiming its node again, and closing a launch whose reservation is
//! gone.
//!
//! Both only ever act on the instance the launch recorded, carrying its
//! generation. Neither fails into cleanup: a machine that will not sleep
//! or wake belongs to a placed member and is kept, with the failure
//! reported.

use super::lease::{commit, exclusive, with_lease};
use super::{done, provider_failure, timed, vm_ident, Env, Failed, Step, RETRY_SECS};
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
/// [`Failed::NotFound`], a store failure, or the provider's refusal. A
/// lost reply leaves the outcome unknown until the next provider read.
pub async fn sleep(
    env: Env<'_>,
    id: Uuid,
    request: &LifecycleRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    change_power(env, id, owner, Phase::Sleep).await
}

/// Wake a placed machine. The client advances it until the node answers.
///
/// # Errors
/// As [`sleep`], plus any refusal of current VM spend authority.
pub async fn wake(
    env: Env<'_>,
    caller: &super::Caller,
    id: Uuid,
    request: &LifecycleRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    super::authorize::authorize(caller)?;
    change_power(env, id, owner, Phase::Wake).await
}

pub(super) fn made(launch: &Launch) -> bool {
    matches!(
        launch.state,
        LaunchState::Ready | LaunchState::ReadyServer | LaunchState::Sleeping
    )
}

fn waking(launch: &Launch) -> bool {
    launch.phase == Phase::Wake && launch.state == LaunchState::Pending
}

pub(super) fn placed(launch: &Launch) -> bool {
    made(launch) || waking(launch)
}

async fn change_power(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    phase: Phase,
) -> Result<LaunchView, Failed> {
    exclusive(env, id, owner, phase, |mut held| async move {
        let sleep = phase == Phase::Sleep;
        // A restarted client can wake through the legacy path or lose
        // the response to start. Neither leaves a reliable power record.
        // An explicit sleep can also supersede an unfinished wake.
        if !(made(&held) || (sleep && waking(&held))) {
            return Ok(held.view(None));
        }
        let expected = held.phase;
        held.phase = phase;
        let vm = vm_ident(&held);
        let machine = found(env, &held, phase)
            .await
            .map_err(|e| e.for_launch(id))?;
        // A previous call may have succeeded even though its reply or
        // the following DB write was lost. Observe before repeating it.
        let result = if sleep {
            if machine.status == VmStatus::Stopped {
                Ok(())
            } else {
                timed(
                    ProviderOp::HibernateVm,
                    CALL_SECS,
                    env.provider.hibernate(&machine.instance),
                )
                .await
            }
        } else if matches!(machine.status, VmStatus::Running | VmStatus::Starting) {
            Ok(())
        } else {
            timed(
                ProviderOp::StartVm,
                CALL_SECS,
                env.provider.start(&machine.instance),
            )
            .await
        };
        result.map_err(|e| provider_failure(phase, e, &vm).for_launch(id))?;
        held.body.failure = None;
        let retry = if sleep {
            held.state = LaunchState::Sleeping;
            None
        } else {
            held.state = LaunchState::Pending;
            held.body.woke_ms = Some(env.clock.now_ms());
            Some(RETRY_SECS)
        };
        commit(env, expected, owner, &held, retry).await
    })
    .await
}

/// Claim the node of `request.agent`'s launched machine again, with the
/// token the request brings. The launch is the member's open one. Its
/// machine must be the one the launch made and be running: a launch
/// recorded asleep is claimed too when its machine is up, since a client
/// that restarted wakes a machine without its launch. The node's answer
/// is checked as at the launch's own claim, and the record keeps it. The
/// token is handed to the node and never recorded: the hash the launch
/// started with stays, since advances of a wake still carry that token.
/// A hub that lost that token mid-wake can finish the wake by proving
/// the same generation and passing both the health and claim checks.
///
/// # Errors
/// [`Failed::NotFound`] when the member has no launch with a machine;
/// `SLOT_CONFLICT` for a machine that is not the launch's;
/// `NODE_UNREACHABLE` when the machine is not running or its node did not
/// answer; `CLAIM_REJECTED` for an answer that is not this node's;
/// `SERVICE_NOT_READY` while another request holds the launch. A token
/// whose receipt was lost cannot be treated as confirmed.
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
    let eligible =
        |row: &Launch| made(row) || (waking(row) && request.expected_generation.is_some());
    if !eligible(&launch) {
        return Err(Failed::NotFound);
    }
    exclusive(env, id, owner, Phase::Claim, |mut held| async move {
        if !eligible(&held) {
            return Err(Failed::NotFound);
        }
        if request
            .expected_generation
            .as_ref()
            .is_some_and(|g| g != &held.generation)
        {
            return Err(messages::slot_conflict(Phase::Claim, &vm_ident(&held))
                .for_launch(id)
                .into());
        }
        let node = claimed_again(env, &held, &request.node_token)
            .await
            .map_err(|e| e.for_launch(id))?;
        held.body.claimed = Some(node);
        if waking(&held) {
            held.state = LaunchState::Ready;
        }
        commit(env, held.phase, owner, &held, None).await
    })
    .await
}

/// Hand `token` to the node of `launch`'s machine and check its answer.
async fn claimed_again(
    env: Env<'_>,
    launch: &Launch,
    token: &NodeToken,
) -> Result<NodeView, crate::wire::LaunchFailure> {
    let vm = vm_ident(launch);
    let unreachable = || messages::node_unreachable(Phase::Claim, &vm);
    let machine = found(env, launch, Phase::Claim).await?;
    if !running(launch, &machine, Phase::Claim)?
        || (waking(launch) && !healthy(env, launch, &machine).await?)
    {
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
    let claim = NodeClaim {
        node_id: launch.machine.clone(),
        node_token: token.clone(),
        mesh_token: hex::encode(env.entropy.bytes32()),
        owner: launch.body.owner.clone(),
        public_url: format!("https://{}", machine.domain),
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
    let machine = match found(env, &launch, Phase::Wake).await {
        Ok(machine) => machine,
        Err(failure) if failure.code == crate::wire::Code::ProviderUnavailable => {
            return wait(launch)
        }
        Err(failure) => return Step::Fail(launch, failure),
    };
    match running(&launch, &machine, Phase::Wake) {
        Ok(true) => {}
        Ok(false) => return wait(launch),
        Err(error) => return Step::Fail(launch, error),
    }
    match healthy(env, &launch, &machine).await {
        Ok(true) => {
            let mut launch = done(launch, Phase::Wake).into_launch();
            launch.state = LaunchState::Ready;
            Step::Done(launch)
        }
        Err(error) => Step::Fail(launch, error),
        Ok(false) => wait(launch),
    }
}

/// Require the same domain attested at boot before announcing readiness
/// or rotating a node token. Starting VMs may have no domain yet.
fn running(
    launch: &Launch,
    machine: &Vm,
    phase: Phase,
) -> Result<bool, crate::wire::LaunchFailure> {
    if machine.status != VmStatus::Running || machine.domain.is_empty() {
        return Ok(false);
    }
    if launch.body.domain.as_ref() != Some(&machine.domain) {
        return Err(messages::slot_conflict(phase, &vm_ident(launch)));
    }
    Ok(true)
}

async fn healthy(
    env: Env<'_>,
    launch: &Launch,
    machine: &Vm,
) -> Result<bool, crate::wire::LaunchFailure> {
    match timed(
        ProviderOp::Exec,
        CALL_SECS,
        env.provider.node_health(&machine.instance),
    )
    .await
    {
        Ok(value) => Ok(value),
        Err(error) if error.is_unanswered() => Ok(false),
        Err(error) => Err(provider_failure(Phase::Wake, error, &vm_ident(launch))),
    }
}

/// The provider's machine of the launch's name, if it is the recorded
/// instance with the launch's generation.
pub(super) async fn found(
    env: Env<'_>,
    launch: &Launch,
    phase: Phase,
) -> Result<Vm, crate::wire::LaunchFailure> {
    let vm = vm_ident(launch);
    if launch.instance.is_none() {
        return Err(messages::slot_conflict(phase, &vm));
    }
    let asked = env.provider.get(&launch.machine);
    match timed(ProviderOp::GetVm, CALL_SECS, asked).await {
        Ok(Some(found)) if launch.assigned(&found) => Ok(found),
        Ok(_) => Err(messages::slot_conflict(phase, &vm)),
        Err(error) => Err(provider_failure(phase, error, &vm)),
    }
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
    // The normal already-placed response is read-only. Recheck a missing
    // reservation under lease before closing the record.
    if reserved(env, launch).await? {
        return Ok(false);
    }
    let closed = with_lease(env, launch.id, owner, None, |mut held| async move {
        if !placed(&held) || reserved(env, &held).await? {
            return Ok(held.view(None));
        }
        let expected = held.phase;
        held.phase = Phase::Cleanup;
        held.state = LaunchState::Failed;
        held.body.cleanup = crate::record::Cleanup {
            plan_removed: true,
            vm_absent: true,
            released: true,
        };
        commit(env, expected, owner, &held, None).await
    })
    .await?;
    Ok(closed.is_some_and(|v| v.state == LaunchState::Failed))
}

async fn reserved(env: Env<'_>, launch: &Launch) -> Result<bool, Failed> {
    Ok(env
        .store
        .slots()
        .await?
        .iter()
        .any(|s| s.generation == launch.generation))
}

#[cfg(test)]
mod tests;
