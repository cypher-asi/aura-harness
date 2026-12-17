//! The requests the phases serve: [`start`], [`advance`], [`mark_ready`]
//! and [`cancel`], and the loop that runs phases under a lease.

use super::authorize::{authorize, Caller};
use super::preflight::{preflight, Prerequisites};
use super::reserve::reserve;
use super::timed;
use super::{worst_case_ms, Env, Inputs, Step, HARD_LIMIT_MS, LEASE_MS, START_WITHIN_MS};
use crate::provider::Enrollment;
use crate::record::Launch;
use crate::store::StoreError;
use crate::wire::messages::{self, ProviderOp};
use crate::wire::{
    AdvanceRequest, EnrollRequest, Ident, LaunchFailure, LaunchState, LaunchView, Phase,
    ReadyRequest, StartRequest,
};
use uuid::Uuid;

/// Why a request did not get a launch view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failed {
    /// Refused, or the request was wrong; the launch, if any, is unchanged.
    Launch(LaunchFailure),
    /// The store failed; nothing changed.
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

/// Start, or find, the launch `request` asks for: authorize, preflight and
/// reserve. Nothing is made yet; the client advances it next.
///
/// # Errors
/// [`Failed::Launch`] when refused: nothing was made or reserved.
pub async fn start(
    env: Env<'_>,
    caller: &Caller,
    prerequisites: &Prerequisites,
    request: &StartRequest,
) -> Result<LaunchView, Failed> {
    request.validate().map_err(messages::request_invalid)?;
    authorize(caller)?;
    let owner = format!("start-{}", request.idempotency_key);
    if let Some(found) = env
        .store
        .find(&request.idempotency_key, &request.agent)
        .await?
    {
        if !super::lifecycle::close_if_released(env, &found, &owner).await? {
            return Ok(found.view(None));
        }
    }
    // Best effort: a sweep that fails leaves its launches for the next.
    if let Err(error) = super::sweep(env, &request.agent, &owner).await {
        tracing::warn!(target: "aura_api::launch", ?error, "sweep");
    }
    let primary = Ident::parse_or(&caller.machine_base, "this-machine");
    let release = preflight(env, prerequisites, &primary).await?;
    let launch = reserve(env, caller, request, release).await?;
    Ok(launch.view(None))
}

/// Run the launch's next server phases, as the time budget allows.
/// `owner` names this request; it holds the launch while it runs.
///
/// # Errors
/// [`Failed::NotFound`], [`Failed::Store`], or `NODE_TOKEN_MISMATCH` for a
/// token other than the launch started with, which changes nothing.
pub async fn advance(
    env: Env<'_>,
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
    drive(env, launch, inputs, owner).await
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
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    if launch.state != LaunchState::ReadyServer {
        return Ok(launch.view(None));
    }
    let now = env.clock.now_ms();
    let Some(held) = env.store.lease(id, owner, now, now + LEASE_MS).await? else {
        return Ok(launch.view(None));
    };
    let mut next = held.clone();
    next.phase = Phase::Probe;
    next.state = LaunchState::Ready;
    let swapped = env.store.swap(held.phase, owner, now, &next).await?;
    release(env, id, owner).await;
    Ok(if swapped { next } else { held }.view(None))
}

/// Undo the launch: the client cancelled it, or the user destroys its
/// machine. Runs cleanup as the budget allows; the client advances a
/// `cleanup_pending` launch until it is `failed`.
///
/// # Errors
/// [`Failed::NotFound`] or [`Failed::Store`].
pub async fn cancel(env: Env<'_>, id: Uuid, owner: &str) -> Result<LaunchView, Failed> {
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    if launch.state.is_terminal() {
        return Ok(launch.view(None));
    }
    let now = env.clock.now_ms();
    let Some(mut held) = env.store.lease(id, owner, now, now + LEASE_MS).await? else {
        return Ok(launch.view(None));
    };
    if held.state != LaunchState::CleanupPending {
        let mut next = held.clone();
        next.phase = Phase::Cleanup;
        next.state = LaunchState::CleanupPending;
        if !env.store.swap(held.phase, owner, now, &next).await? {
            release(env, id, owner).await;
            return current(env, id).await;
        }
        held = next;
    }
    let none = Inputs {
        node_token: None,
        plan: None,
    };
    let result = run_phases(env, &mut held, none, owner, now).await;
    release(env, id, owner).await;
    result
}

/// The launch as it stands.
///
/// # Errors
/// [`Failed::NotFound`] or [`Failed::Store`].
pub async fn view(env: Env<'_>, id: Uuid) -> Result<LaunchView, Failed> {
    current(env, id).await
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
    let made = matches!(
        launch.state,
        LaunchState::ReadyServer | LaunchState::Ready | LaunchState::Sleeping
    );
    let Some(instance) = launch.instance.clone().filter(|_| made) else {
        return Ok(launch.view(None));
    };
    let now = env.clock.now_ms();
    let Some(held) = env.store.lease(id, owner, now, now + LEASE_MS).await? else {
        return Ok(launch.view(None));
    };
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
        release(env, id, owner).await;
        let vm = super::vm_ident(&held);
        let failure = if error.is_unanswered() {
            messages::secure_failed(&vm, messages::SecureStep::RecoveryEnrollment)
        } else {
            super::provider_failure(Phase::Secure, error, &vm)
        };
        return Err(failure.for_launch(id).into());
    }
    let mut next = held.clone();
    next.body.secured.recovery = true;
    let swapped = env
        .store
        .swap(held.phase, owner, env.clock.now_ms(), &next)
        .await?;
    release(env, id, owner).await;
    Ok(if swapped { next } else { held }.view(None))
}

const ENROLL_SECS: u32 = 5;

async fn drive(
    env: Env<'_>,
    launch: Launch,
    inputs: Inputs<'_>,
    owner: &str,
) -> Result<LaunchView, Failed> {
    if !on_server(&launch) {
        return Ok(launch.view(None));
    }
    let started = env.clock.now_ms();
    let Some(mut held) = env
        .store
        .lease(launch.id, owner, started, started + LEASE_MS)
        .await?
    else {
        return Ok(launch.view(None));
    };
    let result = run_phases(env, &mut held, inputs, owner, started).await;
    release(env, launch.id, owner).await;
    result
}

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
    started: i64,
) -> Result<LaunchView, Failed> {
    loop {
        if !on_server(launch) {
            return Ok(launch.view(None));
        }
        let now = env.clock.now_ms();
        let used = now - started;
        if used >= START_WITHIN_MS || used + worst_case_ms(launch.phase) > HARD_LIMIT_MS {
            return Ok(launch.view(Some(0)));
        }
        // The lease outlives any one phase; renew it before each.
        if env
            .store
            .lease(launch.id, owner, now, now + LEASE_MS)
            .await?
            .is_none()
        {
            return current(env, launch.id).await;
        }
        let expected = launch.phase;
        let step = run_phase(env, inputs, launch.clone()).await;
        let (next, retry_after) = settle(launch.id, expected, step);
        if !env
            .store
            .swap(expected, owner, env.clock.now_ms(), &next)
            .await?
        {
            return current(env, launch.id).await;
        }
        *launch = next;
        if retry_after.is_some() {
            return Ok(launch.view(retry_after));
        }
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
            launch.body.failure = Some(failure.for_launch(id));
            launch.body.unanswered = 0;
            launch.phase = Phase::Cleanup;
            launch.state = LaunchState::CleanupPending;
            (launch, None)
        }
    }
}

async fn current(env: Env<'_>, id: Uuid) -> Result<LaunchView, Failed> {
    let launch = env.store.get(id).await?.ok_or(Failed::NotFound)?;
    Ok(launch.view(None))
}

/// Give the lease back. A failure here is not reported: the lease expires
/// by itself and the launch is as recorded.
async fn release(env: Env<'_>, id: Uuid, owner: &str) {
    let _ = env.store.release_lease(id, owner).await;
}
