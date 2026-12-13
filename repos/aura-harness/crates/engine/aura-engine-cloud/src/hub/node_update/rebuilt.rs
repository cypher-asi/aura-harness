//! Pre-claim selection is independent of background refresh. The snapshot
//! already passed base selection; no upload leaves its node subject to claim.

use crate::hub::CloudHub;

impl CloudHub {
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
        // A rename can race the digest lookup. Only offer the bytes we
        // inspected and leave a different generation for the next update.
        if binary.digest != hub_build
            || binary.bytes.is_empty()
            || self.snapshots.refused_binary().as_ref() == Some(&binary.digest)
        {
            return None;
        }
        if let Err(err) = binary.ensure_loads_on_machines(&self.home) {
            tracing::warn!(error = %err, "the hub's aura build can't run on the machines");
            return None;
        }
        // Cross-architecture builds still require machine-side checks.
        if let Err(err) = binary.ensure_speaks_protocol(&self.home).await {
            tracing::warn!(error = %err, "the hub's aura build speaks an older protocol");
            return None;
        }
        Some(binary.bytes)
    }
}
