//! Following the repo's target branch as it changes
//! ([`crate::TargetFollower`]).

use super::{MergeQueue, QueueEvent};

impl MergeQueue {
    /// Ask the integrator to resolve the repo's target again. When it
    /// changed, the holds on the old one are dropped
    /// ([`crate::QueueState::drop_target_holds`]; a pause made by hand
    /// stays), the change is announced and the processor woken. Returns
    /// the new target; `None` when it didn't change. The processor does
    /// this every turn; the app does it at once when the user edits the
    /// setting.
    pub async fn follow_target(&self) -> Option<String> {
        let target = self.inner.integrator.refresh_target().await?;
        match self.change(|state| state.drop_target_holds()).await {
            Ok(dropped) => {
                tracing::info!(%target, dropped_holds = dropped, "The merge queue's target changed");
            }
            Err(error) => {
                tracing::warn!(%error, %target, "Could not drop the merge queue's holds on its old target");
            }
        }
        self.announce(QueueEvent::Changed);
        self.inner.wake.notify_one();
        Some(target)
    }
}
