//! A launch, wake and teardown share a bounded poller. Each iteration
//! repeats the same idempotent operation on the same launch. Claim, sleep
//! and the initial wake remain one-shot.

use std::time::Duration;

use aura_launch::wire::{messages, AdvanceRequest, CleanupState, LaunchState, LaunchView, Phase};
use serde::Serialize;
use tokio::time::{sleep, timeout_at, Instant};

use super::{request::Call, CloudError, CloudResult, ManagedProvider};

// Allow a five-minute boot, other phases and cleanup, even for a detached
// bootstrap. Neither a tight polling loop nor a long retry_after is unbounded.
const BUDGET: Duration = Duration::from_secs(10 * 60);
const MAX_POLLS: u32 = 240;
const MAX_UNANSWERED: u32 = 3;

impl Call {
    fn pending(self, state: LaunchState) -> bool {
        match self {
            Self::Advance(_) => matches!(
                state,
                LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending
            ),
            Self::Cancel(_) => !state.is_terminal() && state != LaunchState::Unknown,
            Self::Ready(_) => state == LaunchState::ReadyServer,
            _ => false,
        }
    }
}

impl ManagedProvider {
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
        if let Some(seconds) = start.retry_after {
            sleep(retry_delay(seconds)).await;
        }
        let view = self
            .drive(Call::Advance(start.id), body, start.phase)
            .await?;
        match view.state {
            LaunchState::ReadyServer | LaunchState::Ready => Ok(view),
            _ => Err(failed(view)),
        }
    }

    pub(super) async fn drive(
        &self,
        call: Call,
        body: &(impl Serialize + Sync),
        phase: Phase,
    ) -> CloudResult<LaunchView> {
        let deadline = Instant::now() + BUDGET;
        let mut last = None;
        let mut unanswered = 0;
        let mut delay = Duration::ZERO;
        for _ in 0..MAX_POLLS {
            let request = async {
                if !delay.is_zero() {
                    sleep(delay).await;
                }
                self.launch_call(call, body).await
            };
            match timeout_at(deadline, request).await {
                Err(_) => break,
                Ok(Err(CloudError::Timeout { .. } | CloudError::Transport { .. })) => {
                    unanswered += 1;
                    if unanswered >= MAX_UNANSWERED {
                        break;
                    }
                    // Spread retries from hubs affected by the same outage.
                    let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]);
                    delay = Duration::from_millis((250 + jitter) << (unanswered - 1));
                }
                Ok(Ok(view)) if call.pending(view.state) => {
                    unanswered = 0;
                    delay = retry_delay(view.retry_after.unwrap_or(1));
                    last = Some(view);
                }
                Ok(answer) => return answer,
            }
        }
        Err(exhausted(call, phase, last))
    }
}

fn retry_delay(seconds: u32) -> Duration {
    Duration::from_secs(u64::from(seconds.min(60)))
}

fn exhausted(call: Call, phase: Phase, last: Option<LaunchView>) -> CloudError {
    let mut failure = match last {
        Some(view) if view.failure.is_some() => return failed(view),
        Some(view) => {
            let mut error = messages::api_unreachable(view.phase);
            if let CleanupState::Pending { .. } = view.cleanup {
                error.cleanup = view.cleanup;
            }
            error
        }
        None => messages::api_unreachable(phase),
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
