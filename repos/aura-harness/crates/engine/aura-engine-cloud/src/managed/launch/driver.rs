//! A launch, wake and teardown share a bounded poller. Each iteration
//! repeats the same idempotent operation on the same launch. Claim, sleep
//! and the initial wake remain one-shot.

use std::time::Duration;

use aura_core_auth::Owner;
use aura_launch::wire::{
    messages, AdvanceRequest, CleanupState, Code, LaunchState, LaunchView, Next, Phase,
};
use serde::Serialize;
use tokio::time::{sleep, timeout_at, Instant};

use super::{request::Call, CloudError, CloudResult, ManagedProvider};
use crate::boot::{BootReporter, BootStage};

// Allow a five-minute boot, other phases and cleanup, even for a detached
// bootstrap. Neither a tight polling loop nor a long retry_after is unbounded.
const BUDGET: Duration = Duration::from_secs(10 * 60);
// The API starts work for up to 55 seconds under a 60-second lease.
// Include authorization and reading the reply in the per-attempt limit.
const REQUEST_BUDGET: Duration = Duration::from_secs(65);
const MAX_POLLS: u32 = 240;
const MAX_UNANSWERED: u32 = 3;

impl Call {
    fn pending(self, state: LaunchState) -> bool {
        match self {
            Self::Advance(_) => matches!(state, LaunchState::Running | LaunchState::Pending),
            Self::Cancel(_) => !state.is_terminal() && state != LaunchState::Unknown,
            Self::Ready(_) => state == LaunchState::ReadyServer,
            _ => false,
        }
    }
}

pub(super) struct Driver<'a> {
    api: &'a ManagedProvider,
    owner: Owner,
    boot: Option<&'a BootReporter>,
    deadline: Instant,
}

impl ManagedProvider {
    pub(super) fn driver<'a>(&'a self, boot: Option<&'a BootReporter>) -> Driver<'a> {
        Driver {
            api: self,
            owner: self.owner(),
            boot,
            deadline: Instant::now() + BUDGET,
        }
    }
}

impl Driver<'_> {
    // The API picks the ordinal. A lost race is retried with the same
    // intent and token, without replaying placement or creating a new key.
    pub(super) async fn reserve(&self, body: &super::StartRequest) -> CloudResult<LaunchView> {
        let mut delays = [2, 4].into_iter();
        loop {
            let result = self.drive(Call::Start, body, Phase::Reserve, None).await;
            let Err(CloudError::Launch(mut failure)) = result else {
                return result;
            };
            let wait = match (&failure.code, failure.next) {
                (Code::SlotContended, Next::Retry) if failure.phase == Phase::Reserve => {
                    "Waiting for the cloud VM reservation"
                }
                (Code::CleanupPending, Next::Wait) => {
                    "Waiting for the previous launch to finish cleanup"
                }
                _ => return Err(CloudError::Launch(failure)),
            };
            let remaining = self.deadline.saturating_duration_since(Instant::now());
            let Some(pause) = delays
                .next()
                .map(Duration::from_secs)
                .filter(|d| *d < remaining)
            else {
                if failure.code == Code::SlotContended && failure.launch.is_none() {
                    failure.message = "The cloud VM reservation is still busy after retrying. An earlier launch or cleanup may still hold it.".into();
                }
                // Stop the outer member starter from retrying without the
                // original intent. Keep any cleanup details and support ID.
                failure.next = if failure.request_id.is_some() {
                    Next::ContactSupport
                } else {
                    Next::None
                };
                return Err(CloudError::Launch(failure));
            };
            tracing::info!(code = %failure.code, delay = pause.as_secs(), "cloud reservation busy");
            if let Some(boot) = self.boot {
                boot.wait(BootStage::Create, wait, Some(pause), sleep(pause))
                    .await;
            } else {
                sleep(pause).await;
            }
        }
    }

    pub(super) async fn advance_launch(
        &self,
        start: LaunchView,
        body: &AdvanceRequest,
    ) -> CloudResult<LaunchView> {
        if start.state.is_terminal()
            || matches!(start.state, LaunchState::Sleeping | LaunchState::Unknown)
        {
            return Err(failed(start));
        }
        let view = self
            .drive(Call::Advance(start.id), body, start.phase, Some(start))
            .await?;
        match view.state {
            LaunchState::ReadyServer | LaunchState::Ready => Ok(view),
            LaunchState::CleanupPending => Err(self.retry_cleanup(view, body).await),
            _ => Err(failed(view)),
        }
    }

    // The launch already failed. Give cleanup one scheduled retry on this
    // exact launch, never the entire boot budget. A missing reply cannot
    // hide the cause or establish that the reservation was released.
    async fn retry_cleanup(&self, mut view: LaunchView, body: &AdvanceRequest) -> CloudError {
        let delay = retry_delay(view.retry_after.unwrap_or(1));
        let request = self.request(Call::Advance(view.id), body, Phase::Cleanup, delay, 0);
        if let Ok(Ok(next)) = timeout_at(self.deadline, request).await {
            if matches!(
                next.state,
                LaunchState::Failed | LaunchState::CleanupPending
            ) {
                view.state = next.state;
                view.cleanup = next.cleanup;
            }
        }
        failed(view)
    }

    pub(super) async fn drive(
        &self,
        call: Call,
        body: &(impl Serialize + Sync),
        mut phase: Phase,
        mut last: Option<LaunchView>,
    ) -> CloudResult<LaunchView> {
        let mut unanswered = 0;
        let mut delay = retry_delay(last.as_ref().and_then(|v| v.retry_after).unwrap_or(0));
        for _ in 0..MAX_POLLS {
            let request = self.request(call, body, phase, delay, unanswered);
            match timeout_at(self.deadline, request).await {
                Err(_) => break,
                Ok(Err(error)) if retryable(&error) => {
                    unanswered += 1;
                    tracing::warn!(?call, %phase, unanswered, "cloud launch request unconfirmed");
                    if unanswered >= MAX_UNANSWERED {
                        return Err(exhausted(call, phase, last, Some(error)));
                    }
                    // Spread retries from hubs affected by the same outage.
                    let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
                    delay = Duration::from_millis((250 + jitter) << (unanswered - 1));
                }
                Ok(Ok(view)) => {
                    self.report(last.as_ref(), &view);
                    if !call.pending(view.state) {
                        return Ok(view);
                    }
                    phase = view.phase;
                    unanswered = 0;
                    delay = retry_delay(view.retry_after.unwrap_or(1));
                    last = Some(view);
                }
                Ok(Err(error)) => return Err(error),
            }
        }
        Err(exhausted(call, phase, last, None))
    }

    async fn request(
        &self,
        call: Call,
        body: &(impl Serialize + Sync),
        phase: Phase,
        delay: Duration,
        unanswered: u32,
    ) -> CloudResult<LaunchView> {
        let what = describe(phase);
        if !delay.is_zero() {
            match self.boot {
                Some(boot) if unanswered == 0 => {
                    let waiting = format!("{what} (checking again in {}s)", delay.as_secs());
                    boot.wait(BootStage::Create, waiting, Some(delay), sleep(delay))
                        .await;
                }
                _ => sleep(delay).await,
            }
        }
        let limit = REQUEST_BUDGET.min(self.deadline.saturating_duration_since(Instant::now()));
        if limit.is_zero() {
            return Err(CloudError::Timeout {
                op: call.op(),
                after: limit,
            });
        }
        let request = self.api.launch_call_as(&self.owner, call, body);
        let work = tokio::time::timeout(limit, request);
        let answer = if let Some(boot) = self.boot {
            let what = if unanswered > 0 {
                format!(
                    "{what} (unconfirmed, retry {unanswered} of {})",
                    MAX_UNANSWERED - 1
                )
            } else {
                what.to_owned()
            };
            boot.wait(BootStage::Create, what, Some(limit), work).await
        } else {
            work.await
        };
        answer.unwrap_or(Err(CloudError::Timeout {
            op: call.op(),
            after: limit,
        }))
    }

    fn report(&self, last: Option<&LaunchView>, view: &LaunchView) {
        if last.is_some_and(|v| {
            v.phase == view.phase && v.state == view.state && v.failure == view.failure
        }) {
            return;
        }
        tracing::info!(launch = %view.id, phase = %view.phase, state = ?view.state, retry_after = view.retry_after, "cloud launch advanced");
        if let Some(boot) = self.boot {
            if last.is_none() {
                boot.fact("launch", view.id.to_string());
            }
            if let Some(failure) = &view.failure {
                tracing::warn!(phase = %failure.phase, code = %failure.code, "cloud launch failed");
                boot.log(BootStage::Create, true, failure.message.clone());
            }
        }
    }
}

// An interrupted store write may already have committed. Reissue the
// same request and token only for an explicit temporary record failure.
// Authorization, validation and provider failures keep their own outcome.
fn retryable(error: &CloudError) -> bool {
    match error {
        CloudError::Timeout { .. } | CloudError::Transport { .. } => true,
        CloudError::Launch(failure) => {
            failure.code == Code::ServiceNotReady && failure.next == Next::Retry
        }
        _ => false,
    }
}

fn describe(phase: Phase) -> &'static str {
    match phase {
        Phase::Authorize | Phase::Preflight | Phase::Reserve => "reserving a cloud machine",
        Phase::Create => "creating the cloud machine",
        Phase::Boot => "waiting for the cloud machine to start",
        Phase::Node => "starting the Aura node",
        Phase::Plans => "connecting the selected plan",
        Phase::Claim => "claiming the Aura node",
        Phase::Secure => "securing the cloud machine",
        Phase::Cleanup => "cleaning up the failed launch",
        _ => "confirming the cloud launch",
    }
}

fn retry_delay(seconds: u32) -> Duration {
    Duration::from_secs(u64::from(seconds.min(60)))
}

fn exhausted(
    call: Call,
    phase: Phase,
    last: Option<LaunchView>,
    error: Option<CloudError>,
) -> CloudError {
    // Never turn an ambiguous commit into a fresh, automatically retried
    // placement. Keep the request reference for a temporary store failure.
    let mut failure = match (last, error) {
        (Some(view), _) if view.failure.is_some() => return failed(view),
        (_, Some(CloudError::Launch(failure))) => *failure,
        (Some(view), _) => {
            let mut error = messages::api_unreachable(view.phase);
            if let CleanupState::Pending { .. } = view.cleanup {
                error.cleanup = view.cleanup;
            }
            error
        }
        (None, _) => messages::api_unreachable(phase),
    };
    if failure.cleanup == CleanupState::Nothing {
        failure.cleanup = CleanupState::Unknown;
    }
    failure.launch = call.id();
    CloudError::Launch(Box::new(failure))
}

/// Preserve the server's original failure and outstanding cleanup even
/// when communication fails partway through cleanup.
pub(super) fn failed(view: LaunchView) -> CloudError {
    match view.failure {
        Some(error) => CloudError::Launch(Box::new(error.with_cleanup(view.cleanup))),
        None => CloudError::UnconfirmedBootstrap(format!(
            "launch {} returned {:?} in phase {}",
            view.id, view.state, view.phase
        )),
    }
}
