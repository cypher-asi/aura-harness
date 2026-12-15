//! [`Boxd`] for [`GrpcBoxd`], mirroring the harness's boxd client.

use std::time::{Duration, Instant};

use async_trait::async_trait;

use super::wire::{self, StartCall};
use super::{proto, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    validate_runner, validate_runner_secret, Boxd, BoxdError, Capture, ExecOut, ManagedPlan,
    NewHubVm, Vm, CALL_TIMEOUT, CREATE_TIMEOUT,
};

// Leave time for rollback if the proxy is unavailable late in bootstrap.
const PROXY_TIMEOUT: Duration = Duration::from_secs(5);

impl GrpcBoxd {
    /// Exec addresses the ID directly, so cache its region independently
    /// of where a later machine with the same name may be placed.
    fn remember_runner(
        &self,
        op: &'static str,
        mut machine: proto::GetVmResponse,
    ) -> Result<(Vm, String), BoxdError> {
        let id = std::mem::take(&mut machine.vm_id);
        if id.is_empty() || id.trim() != id || id == machine.name {
            return Err(BoxdError::Failed {
                op,
                why: "boxd did not identify the runner instance".into(),
            });
        }
        self.remember(&machine.name, &machine.region);
        self.remember(&id, &machine.region);
        Ok((wire::vm_from(machine), id))
    }

    async fn create_raw(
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
    async fn report_key_kind(&self) {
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

// Some servers omit the readback in CreateVm. Only the provider ID
// returned by that create is authoritative; never recover by name.
fn allocation_id<'a>(
    answer: &'a proto::CreateVmResponse,
    name: &str,
) -> Result<&'a str, BoxdError> {
    let id = answer.vm_id.as_str();
    if id.is_empty()
        || id.trim() != id
        || id == name
        || (!answer.name.is_empty() && answer.name != name)
        || answer.paused_automations != 0
    {
        return Err(BoxdError::Failed {
            op: "CreateVm",
            why: "invalid allocation identity".into(),
        });
    }
    Ok(id)
}

fn build_machine_request(
    vm: &NewHubVm,
    org: &str,
    snapshot: Option<&Capture>,
) -> proto::CreateVmRequest {
    let base = snapshot.map(|pin| proto::MachineSpecBase {
        kind: Some(proto::machine_spec_base::Kind::Snapshot(pin.id.clone())),
    });
    let mut request = wire::private_machine(vm, org, base, Vec::new());
    request.delete_after_secs = Some(super::plan::RESTORE_SECS);
    request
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

#[async_trait]
impl Boxd for GrpcBoxd {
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
        let started = Instant::now();
        let request = wire::create_vm_request(vm, &self.org().await?);
        let answer = self.create_raw(request).await?;
        if let Some(made) = answer.machine {
            self.remember(&made.name, &made.region);
            return Ok(wire::vm_from(made));
        }
        // An answer without the machine: read it back, in what is left of
        // the create's time.
        let left = CREATE_TIMEOUT
            .saturating_sub(started.elapsed())
            .max(Duration::from_secs(1));
        self.get_raw(&vm.name, left)
            .await?
            .map(wire::vm_from)
            .ok_or_else(|| BoxdError::Failed {
                op: "CreateVm",
                why: "boxd created no machine it can read back".into(),
            })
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
        let request = build_machine_request(vm, &self.org().await?, snapshot);
        let answer = self.create_raw(request).await?;
        let id = allocation_id(&answer, &vm.name)?;
        if let Some(machine) = &answer.machine {
            if machine.vm_id != id || machine.name != vm.name {
                return Err(BoxdError::Failed {
                    op: "CreateVm",
                    why: "conflicting allocation identity".into(),
                });
            }
            self.remember(id, &machine.region);
        }
        let current = self
            .get_raw(id, CALL_TIMEOUT)
            .await?
            .ok_or(BoxdError::NotFound { op: "GetVm" })?;
        let result = wire::checked_image(&answer, current, &vm.name);
        match result {
            Ok(made) => {
                let instance = self.remember_runner("CreateVm", made)?;
                if snapshot.is_some() {
                    self.record_restore(id);
                }
                Ok(instance)
            }
            Err(error) => {
                // Only this fresh create's ID, never a lookup by name.
                let absent =
                    self.destroy(id).await.is_ok() && matches!(self.get(id).await, Ok(None));
                tracing::warn!(absent, "rejected image allocation cleanup");
                if snapshot.is_none() {
                    self.report_key_kind().await;
                }
                Err(error)
            }
        }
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
        validate_runner(vm, secret, snapshot)?;
        let request = wire::create_runner_request(vm, &self.org().await?, secret, snapshot);
        let answer = self.create_raw(request).await?;
        let made = wire::created_runner(answer, &vm.name, secret)?;
        self.remember_runner("CreateVm", made)
    }

    async fn runner_instance(&self, name: &str) -> Result<(Vm, String), BoxdError> {
        let machine = self
            .get_raw(name, CALL_TIMEOUT)
            .await?
            .ok_or(BoxdError::NotFound { op: "GetVm" })?;
        self.remember_runner("GetVm", machine)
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
