//! Private plan access on fresh restores and claimed machines.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::{locked, proto, wire, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    validate_plan_field, validate_plan_switch, BoxdError, ManagedPlan, CALL_TIMEOUT,
};

type Labels = BTreeMap<String, String>;

const SCOPE: &str = "private-unattached";
const UPDATE: &str = "UpdateMachineSpec";
pub(super) const RESTORE_SECS: u64 = 600;

fn set_request(org: String, plan: ManagedPlan, name: &str, value: &str) -> proto::SetVarRequest {
    let host = match plan {
        ManagedPlan::Claude => "api.anthropic.com",
        ManagedPlan::Chatgpt => "chatgpt.com",
        ManagedPlan::Grok => "cli-chat-proxy.grok.com",
    };
    proto::SetVarRequest {
        org,
        kind: "secret".into(),
        name: name.into(),
        value: value.into(),
        scope: SCOPE.into(),
        domains: vec![host.into()],
        replace_in: vec!["headers".into()],
    }
}

fn remove_request(org: String, name: &str) -> proto::RemoveVarRequest {
    proto::RemoveVarRequest {
        org,
        kind: "secret".into(),
        name: name.into(),
        scope: SCOPE.into(),
    }
}

fn refused() -> BoxdError {
    BoxdError::Failed {
        op: UPDATE,
        why: "could not verify private plan attachment".into(),
    }
}

fn checked_spec<'a>(
    vm: &'a proto::GetVmResponse,
    id: &str,
    secrets: &[&str],
) -> Result<&'a proto::MachineSpec, BoxdError> {
    let spec = vm.spec.as_ref().ok_or_else(refused)?;
    if vm.vm_id != id
        || vm.name.is_empty()
        || vm.name == id
        || id.is_empty()
        || !wire::private_access(vm, spec, secrets)
        || !spec.isolated
        || !spec.assign_to.is_empty()
        || !spec.packages.is_empty()
        || !vm.requirements.is_empty()
        || !vm.packages.is_empty()
    {
        return Err(refused());
    }
    Ok(spec)
}

fn patch_request(
    vm: &proto::GetVmResponse,
    id: &str,
    name: &str,
) -> Result<proto::UpdateMachineSpecRequest, BoxdError> {
    let spec = checked_spec(vm, id, &[])?;
    if vm.delete_at_ms <= 0 || vm.created_spec.as_ref().is_some_and(|s| s != spec) {
        return Err(refused());
    }
    update_request(id, spec, &serde_json::json!({ "secrets": [name] }))
}

fn switch_request(
    vm: &proto::GetVmResponse,
    id: &str,
    expected: &Labels,
    labels: &Labels,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<proto::UpdateMachineSpecRequest, BoxdError> {
    validate_plan_switch(id, expected, labels, old, new)?;
    let spec = checked_spec(vm, id, old.as_slice())?;
    if vm.delete_at_ms != 0
        || vm.labels != spec.labels
        || spec.labels.len() != expected.len()
        || expected
            .iter()
            .any(|(key, value)| spec.labels.get(key) != Some(value))
    {
        return Err(refused());
    }
    // JSON Merge Patch leaves omitted keys intact; null removes a label.
    let mut changes = serde_json::Map::new();
    for key in expected.keys() {
        if !labels.contains_key(key) {
            changes.insert(key.clone(), serde_json::Value::Null);
        }
    }
    for (key, value) in labels {
        if expected.get(key) != Some(value) {
            changes.insert(key.clone(), serde_json::Value::String(value.clone()));
        }
    }
    update_request(
        id,
        spec,
        &serde_json::json!({ "labels": changes, "secrets": new.as_slice() }),
    )
}

fn update_request(
    id: &str,
    spec: &proto::MachineSpec,
    patch: &serde_json::Value,
) -> Result<proto::UpdateMachineSpecRequest, BoxdError> {
    // CAS the complete verified spec, including any previous plan name.
    let mut expected = serde_json::json!({
        "version": spec.version, "isolated": spec.isolated,
        "size": spec.size, "labels": spec.labels, "egress": spec.egress,
    });
    if let Some(base) = &spec.base {
        let Some(proto::machine_spec_base::Kind::Snapshot(snapshot)) = &base.kind else {
            return Err(refused());
        };
        expected["base"] = serde_json::json!({ "snapshot": snapshot });
    }
    if !spec.secrets.is_empty() {
        expected["secrets"] = serde_json::json!(spec.secrets);
    }
    Ok(proto::UpdateMachineSpecRequest {
        vm: id.into(),
        patch: patch.to_string(),
        expected_spec: expected.to_string(),
        ..Default::default()
    })
}

fn verify_update(
    before: &proto::GetVmResponse,
    after: &proto::GetVmResponse,
    reply: &proto::UpdateMachineSpecResponse,
    new: Option<&str>,
    labels: Option<&Labels>,
) -> Result<(), BoxdError> {
    let spec = checked_spec(after, &before.vm_id, new.as_slice())?;
    let mut expected = before.spec.clone().ok_or_else(refused)?;
    expected.secrets = new.into_iter().map(String::from).collect();
    if let Some(labels) = labels {
        expected.labels = labels.clone().into_iter().collect();
        if after.delete_at_ms != 0 || after.labels != expected.labels {
            return Err(refused());
        }
    } else if after.delete_at_ms <= 0 || before.labels != after.labels {
        return Err(refused());
    }
    if !reply.applied
        || reply.rebooted
        || reply.reboot_required
        || !reply.resize_error.is_empty()
        || reply.spec.as_ref().is_some_and(|s| s != &expected)
        || spec != &expected
        || before.name != after.name
    {
        return Err(refused());
    }
    Ok(())
}

impl GrpcBoxd {
    // Only a verified restore receipt grants eligibility. A lookup by name
    // or ID (including a later lookup of a claimed VM) never grants it.
    pub(super) fn record_restore(&self, id: &str) {
        let now = Instant::now();
        let mut fresh = locked(&self.shared.fresh);
        fresh.retain(|_, expires| *expires > now);
        fresh.insert(id.into(), now + Duration::from_secs(RESTORE_SECS));
    }

    pub(super) fn take_fresh(&self, id: &str) -> bool {
        locked(&self.shared.fresh)
            .remove(id)
            .is_some_and(|expires| expires > Instant::now())
    }

    pub(super) async fn write_plan(
        &self,
        plan: ManagedPlan,
        name: &str,
        value: &str,
    ) -> Result<(), BoxdError> {
        validate_plan_field("SetVar", name)?;
        validate_plan_field("SetVar", value)?;
        let request = set_request(self.org().await?, plan, name, value);
        self.write_secret(request).await
    }

    pub(super) async fn write_secret(
        &self,
        request: proto::SetVarRequest,
    ) -> Result<(), BoxdError> {
        self.unary(
            "SetVar",
            &self.home(),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.set_var(r).await },
        )
        .await?;
        Ok(())
    }

    pub(super) async fn attach_plan(&self, id: &str, name: &str) -> Result<(), BoxdError> {
        validate_plan_field(UPDATE, name)?;
        if !self.take_fresh(id) {
            return Err(refused());
        }
        let before = self.get_raw(id, CALL_TIMEOUT).await?.ok_or_else(refused)?;
        let request = patch_request(&before, id, name)?;
        self.apply_plan(&before, request, Some(name), None).await
    }

    pub(super) async fn replace_plan(
        &self,
        id: &str,
        expected: &Labels,
        labels: &Labels,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<(), BoxdError> {
        let before = self.get_raw(id, CALL_TIMEOUT).await?.ok_or_else(refused)?;
        let request = switch_request(&before, id, expected, labels, old, new)?;
        self.apply_plan(&before, request, new, Some(labels)).await
    }

    async fn apply_plan(
        &self,
        before: &proto::GetVmResponse,
        request: proto::UpdateMachineSpecRequest,
        new: Option<&str>,
        labels: Option<&Labels>,
    ) -> Result<(), BoxdError> {
        let id = &before.vm_id;
        let reply = self
            .unary(
                UPDATE,
                &self.endpoint_of(id),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.update_machine_spec(r).await },
            )
            .await?;
        let after = self.get_raw(id, CALL_TIMEOUT).await?.ok_or_else(refused)?;
        verify_update(before, &after, &reply, new, labels)
    }

    pub(super) async fn remove_plan(&self, name: &str) -> Result<(), BoxdError> {
        validate_plan_field("RemoveVar", name)?;
        let result = self
            .unary(
                "RemoveVar",
                &self.home(),
                remove_request(self.org().await?, name),
                CALL_TIMEOUT,
                |mut c, r| async move { c.remove_var(r).await },
            )
            .await;
        match result {
            Ok(_) | Err(BoxdError::NotFound { .. }) => Ok(()),
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
