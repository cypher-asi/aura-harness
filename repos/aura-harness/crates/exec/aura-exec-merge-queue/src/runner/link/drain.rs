//! Draining the runner from the hub ([`RunnerApi::drain`]): it finishes
//! the run under way and starts no other, so the hub can give it a newer
//! build between entries rather than waiting until it next sleeps.

use super::RunnerLink;
use crate::runner::{RunnerApi, RunnerError};
use std::time::Duration;

impl RunnerLink {
    /// Ask the runner to drain for `hold` (a zero hold ends the drain);
    /// whether it is drained now.
    ///
    /// # Errors
    /// The runner couldn't be reached, or refused: one from before the
    /// call can't be drained.
    pub async fn drain(&self, hold: Duration) -> Result<bool, RunnerError> {
        RunnerApi::drain(self.api.as_ref(), hold).await
    }
}
