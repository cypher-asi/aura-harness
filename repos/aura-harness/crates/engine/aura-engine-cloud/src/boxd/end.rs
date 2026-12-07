//! A machine's end: destroyed (`DestroyVm`), or renamed (`RenameVm`) and
//! labeled (`UpdateVmLabels`) to be kept for recovery.

use std::collections::BTreeMap;

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::CloudResult;
use crate::proto;

impl BoxdProvider {
    /// [`crate::VmProvider::destroy`].
    pub(super) async fn destroy_machine(&self, machine: &str) -> CloudResult<()> {
        let request = proto::DestroyVmRequest {
            vm_id: machine.to_string(),
        };
        match self
            .unary(
                "DestroyVm",
                &self.endpoint_of(machine),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.destroy_vm(r).await },
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if err.is_not_found() => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// [`crate::VmProvider::rename`]; the machine's endpoint is known by
    /// its new name too.
    pub(super) async fn rename_machine(&self, machine: &str, new_name: &str) -> CloudResult<()> {
        let endpoint = self.endpoint_of(machine);
        let request = proto::RenameVmRequest {
            vm_id: machine.to_string(),
            new_name: new_name.to_string(),
        };
        self.unary(
            "RenameVm",
            &endpoint,
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.rename_vm(r).await },
        )
        .await?;
        self.machine_endpoints
            .lock()
            .insert(new_name.to_string(), endpoint);
        Ok(())
    }

    /// [`crate::VmProvider::set_labels`].
    pub(super) async fn label_machine(
        &self,
        machine: &str,
        set: &BTreeMap<String, String>,
    ) -> CloudResult<()> {
        let request = proto::UpdateVmLabelsRequest {
            vm: machine.to_string(),
            set: set.clone().into_iter().collect(),
            remove: Vec::new(),
            replace_all: false,
        };
        self.unary(
            "UpdateVmLabels",
            &self.endpoint_of(machine),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.update_vm_labels(r).await },
        )
        .await
        .map(|_| ())
    }
}
