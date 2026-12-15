//! A machine's delete-after, set again from now (`SetDeleteAfter`): a
//! timer boxd enforces whatever state the machine is in.

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::CloudResult;
use crate::proto;

impl BoxdProvider {
    /// [`crate::VmProvider::set_delete_after`].
    pub(super) async fn delete_after(&self, machine: &str, secs: u64) -> CloudResult<()> {
        let request = proto::SetDeleteAfterRequest {
            vm_id: machine.to_string(),
            delete_after_secs: secs,
            delete_after_cron: String::new(),
        };
        self.unary(
            "SetDeleteAfter",
            &self.endpoint_of(machine),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.set_delete_after(r).await },
        )
        .await
        .map(|_| ())
    }
}
