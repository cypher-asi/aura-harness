//! Replacing a broken merge queue runner with a fresh machine
//! (`docs/aura-in-the-cloud.md` P8): the last step of the app's
//! supervisor, where it used to hand the queue back to the laptop.
//!
//! ## Invariants
//!
//! - The old machine is destroyed, and boxd lists it gone, before the
//!   new one is made: two machines never hold one runner's name.
//! - The new machine has the old one's name (`runner_name`), so its
//!   runner is the same lease owner (`runner:<name>`) and takes its own
//!   lease back at once; nothing else can land meanwhile.
//! - Nothing waiting is lost with the old disk: the hub's queue keeps
//!   every push and sends it again, the new runner's branch intake finds
//!   every `aura/*` head on the remote, and it numbers entries past every
//!   id on main (`runner/seed.rs`). What goes is the warm build cache and
//!   the old run logs.

use super::{CloudHub, StartedRunner, SLEEP_POLL, SLEEP_WAIT};
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};
use crate::github::RepoRef;
use aura_config::QueueRunnerConfig;

impl CloudHub {
    /// Replace `repo`'s runner on `machine` with a fresh one: destroy the
    /// machine, wait until it is gone, then start the runner as
    /// [`Self::start_queue_runner`] does, which makes a new machine from
    /// the base snapshot under the same name.
    ///
    /// # Errors
    ///
    /// boxd refused, the machine wasn't gone within [`SLEEP_WAIT`], or
    /// the start failed.
    pub async fn replace_queue_runner(
        &self,
        machine: &str,
        (repo, target): (&RepoRef, &str),
        config: &QueueRunnerConfig,
        boot: &BootReporter,
    ) -> CloudResult<StartedRunner> {
        tracing::warn!(%machine, "Replacing the merge queue runner with a fresh machine");
        self.destroy_runner_machine(machine).await?;
        self.start_queue_runner(repo, target, config, boot).await
    }

    /// Destroy `machine` and wait until boxd no longer lists it. One that
    /// is gone already is left as it is.
    pub(in crate::hub) async fn destroy_runner_machine(&self, machine: &str) -> CloudResult<()> {
        let provider = self.fleet.provider();
        if provider.get(machine).await?.is_none() {
            return Ok(());
        }
        provider.destroy(machine).await?;
        let deadline = tokio::time::Instant::now() + SLEEP_WAIT;
        loop {
            if provider.get(machine).await?.is_none() {
                tracing::info!(%machine, "Destroyed the merge queue runner's machine");
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(CloudError::InvalidResponse {
                    op: "queue runner replace",
                    message: format!("{machine} wasn't gone within 3 minutes"),
                });
            }
            tokio::time::sleep(SLEEP_POLL).await;
        }
    }
}
