//! A runner's name is also its lease identity. Recreating it in place cannot
//! establish readiness before destruction, so the legacy operation is closed.

use super::{CloudHub, StartedRunner};
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use aura_config::QueueRunnerConfig;

impl CloudHub {
    /// Refuse same-name replacement without touching the old runner.
    ///
    /// # Errors
    /// Always returns a handoff refusal. A future replacement must prove a
    /// distinct candidate is ready and fence its lease before retiring the old one.
    pub async fn replace_queue_runner(
        &self,
        _machine: &str,
        _target: (&RepoRef, &str),
        _config: &QueueRunnerConfig,
        _boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        Err(CloudError::InvalidResponse {
            op: "queue runner replace",
            message: "Replacement held: no verified successor or fenced handoff. The current runner was preserved.".into(),
        })
    }
}
