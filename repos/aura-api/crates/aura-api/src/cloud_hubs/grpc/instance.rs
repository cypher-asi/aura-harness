use super::{proto, wire, GrpcBoxd};
use crate::cloud_hubs::boxd::{BoxdError, Vm};
impl GrpcBoxd {
    /// Exec addresses the ID directly, so cache its region independently
    /// of where a later machine with the same name may be placed.
    pub(super) fn remember_instance(
        &self,
        op: &'static str,
        mut machine: proto::GetVmResponse,
    ) -> Result<(Vm, String), BoxdError> {
        let id = std::mem::take(&mut machine.vm_id);
        if id.is_empty() || id.trim() != id || id == machine.name {
            return Err(BoxdError::Failed {
                op,
                why: "boxd did not identify the machine instance".into(),
            });
        }
        self.remember(&machine.name, &machine.region);
        self.remember(&id, &machine.region);
        Ok((wire::vm_from(machine), id))
    }
}
