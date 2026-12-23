use super::{MachineView, VmFleet};
use crate::error::{CloudResult, ModelRouteError};
use crate::CloudError;
use std::time::Duration;

fn transient_read(error: &CloudError) -> bool {
    match error {
        CloudError::Timeout { .. } | CloudError::Transport { .. } => true,
        CloudError::Rpc { code, .. } => {
            matches!(code.as_str(), "408" | "502" | "Unavailable" | "504")
        }
        _ => false,
    }
}

impl VmFleet {
    /// Commit only against the allocation and revision that authorized the
    /// request. Even a no-change reply must pass this fence before use.
    pub(crate) fn record_model_revision(&self, before: &MachineView, next: u64) -> CloudResult<()> {
        use crate::managed::model::{revision, same_allocation, REVISION};
        let mut machines = self.machines.lock();
        let entry = machines
            .get_mut(&before.agent)
            .ok_or(ModelRouteError::Binding)?;
        if entry.owner != before.owner
            || entry.machine.labels.get("aura.owner") != before.machine.labels.get("aura.owner")
        {
            return Err(ModelRouteError::Ownership.into());
        }
        if !entry.state.is_awake() {
            return Err(ModelRouteError::NotAwake.into());
        }
        if entry.machine.labels.get("aura.agent") != before.machine.labels.get("aura.agent") {
            return Err(ModelRouteError::Binding.into());
        }
        if !same_allocation(&entry.machine, &before.machine) {
            return Err(ModelRouteError::Allocation.into());
        }
        let current = revision(&entry.machine)?;
        if current != revision(&before.machine)? || next < current {
            return Err(ModelRouteError::Revision.into());
        }
        entry
            .machine
            .labels
            .insert(REVISION.into(), next.to_string());
        Ok(())
    }

    /// A failed selection may have committed remotely. Refresh only its
    /// revision; never retry the turn or adopt a replacement machine here.
    pub(crate) async fn refresh_model_revision(&self, before: &MachineView) {
        use crate::managed::model::{revision, same_allocation};
        // Recovery is best effort: keep the selection error and avoid waiting
        // another full fleet timeout if the connection stays down.
        let read = || self.provider.get(&before.machine.name);
        let result = match read().await {
            Err(err) if transient_read(&err) => {
                let Ok(reply) = tokio::time::timeout(Duration::from_secs(5), read()).await else {
                    return;
                };
                reply
            }
            other => other,
        };
        let Ok(Some(info)) = result else {
            return;
        };
        if same_allocation(&info, &before.machine) {
            if let (Ok(old), Ok(new)) = (revision(&before.machine), revision(&info)) {
                if new > old {
                    let _ = self.record_model_revision(before, new);
                }
            }
        }
    }
}
