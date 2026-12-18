//! The client phases of a launch (`docs/cloud-boot/phases.md`, "Client
//! phases"), after the server phases and register: sync the agent's
//! workspace, probe it, then tell the API the launch is ready with the
//! commit the workspace holds.
//!
//! # Invariants
//!
//! - `ready` is sent only after the probe passed, never for a machine
//!   this client did not launch ([`super::super::ManagedProvider::launch_ready`]).
//! - A failed phase sends no `ready`; the caller cancels the launch
//!   (`DELETE`), which cleans the machine and its reservation.

use crate::delta::HistoryBundle;
use crate::fleet::MachineView;
use crate::hub::{CloudHub, PlaceRequest};
use crate::provider::MachineInfo;
use crate::{BootReporter, BootStage, CloudResult};

impl CloudHub {
    /// Run sync, probe and ready on `view`, the machine launched for
    /// `request`, seeding `bundle` on `branch`.
    ///
    /// # Errors
    /// The failed phase's launch failure; see [`Self::sync_launched`] and
    /// [`super::probe::probe`].
    pub(crate) async fn finish_launch(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        bundle: HistoryBundle,
        branch: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let commit = bundle.commit.clone();
        self.sync_launched(request, view, bundle, branch, boot)
            .await?;
        boot.run(BootStage::Probe, async {
            let node = self.node(&view.agent)?;
            super::probe::probe(&node, &view.agent).await
        })
        .await?;
        self.record_ready(&view.machine, &commit).await;
        Ok(())
    }

    /// Record `machine` ready at `commit` with the API. The machine is
    /// usable either way: a failure is only logged, and the sweeper never
    /// touches a launch past its server phases.
    async fn record_ready(&self, machine: &MachineInfo, commit: &str) {
        let provider = self.fleet().provider();
        let Some(api) = provider.managed_bootstrap() else {
            return;
        };
        if let Err(error) = api.ready(machine, commit).await {
            tracing::warn!(%error, "the Aura API did not record the launch ready");
        }
    }
}
