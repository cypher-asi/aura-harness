//! The secrets a machine lists, in its spec: patched while it runs, so a
//! machine made before one of its owner's plan secrets existed can still
//! be given it.

use super::{BoxdProvider, CALL_TIMEOUT};
use crate::error::{CloudError, CloudResult};
use crate::proto;

/// The `UpdateMachineSpec` request making `machine` list `secrets`: the
/// whole list, since a list a patch sets replaces the machine's. It never
/// reboots: boxd hands new secrets to the machine's next exec sessions.
pub(super) fn secrets_request(
    machine: &str,
    secrets: &[String],
) -> proto::UpdateMachineSpecRequest {
    proto::UpdateMachineSpecRequest {
        vm: machine.to_string(),
        patch: serde_json::json!({ "secrets": secrets }).to_string(),
        ..Default::default()
    }
}

impl BoxdProvider {
    /// [`crate::VmProvider::remove_secret`]: remove an unattached secret;
    /// one that is gone is not an error.
    pub(super) async fn remove_unattached(&self, name: &str) -> CloudResult<()> {
        let org = self.secret_org().await?;
        let request = proto::RemoveVarRequest {
            org,
            kind: "secret".into(),
            name: name.to_string(),
            scope: "private-unattached".into(),
        };
        match self
            .unary(
                "RemoveVar",
                &self.home(),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.remove_var(r).await },
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(err) if err.is_not_found() => Ok(()),
            Err(err) => Err(err),
        }
    }

    /// [`crate::VmProvider::attach_secrets`]: read the machine's spec, and
    /// patch its secrets when `names` adds any.
    pub(super) async fn attach(&self, machine: &str, names: &[String]) -> CloudResult<Vec<String>> {
        let mut listed = self.listed_secrets(machine).await?;
        let before = listed.len();
        for name in names {
            if !listed.contains(name) {
                listed.push(name.clone());
            }
        }
        if listed.len() == before {
            return Ok(listed);
        }
        let added = listed.len() - before;
        let listed = self.write_secrets(machine, listed).await?;
        tracing::info!(%machine, added, "the machine lists its owner's new plan secrets");
        Ok(listed)
    }

    /// [`crate::VmProvider::detach_secrets`]: read the machine's spec, and
    /// patch its secrets when it lists any of `names`.
    pub(super) async fn detach(&self, machine: &str, names: &[String]) -> CloudResult<Vec<String>> {
        let mut listed = self.listed_secrets(machine).await?;
        let before = listed.len();
        listed.retain(|name| !names.contains(name));
        if listed.len() == before {
            return Ok(listed);
        }
        let removed = before - listed.len();
        let listed = self.write_secrets(machine, listed).await?;
        tracing::info!(%machine, removed, "the machine no longer lists secrets it mustn't have");
        Ok(listed)
    }

    /// The secrets `machine`'s spec lists.
    async fn listed_secrets(&self, machine: &str) -> CloudResult<Vec<String>> {
        let request = proto::GetVmRequest {
            vm_id: machine.to_string(),
        };
        let vm = self
            .unary(
                "GetVm",
                &self.endpoint_of(machine),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.get_vm(r).await },
            )
            .await?;
        let Some(spec) = vm.spec else {
            return Err(CloudError::InvalidResponse {
                op: "GetVm",
                message: format!("{machine} has no machine spec to list secrets in"),
            });
        };
        Ok(spec.secrets)
    }

    /// Make `machine`'s spec list exactly `listed`; what it lists after.
    async fn write_secrets(&self, machine: &str, listed: Vec<String>) -> CloudResult<Vec<String>> {
        let request = secrets_request(machine, &listed);
        let answer = self
            .unary(
                "UpdateMachineSpec",
                &self.endpoint_of(machine),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.update_machine_spec(r).await },
            )
            .await?;
        if !answer.applied {
            return Err(CloudError::InvalidResponse {
                op: "UpdateMachineSpec",
                message: format!("boxd didn't apply {machine}'s new secrets"),
            });
        }
        Ok(answer.spec.map_or(listed, |spec| spec.secrets))
    }
}
