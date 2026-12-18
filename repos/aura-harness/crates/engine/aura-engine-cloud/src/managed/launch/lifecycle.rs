//! Sleep, wake and destroy of a machine this client launched, through its
//! launch, so the launch record knows its state. Every other machine,
//! including one launched before this app started, uses the
//! `/v1/cloud/vms` lifecycle actions, which see the same reservations.

use std::time::Duration;

use aura_launch::wire::{AdvanceRequest, LaunchState, LifecycleRequest, LAUNCH_PROTOCOL};

use super::super::{CloudResult, ManagedProvider};
use super::{failed, request::Call, Launched, MAX_ADVANCES, MAX_WAIT};

const LIFECYCLE: LifecycleRequest = LifecycleRequest {
    protocol: LAUNCH_PROTOCOL,
};

impl ManagedProvider {
    fn launched_as(&self, name: &str) -> Option<Launched> {
        self.launched.lock().get(name).cloned()
    }

    /// Put `name` to sleep through its launch; `None` for a machine this
    /// client did not launch.
    pub(crate) async fn sleep_launched(&self, name: &str) -> Option<CloudResult<()>> {
        let launched = self.launched_as(name)?;
        Some(self.sleep_launch(&launched).await)
    }

    async fn sleep_launch(&self, launched: &Launched) -> CloudResult<()> {
        let view = self
            .launch_call(Call::Sleep(launched.id), &LIFECYCLE)
            .await?;
        match view.state {
            LaunchState::Sleeping => Ok(()),
            _ => Err(failed(view)),
        }
    }

    /// Wake `name` through its launch, until its node answers; `None` for
    /// a machine this client did not launch.
    pub(crate) async fn wake_launched(&self, name: &str) -> Option<CloudResult<()>> {
        let launched = self.launched_as(name)?;
        Some(self.wake_launch(&launched).await)
    }

    async fn wake_launch(&self, launched: &Launched) -> CloudResult<()> {
        let advance = AdvanceRequest {
            protocol: LAUNCH_PROTOCOL,
            node_token: launched.token.clone(),
            plan: None,
        };
        let mut view = self
            .launch_call(Call::Wake(launched.id), &LIFECYCLE)
            .await?;
        for _ in 0..MAX_ADVANCES {
            match view.state {
                LaunchState::Ready | LaunchState::ReadyServer => return Ok(()),
                LaunchState::Pending | LaunchState::Running => {}
                _ => return Err(failed(view)),
            }
            let wait = Duration::from_secs(u64::from(view.retry_after.unwrap_or(1)));
            tokio::time::sleep(wait.min(MAX_WAIT)).await;
            view = self
                .launch_call(Call::Advance(launched.id), &advance)
                .await?;
        }
        Err(failed(view))
    }

    /// Destroy `name` by cancelling its launch; `None` for a machine this
    /// client did not launch.
    pub(crate) async fn destroy_launched(&self, name: &str) -> Option<CloudResult<()>> {
        let launched = self.launched_as(name)?;
        Some(self.cancel_launch(name, &launched).await)
    }
}
