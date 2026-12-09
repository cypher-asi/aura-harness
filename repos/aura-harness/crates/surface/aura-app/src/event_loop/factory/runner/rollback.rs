//! Putting a runner's build before back on its machine once its new one
//! failed probation ([`super::probation`]), through [`BuildRollback`].
//!
//! ## Invariants
//!
//! - A rejected build is reported every time, put back or not: a warning
//!   naming it, the swarm journal, and the runner's HOST row and QUEUE
//!   tab line, which keep saying so until the hub's build changes.
//! - Only a runner whose build before was put back is linked again, to
//!   read the build it runs now; one that couldn't be keeps its link and
//!   lands on with the rejected build.
//! - The cloud hub puts back the build the runner's machine kept from
//!   before its last install ([`HubRollback`]), and never installs the
//!   rejected build on a runner again, also when it recycles one. A
//!   rejection saved with the ladder is told to the hub again when the
//!   app starts polling the runner ([`remember_rejected`]).

use super::supervisor::Ladder;
use super::{cloud, lock, PollJob, RunnerHook};
use tracing::{info, warn};

/// Why a runner's build before can't be put back without the cloud hub.
const NO_HUB: &str = "the cloud hub isn't running";

/// What puts a runner's build before back on its machine.
#[async_trait::async_trait]
pub(super) trait BuildRollback: Send + Sync {
    /// Put `previous` back on the runner's `machine` in place of
    /// `rejected`, and start its node on it; why not, when it can't.
    async fn roll_back(
        &self,
        machine: &str,
        rejected: &str,
        previous: Option<&str>,
    ) -> Result<(), String>;
}

/// The cloud hub's way back: the build the machine kept from before.
pub(super) struct HubRollback;

#[async_trait::async_trait]
impl BuildRollback for HubRollback {
    async fn roll_back(
        &self,
        machine: &str,
        rejected: &str,
        _previous: Option<&str>,
    ) -> Result<(), String> {
        let cloud = cloud().ok_or_else(|| NO_HUB.to_string())?;
        cloud
            .roll_back_queue_runner(machine, rejected)
            .await
            .map_err(|error| error.to_string())
    }
}

/// Tell the cloud hub the build `ladder` says a runner rejected, which it
/// forgets when the app restarts, so it doesn't install it again.
pub(super) fn remember_rejected(ladder: &Ladder) {
    if let (Some(rejected), Some(cloud)) = (&ladder.rejected, cloud()) {
        cloud.reject_runner_build(&rejected.build);
    }
}

impl RunnerHook {
    /// Reject the runner's build `rejected` because of `why`: report it,
    /// put `previous` back, and link the runner again once it is.
    pub(super) async fn roll_back(
        &self,
        job: &PollJob,
        rejected: &str,
        previous: Option<&str>,
        why: &str,
    ) {
        if !self.reject_build(rejected, previous, why).await {
            return;
        }
        if let Some(cloud) = cloud() {
            self.connect(&cloud, job).await;
        }
    }

    /// Report the rejected build and ask [`BuildRollback`] to put
    /// `previous` back; whether it did.
    pub(super) async fn reject_build(
        &self,
        rejected: &str,
        previous: Option<&str>,
        why: &str,
    ) -> bool {
        let before = previous.unwrap_or("unknown");
        warn!(%rejected, previous = %before, %why, "The merge queue runner's new aura build failed its probation; putting the build before back");
        let machine = lock(&self.status).machine();
        let put_back = match machine.as_deref() {
            Some(machine) => self.rollback.roll_back(machine, rejected, previous).await,
            None => Err("its machine isn't known".to_string()),
        };
        let note = match &put_back {
            Ok(()) => {
                info!(%rejected, previous = %before, "The merge queue runner is back on its build before");
                format!("Its aura build {rejected} was rejected ({why}); it is back on {before}.")
            }
            Err(error) => {
                warn!(%rejected, %error, "Could not put the merge queue runner's build before back; it keeps the rejected build");
                format!(
                    "Its aura build {rejected} was rejected ({why}), but {before} can't be put \
                     back ({error}); it keeps {rejected}."
                )
            }
        };
        self.show(|shown| shown.rejected(Some(note)));
        put_back.is_ok()
    }
}
