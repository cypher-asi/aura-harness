//! [`Boxd`] for [`GrpcBoxd`]: one boxd call per method (two for
//! `start`), as the harness's boxd client makes them.

use std::time::{Duration, Instant};

use async_trait::async_trait;

use super::wire::{self, StartCall};
use super::{proto, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    validate_runner, validate_runner_secret, Boxd, BoxdError, ExecOut, NewHubVm, Vm, CALL_TIMEOUT,
    CREATE_TIMEOUT,
};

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

    /// `GetVm` within `timeout`: boxd's answer, `None` when it has no
    /// such machine (or won't say to this key).
    async fn get_raw(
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
        self.unary(
            "SetVar",
            &self.home(),
            request,
            CALL_TIMEOUT,
            |mut c, r| async move { c.set_var(r).await },
        )
        .await
        .map(|_| ())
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
