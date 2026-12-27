//! Sleep, wake and destroy of a machine this client launched, through its
//! launch, so the launch record knows its state. Every other machine,
//! including one launched before this app started, keeps the old path,
//! which sees the same reservations.

use aura_launch::wire::{AdvanceRequest, LaunchState, LifecycleRequest, Phase, LAUNCH_PROTOCOL};

use super::super::{CloudResult, ManagedProvider};
use super::{driver::failed, request::Call, Launched};
use crate::CloudError;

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
        let id = launched.id;
        let pending = match self.launch_call(Call::Wake(id), &LIFECYCLE).await {
            // Never repeat the power change. A status read can prove that
            // the API accepted the wake, even if the proxy lost its reply.
            // A previously ready or sleeping record proves nothing.
            Err(error @ (CloudError::Timeout { .. } | CloudError::Transport { .. })) => {
                let observed = self.launch_call(Call::View(id), &()).await?;
                if observed.phase != Phase::Wake || observed.state != LaunchState::Pending {
                    return Err(error);
                }
                observed
            }
            other => other?,
        };
        if pending.phase != Phase::Wake || pending.state != LaunchState::Pending {
            return Err(failed(pending));
        }
        let ready = self.driver(None).advance_launch(pending, &advance).await?;
        if ready.phase != Phase::Wake || ready.state != LaunchState::Ready {
            return Err(failed(ready));
        }
        Ok(())
    }

    /// Destroy `name` by cancelling its launch; `None` for a machine this
    /// client did not launch.
    pub(crate) async fn destroy_launched(&self, name: &str) -> Option<CloudResult<()>> {
        let launched = self.launched_as(name)?;
        Some(self.cancel_launch(name, launched.id).await)
    }
}
