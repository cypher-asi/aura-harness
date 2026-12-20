use super::{MachineView, VmFleet};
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
        let Ok(Some(info)) = self.provider.get(&before.machine.name).await else {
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
