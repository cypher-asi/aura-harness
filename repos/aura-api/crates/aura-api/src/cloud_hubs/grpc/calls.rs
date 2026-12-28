//! [`Boxd`] for [`GrpcBoxd`], mirroring the harness's boxd client.

use std::collections::BTreeMap;
use std::time::Duration;

use async_trait::async_trait;

use super::allocation::Allocation;
use super::wire::{self, StartCall};
use super::{proto, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    validate_runner_secret, Boxd, BoxdError, Capture, ExecOut, ManagedPlan, NewHubVm, Vm,
    CALL_TIMEOUT, CREATE_TIMEOUT,
};

// Leave time for rollback if the proxy is unavailable late in bootstrap.
const PROXY_TIMEOUT: Duration = Duration::from_secs(5);

impl GrpcBoxd {
    pub(super) async fn create_raw(
        &self,
        request: proto::CreateVmRequest,
    ) -> Result<proto::CreateVmResponse, BoxdError> {
        self.unary(
            "CreateVm",
            &self.home(),
            request,
            CREATE_TIMEOUT,
            |mut c, r| async move { c.create_vm(r).await },
        )
        .await
    }

    // Only after a rejected CI-created scratch VM, never a user request.
    pub(super) async fn report_key_kind(&self) {
        let metadata = self
            .unary(
                "ListApiKeys",
                &self.home(),
                proto::ListApiKeysRequest {},
                CALL_TIMEOUT,
                |mut client, request| async move { client.list_api_keys(request).await },
            )
            .await;
        let kind = match metadata {
            Ok(keys) => self.tokens.key_kind(&keys.keys),
            Err(_) => "unavailable",
        };
        tracing::warn!(kind, "image staging credential metadata");
    }

    /// `GetVm` within `timeout`: boxd's answer, `None` when it has no
    /// such machine (or won't say to this key).
    pub(super) async fn get_raw(
        &self,
        name: &str,
        timeout: Duration,
    ) -> Result<Option<proto::GetVmResponse>, BoxdError> {
        let request = proto::GetVmRequest {
            vm_id: name.to_string(),
        };
        let answer = self
            .unary(
                "GetVm",
                &self.endpoint_of(name),
                request,
                timeout,
                |mut c, r| async move { c.get_vm(r).await },
            )
            .await;
        match answer {
            Ok(vm) => {
                self.remember(&vm.name, &vm.region);
                Ok(Some(vm))
            }
            Err(BoxdError::NotFound { .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// A machine-addressed call that answers nothing worth keeping:
    /// `StartVm`, `WakeVm`.
    async fn wake_or_start(&self, name: &str, how: StartCall) -> Result<(), BoxdError> {
        let endpoint = self.endpoint_of(name);
        let vm_id = name.to_string();
        match how {
            StartCall::Nothing => Ok(()),
            StartCall::Start => self
                .unary(
                    "StartVm",
                    &endpoint,
                    proto::StartVmRequest { vm_id },
                    CALL_TIMEOUT,
                    |mut c, r| async move { c.start_vm(r).await },
                )
                .await
                .map(|_| ()),
            StartCall::Wake => self
                .unary(
                    "WakeVm",
                    &endpoint,
                    proto::WakeVmRequest { vm_id },
                    CALL_TIMEOUT,
                    |mut c, r| async move { c.wake_vm(r).await },
                )
                .await
                .map(|_| ()),
        }
    }
}

fn snapshot_request(pin: &Capture, org: String) -> proto::GetSnapshotRequest {
    proto::GetSnapshotRequest {
        name: pin.id.clone(),
        org,
    }
}

fn snapshot_ready(pin: &Capture, info: &proto::SnapshotInfo) -> Result<bool, BoxdError> {
    if pin.version == 1
        && !pin.id.trim().is_empty()
        && info.snapshot_id == pin.id
        && info.name == pin.name
        && info.failed_version == 0
        && !info.archived
    {
        match (info.status.as_str(), info.version) {
            ("ready", 1) => return Ok(true),
            ("pending", 0) => return Ok(false),
            _ => (),
        }
    }
    Err(BoxdError::Failed {
        op: "GetSnapshot",
        why: "capture unavailable or replaced".into(),
    })
}

// Subscription plans report a zero balance. Operator-managed accounts
// can be negative and still have access. Neither proves depletion.
fn depleted(reply: &proto::GetOrgBillingResponse) -> Option<bool> {
    (reply.billing_mode == "credits" && !reply.comped).then_some(reply.balance_micro <= 0)
}

#[async_trait]
impl Boxd for GrpcBoxd {
    async fn credits_depleted(&self) -> Option<bool> {
        let request = proto::GetOrgBillingRequest {
            org: self.org().await.ok()?,
        };
        let reply = self
            .unary(
                "GetOrgBilling",
                &self.home(),
                request,
                Duration::from_secs(3),
                |mut c, r| async move { c.get_org_billing(r).await },
            )
            .await
            .ok()?;
        depleted(&reply)
    }

    async fn machine_limit_reached(&self) -> Option<bool> {
        let request = proto::GetOrgMachineLimitRequest {
            org_id: self.org().await.ok()?,
        };
        let reply = self
            .unary(
                "GetOrgMachineLimit",
                &self.home(),
                request,
                Duration::from_secs(3),
                |mut c, r| async move { c.get_org_machine_limit(r).await },
            )
            .await
            .ok()?;
        (reply.max_vms > 0).then_some(reply.vm_count >= reply.max_vms)
    }

    async fn get(&self, name: &str) -> Result<Option<Vm>, BoxdError> {
        Ok(self.get_raw(name, CALL_TIMEOUT).await?.map(wire::vm_from))
    }

    async fn list(&self, labels: &[(&str, &str)]) -> Result<Vec<Vm>, BoxdError> {
        let request = proto::ListVmsRequest {
            org: self.org().await?,
            label_selector: wire::label_selector(labels),
            ..Default::default()
        };
        let answer = self
            .unary(
                "ListVms",
                &self.home(),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.list_vms(r).await },
            )
            .await?;
        for vm in &answer.vms {
            self.remember(&vm.name, &vm.region);
        }
        Ok(answer.vms.into_iter().map(wire::vm_from).collect())
    }

    async fn create(&self, vm: &NewHubVm) -> Result<Vm, BoxdError> {
        self.allocate(vm, Allocation::Legacy)
            .await
            .map(wire::vm_from)
    }

    async fn pin_node_port(&self, id: &str) -> Result<(), BoxdError> {
        self.unary(
            "SetProxyPort",
            &self.endpoint_of(id),
            proto::SetProxyPortRequest {
                vm: id.into(),
                port: "8080".into(),
                ..Default::default()
            },
            PROXY_TIMEOUT,
            |mut c, r| async move { c.set_proxy_port(r).await },
        )
        .await?;
        Ok(())
    }

    async fn disable_node_challenge(&self, id: &str) -> Result<(), BoxdError> {
        self.unary(
            "SetBotProtection",
            &self.endpoint_of(id),
            proto::SetBotProtectionRequest {
                vm_id: id.into(),
                enabled: false,
                mode: "off".into(),
            },
            PROXY_TIMEOUT,
            |mut c, r| async move { c.set_bot_protection(r).await },
        )
        .await?;
        Ok(())
    }

    async fn retain_claimed(&self, id: &str) -> Result<(), BoxdError> {
        self.take_fresh(id);
        let request = proto::SetDeleteAfterRequest {
            vm_id: id.into(),
            ..Default::default()
        };
        let reply = self
            .unary(
                "SetDeleteAfter",
                &self.endpoint_of(id),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.set_delete_after(r).await },
            )
            .await?;
        if reply.delete_at_ms != 0 {
            return Err(BoxdError::Failed {
                op: "SetDeleteAfter",
                why: "timer still armed".into(),
            });
        }
        Ok(())
    }

    async fn build_machine(
        &self,
        vm: &NewHubVm,
        snapshot: Option<&Capture>,
    ) -> Result<(Vm, String), BoxdError> {
        let made = self.allocate(vm, Allocation::Image(snapshot)).await?;
        self.remember_instance("CreateVm", made)
    }

    async fn capture(&self, id: &str, name: &str) -> Result<Capture, BoxdError> {
        let request = proto::CreateSnapshotRequest {
            vm: id.into(),
            name: name.into(),
        };
        let reply = self
            .unary(
                "CreateSnapshot",
                &self.endpoint_of(id),
                request,
                CREATE_TIMEOUT,
                |mut c, r| async move { c.create_snapshot(r).await },
            )
            .await?;
        if reply.name != name
            || reply.version != 1
            || reply.snapshot_id.trim().is_empty()
            || reply.paused_automations != 0
        {
            return Err(BoxdError::Failed {
                op: "CreateSnapshot",
                why: "unexpected capture identity or automations".into(),
            });
        }
        Ok(Capture {
            id: reply.snapshot_id,
            name: reply.name,
            version: reply.version,
        })
    }

    async fn ready(&self, pin: &Capture) -> Result<bool, BoxdError> {
        let request = snapshot_request(pin, self.org().await?);
        let reply = self
            .unary(
                "GetSnapshot",
                &self.home(),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.get_snapshot(r).await },
            )
            .await?;
        let info = reply
            .snapshot
            .ok_or(BoxdError::NotFound { op: "GetSnapshot" })?;
        snapshot_ready(pin, &info)
    }

    async fn create_runner(
        &self,
        vm: &NewHubVm,
        secret: &str,
        snapshot: &str,
    ) -> Result<(Vm, String), BoxdError> {
        let made = self
            .allocate(vm, Allocation::Runner { secret, snapshot })
            .await?;
        self.remember_instance("CreateVm", made)
    }

    async fn runner_instance(&self, name: &str) -> Result<(Vm, String), BoxdError> {
        let machine = self
            .get_raw(name, CALL_TIMEOUT)
            .await?
            .ok_or(BoxdError::NotFound { op: "GetVm" })?;
        self.remember_instance("GetVm", machine)
    }

    async fn set_runner_secret(&self, secret: &str, value: &str) -> Result<(), BoxdError> {
        validate_runner_secret(secret, value)?;
        let request = wire::runner_secret_request(&self.org().await?, secret, value);
        self.write_secret(request).await
    }

    async fn set_plan_secret(
        &self,
        plan: ManagedPlan,
        name: &str,
        value: &str,
    ) -> Result<(), BoxdError> {
        self.write_plan(plan, name, value)
            .await
            .map_err(BoxdError::redact_secret)
    }

    async fn attach_plan_secret(&self, id: &str, name: &str) -> Result<(), BoxdError> {
        self.attach_plan(id, name)
            .await
            .map_err(BoxdError::redact_secret)
    }

    async fn switch_plan(
        &self,
        id: &str,
        expected: &BTreeMap<String, String>,
        labels: &BTreeMap<String, String>,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<(), BoxdError> {
        self.replace_plan(id, expected, labels, old, new)
            .await
            .map_err(BoxdError::redact_secret)
    }

    async fn remove_plan_secret(&self, name: &str) -> Result<(), BoxdError> {
        self.remove_plan(name)
            .await
            .map_err(BoxdError::redact_secret)
    }

    async fn start(&self, name: &str) -> Result<(), BoxdError> {
        let vm = self
            .get_raw(name, CALL_TIMEOUT)
            .await?
            .ok_or(BoxdError::NotFound { op: "StartVm" })?;
        self.wake_or_start(name, wire::start_call(&vm.status)).await
    }

    async fn hibernate(&self, name: &str) -> Result<(), BoxdError> {
        let request = proto::HibernateVmRequest {
            vm_id: name.to_string(),
        };
        self.unary(
            "HibernateVm",
            &self.endpoint_of(name),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.hibernate_vm(r).await },
        )
        .await
        .map(|_| ())
    }

    async fn destroy(&self, name: &str) -> Result<(), BoxdError> {
        self.take_fresh(name);
        let request = proto::DestroyVmRequest {
            vm_id: name.to_string(),
        };
        let answer = self
            .unary(
                "DestroyVm",
                &self.endpoint_of(name),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.destroy_vm(r).await },
            )
            .await;
        match answer {
            Ok(_) | Err(BoxdError::NotFound { .. }) => Ok(()),
            Err(err) => Err(err),
        }
    }

    async fn exec(
        &self,
        name: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        timeout: Duration,
    ) -> Result<ExecOut, BoxdError> {
        self.exec_command(name, command, stdin.as_deref(), timeout)
            .await
    }
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod runner_tests;

#[cfg(test)]
mod billing_tests {
    use super::{depleted, proto};

    #[test]
    fn only_metered_credit_accounts_can_confirm_depletion() {
        for (mode, comped, balance, expected) in [
            ("credits", false, -10, Some(true)),
            ("credits", false, 0, Some(true)),
            ("credits", false, 1, Some(false)),
            ("credits", true, -10, None),
            ("stripe", false, 0, None),
            ("", false, 0, None),
        ] {
            let reply = proto::GetOrgBillingResponse {
                billing_mode: mode.into(),
                comped,
                balance_micro: balance,
                ..Default::default()
            };
            assert_eq!(depleted(&reply), expected);
        }
    }
}
