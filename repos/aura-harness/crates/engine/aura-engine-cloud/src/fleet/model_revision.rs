use super::{MachineView, VmFleet};
use crate::CloudError;
use std::time::Duration;

fn transient_read(error: &CloudError) -> bool {
    match error {
        CloudError::Api { fault, .. } => fault.is_transient(),
        // A provider that is boxd itself, as in tests and unmanaged use.
        CloudError::Timeout { .. } | CloudError::Transport { .. } => true,
        CloudError::Rpc { code, .. } => code == "Unavailable",
        _ => false,
    }
}

impl VmFleet {
    /// Commit only against the allocation and revision that authorized the
    /// request. Even a no-change reply must pass this fence before use.
    pub(crate) fn record_model_revision(&self, before: &MachineView, next: u64) -> bool {
        use crate::managed::model::{revision, same_allocation, REVISION};
        let mut machines = self.machines.lock();
        let Some(entry) = machines.get_mut(&before.agent) else {
            return false;
        };
        if entry.owner != before.owner
            || !entry.state.is_awake()
            || !same_allocation(&entry.machine, &before.machine)
            || !matches!((revision(&entry.machine), revision(&before.machine)),
                (Ok(current), Ok(expected)) if current == expected && next >= current)
        {
            return false;
        }
        entry
            .machine
            .labels
            .insert(REVISION.into(), next.to_string());
        true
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
                    self.record_model_revision(before, new);
                }
            }
        }
    }
}
