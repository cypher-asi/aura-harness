//! A new machine waiting for the cloud build to finish rebuilding, so it
//! gets the hub's build once ([`CloudHub::await_rebuilt_build`]), and the
//! build it is then given ([`CloudHub::build_to_install`]).

use crate::boot::{BootReporter, BootStage};
use crate::hub::CloudHub;

/// How long a start waits for the cloud build to finish rebuilding
/// before its new machine gets the build there is: longer than a
/// rebuild after a change to the source usually takes.
pub(in crate::hub) const REBUILD_WAIT: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl CloudHub {
    /// Wait under [`BootStage::Snapshot`] for the cloud build to finish
    /// rebuilding, when a new machine made from a snapshot with build
    /// `made_with` would get the hub's build before its first claim
    /// ([`Self::build_to_install`]): it then gets the rebuilt one. Gives
    /// up after [`REBUILD_WAIT`], when it gets the build there is. The
    /// hub's build is read first, which starts a rebuild that is due.
    pub(in crate::hub) async fn await_rebuilt_build(
        &self,
        made_with: Option<&str>,
        boot: &BootReporter,
    ) {
        let Some(hub_build) = self.hub_build().await else {
            return;
        };
        if made_with == Some(hub_build.as_str()) {
            return;
        }
        let Some(log) = self.snapshots.binary_rebuild_log() else {
            return;
        };
        let rebuilt = boot
            .wait(
                BootStage::Snapshot,
                format!(
                    "waiting for the cloud binary to finish rebuilding, so this machine \
                     starts on the new aura build (log: {})",
                    log.display()
                ),
                Some(REBUILD_WAIT),
                tokio::time::timeout(REBUILD_WAIT, self.snapshots.binary_rebuilt()),
            )
            .await;
        if rebuilt.is_err() {
            boot.log(
                BootStage::Snapshot,
                false,
                format!(
                    "the cloud binary is still rebuilding after {} minutes; this machine \
                     starts on aura {hub_build} and is updated before a later turn",
                    REBUILD_WAIT.as_secs() / 60
                ),
            );
        }
    }

    /// The hub's aura build to install on a new machine before its first
    /// claim, when the snapshot it starts from has another (`made_with`):
    /// its first turn then needn't wait for an update. `None` when they
    /// match, when the hub uploads no build, or when it can't run there.
    pub(in crate::hub) async fn build_to_install(
        &self,
        made_with: Option<&str>,
    ) -> Option<Vec<u8>> {
        let hub_build = self.hub_build().await?;
        if made_with == Some(hub_build.as_str()) {
            return None;
        }
        let binary = match self.snapshots.local_binary().await {
            Ok(Some(binary)) => binary,
            Ok(None) => return None,
            Err(err) => {
                tracing::warn!(error = %err, "no aura build to start a new machine with");
                return None;
            }
        };
        if let Err(err) = binary.ensure_loads_on_machines(&self.home) {
            tracing::warn!(error = %err, "the hub's aura build can't run on the machines");
            return None;
        }
        Some(binary.bytes)
    }
}
