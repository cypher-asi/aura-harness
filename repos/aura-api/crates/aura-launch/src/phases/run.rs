//! The requests the phases serve: [`advance`], [`mark_ready`]
//! and [`cancel`], and the loop that runs phases under a lease.

use super::lease::{commit, exclusive, operate, with_lease};
use super::timed;
use super::{worst_case_ms, Env, Inputs, Step, HARD_LIMIT_MS, START_WITHIN_MS};
use crate::provider::Enrollment;
use crate::record::Launch;
use crate::store::StoreError;
use crate::wire::messages::{self, ProviderOp};
use crate::wire::{
    AdvanceRequest, EnrollRequest, LaunchFailure, LaunchState, LaunchView, Phase, ReadyRequest,
};
use uuid::Uuid;

/// Why a request did not get a launch view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// Refused, or the request was wrong; the launch, if any, is unchanged.
    Launch(LaunchFailure),
    /// The store failed. A provider operation may already have completed.
    Store(StoreError),
    /// This tenant has no such launch.
    NotFound,
}

impl From<LaunchFailure> for Failed {
    fn from(failure: LaunchFailure) -> Self {
        Self::Launch(failure)
    }
}

impl From<StoreError> for Failed {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// Run the launch's next server phases, as the time budget allows.
/// `owner` names this request; it holds the launch while it runs.
///
/// # Errors
/// [`Failed::NotFound`], [`Failed::Store`], or `NODE_TOKEN_MISMATCH` for a
/// token other than the launch started with. A request that can still
/// allocate a machine must also pass the current spend check.
pub async fn advance(
    env: Env<'_>,
    caller: &super::Caller,
    id: Uuid,
    request: &AdvanceRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    if !launch.node_token_hash.matches(&request.node_token) {
        return Err(messages::node_token_mismatch().for_launch(id).into());
    }
    let inputs = Inputs {
        node_token: Some(&request.node_token),
        plan: request.plan.as_ref(),
    };
    if !on_server(&launch) {
        return Ok(launch.view(None));
    }
    operate(env, id, owner, |mut held| async move {
        // A reservation can outlive the grant that authorized it. Boot
        // without an instance returns to create in this same request.
        // Polling an existing VM and cleaning up never need a new grant.
        if held.phase == Phase::Create || (held.phase == Phase::Boot && held.instance.is_none()) {
            super::authorize::authorize(caller)?;
        }
        run_phases(env, &mut held, inputs, owner).await
    })
    .await
}

/// The client phases are done: the launch is `ready`.
///
/// # Errors
/// As [`advance`]. A launch not waiting on the client is answered as it is.
pub async fn mark_ready(
    env: Env<'_>,
    id: Uuid,
    request: &ReadyRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    operate(env, id, owner, |mut held| async move {
        if held.state != LaunchState::ReadyServer {
            return Ok(held.view(None));
        }
        let expected = held.phase;
        held.phase = Phase::Probe;
        held.state = LaunchState::Ready;
        commit(env, expected, owner, &held, None).await
    })
    .await
}

/// Undo the launch: the client cancelled it, or the user destroys its
/// machine. Runs cleanup as the budget allows; the client advances a
/// `cleanup_pending` launch until it is `failed`.
///
/// # Errors
/// [`Failed::NotFound`] or [`Failed::Store`].
pub async fn cancel(env: Env<'_>, id: Uuid, owner: &str) -> Result<LaunchView, Failed> {
    operate(env, id, owner, |held| cleanup(env, held, owner)).await
}

/// A new start may finish cleanup already committed for its member. It
/// cannot initiate cancellation, even if its original lookup was stale.
pub(super) async fn finish_cleanup(env: Env<'_>, id: Uuid, owner: &str) -> Result<bool, Failed> {
    let view = operate(env, id, owner, |held| async move {
        if held.state == LaunchState::CleanupPending && held.phase == Phase::Cleanup {
            cleanup(env, held, owner).await
        } else {
            Ok(held.view(None))
        }
    })
    .await?;
    if view.state == LaunchState::CleanupPending {
        return Err(messages::cleanup_pending(&[])
            .with_cleanup(view.cleanup)
            .into());
    }
    Ok(view.state == LaunchState::Failed)
}

pub(super) async fn sweep_one(
    env: Env<'_>,
    id: Uuid,
    owner: &str,
    before: i64,
) -> Result<bool, Failed> {
    let result = with_lease(env, id, owner, Some(before), |held| async move {
        if !on_server(&held) || held.phase == Phase::Wake {
            return Ok(held.view(None));
        }
        cleanup(env, held, owner).await
    })
    .await?;
    Ok(
        result
            .is_some_and(|v| matches!(v.state, LaunchState::Failed | LaunchState::CleanupPending)),
    )
}

async fn cleanup(env: Env<'_>, mut held: Launch, owner: &str) -> Result<LaunchView, Failed> {
    let now = env.clock.now_ms();
    let id = held.id;
    if held.state != LaunchState::CleanupPending {
        let mut next = held.clone();
        next.body.cleanup.plan_removed |= super::cleanup::before_plans(&held, held.phase);
        next.phase = Phase::Cleanup;
        next.state = LaunchState::CleanupPending;
        if !env.store.swap(held.phase, owner, now, &next).await? {
            return view(env, id).await;
        }
        held = next;
    }
    let none = Inputs {
        node_token: None,
        plan: None,
    };
    run_phases(env, &mut held, none, owner).await
}

/// The launch as it stands.
///
/// # Errors
/// [`Failed::NotFound`] or [`Failed::Store`].
pub async fn view(env: Env<'_>, id: Uuid) -> Result<LaunchView, Failed> {
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    Ok(launch.view(None))
}

/// Run recovery enrollment again for a machine this launch made and
/// recorded: never a legacy machine, never one found by label. A failure
/// is reported and changes nothing.
///
/// # Errors
/// As [`advance`]; `SECURE_FAILED` or `PROVIDER_*` when enrollment fails.
pub async fn enroll(
    env: Env<'_>,
    id: Uuid,
    request: &EnrollRequest,
    owner: &str,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    if !launch.node_token_hash.matches(&request.node_token) {
        return Err(messages::node_token_mismatch().for_launch(id).into());
    }
    exclusive(env, id, owner, Phase::Secure, |mut held| async move {
        let Some(instance) = held
            .instance
            .clone()
            .filter(|_| super::lifecycle::made(&held))
        else {
            return Err(Failed::NotFound);
        };
        super::lifecycle::found(env, &held, Phase::Secure)
            .await
            .map_err(|error| error.for_launch(id))?;
        let enrollment = Enrollment {
            machine: held.machine.clone(),
            generation: held.generation.clone(),
            instance,
            member: held.member.clone(),
            install: held.install.clone(),
            node_token: request.node_token.clone(),
        };
        let enrolled = timed(
            ProviderOp::EnrollRecovery,
            ENROLL_SECS,
            env.provider.enroll_recovery(&enrollment),
        )
        .await;
        if let Err(error) = enrolled {
            let vm = super::vm_ident(&held);
            let failure = if error.is_unanswered() {
                messages::secure_failed(&vm, messages::SecureStep::RecoveryEnrollment)
            } else {
                super::provider_failure(Phase::Secure, error, &vm)
            };
            return Err(failure.for_launch(id).into());
        }
        held.body.secured.recovery = true;
        commit(env, held.phase, owner, &held, None).await
    })
    .await
}

const ENROLL_SECS: u32 = 5;

/// Whether the launch's next phase runs on the server.
fn on_server(launch: &Launch) -> bool {
    matches!(
        launch.state,
        LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending
    )
}

/// Run phases until one waits, the budget is spent, or the server has
/// nothing left to run. Each result is one swap; a lost swap returns the
/// launch as another request left it.
async fn run_phases(
    env: Env<'_>,
    launch: &mut Launch,
    inputs: Inputs<'_>,
    owner: &str,
) -> Result<LaunchView, Failed> {
    // One observation per request. Boot validates the machine for the
    // phases that follow it, but a resumed request has no such observation.
    let mut resume = matches!(
        launch.phase,
        Phase::Node | Phase::Plans | Phase::Claim | Phase::Secure
    );
    // Include time spent waiting for the lease and writing cleanup state.
    let started = launch
        .lease
        .as_ref()
        .filter(|lease| lease.owner == owner)
        .map(|lease| lease.until_ms - super::LEASE_MS)
        .ok_or_else(|| messages::record_unavailable(launch.phase))?;
    loop {
        if !on_server(launch) {
            return Ok(launch.view(None));
        }
        let now = env.clock.now_ms();
        let used = now - started;
        if used >= START_WITHIN_MS || used + worst_case_ms(launch.phase) > HARD_LIMIT_MS {
            return Ok(launch.view(Some(0)));
        }
        // HARD_LIMIT_MS is shorter than one lease, even across phases.
        let expected = launch.phase;
        let step = if resume {
            resume = false;
            // Recheck the time budget after the lookup. A failed check goes
            // through the same retry, cleanup and write path as a phase.
            let Some(step) = check_resume(env, launch).await else {
                continue;
            };
            step
        } else {
            run_phase(env, inputs, launch.clone()).await
        };
        let (next, retry_after) = settle(launch.id, expected, step);
        if !env
            .store
            .swap(expected, owner, env.clock.now_ms(), &next)
            .await?
        {
            return view(env, launch.id).await;
        }
        *launch = next;
        if retry_after.is_some() {
            return Ok(launch.view(retry_after));
        }
    }
}

/// A different worker may have run the boot checks days ago. Never send
/// node tokens or plans based on the recorded instance alone.
async fn check_resume(env: Env<'_>, launch: &Launch) -> Option<Step> {
    let phase = launch.phase;
    let ident = super::vm_ident(launch);
    let lookup = env.provider.get(&launch.machine);
    match timed(ProviderOp::GetVm, 5, lookup).await {
        Ok(Some(vm))
            if launch.instance.is_some()
                && launch.assigned(&vm)
                && vm.status == crate::provider::VmStatus::Running
                && !vm.domain.is_empty()
                && launch.body.domain.as_ref() == Some(&vm.domain) =>
        {
            None
        }
        Ok(_) => Some(Step::Fail(
            launch.clone(),
            messages::slot_conflict(phase, &ident),
        )),
        Err(error) => Some(super::retry_or_fail(launch.clone(), error, |e| {
            super::provider_failure(phase, e, &ident)
        })),
    }
}

async fn run_phase(env: Env<'_>, inputs: Inputs<'_>, launch: Launch) -> Step {
    match launch.phase {
        Phase::Create => super::create::create(env, inputs, launch).await,
        Phase::Boot => super::boot::boot(env, launch).await,
        Phase::Node => super::node::node(env, launch).await,
        Phase::Plans => super::plans::plans(env, inputs, launch).await,
        Phase::Claim => super::claim::claim(env, inputs, launch).await,
        Phase::Secure => super::secure::secure(env, inputs, launch).await,
        Phase::Wake => super::lifecycle::woken(env, launch).await,
        // Any other phase on a running launch is a damaged record: undo it.
        _ => super::cleanup::cleanup(env, launch).await,
    }
}

/// The launch to record for `step`, and how long the client waits.
fn settle(id: Uuid, ran: Phase, step: Step) -> (Launch, Option<u32>) {
    match step {
        Step::Done(launch) => (launch, None),
        Step::Wait(mut launch, secs) => {
            launch.state = if ran == Phase::Cleanup {
                LaunchState::CleanupPending
            } else {
                LaunchState::Pending
            };
            (launch, Some(secs))
        }
        // A machine that will not wake is a placed member's: kept asleep.
        Step::Fail(mut launch, failure) if ran == Phase::Wake => {
            launch.body.failure = Some(failure.for_launch(id));
            launch.state = LaunchState::Sleeping;
            (launch, None)
        }
        Step::Fail(mut launch, failure) => {
            launch.body.cleanup.plan_removed |= super::cleanup::before_plans(&launch, ran);
            launch.body.failure = Some(failure.for_launch(id));
            launch.body.unanswered = 0;
            launch.phase = Phase::Cleanup;
            launch.state = LaunchState::CleanupPending;
            (launch, None)
        }
    }
}
