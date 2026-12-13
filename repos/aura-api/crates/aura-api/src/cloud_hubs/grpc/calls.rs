//! [`Boxd`] for [`GrpcBoxd`]: one boxd call per method (two for
//! `start`), as the harness's boxd client makes them.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;

use super::wire::{self, StartCall};
use super::{proto, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    Boxd, BoxdError, ExecOut, KeyInfo, MintedKey, NewHubVm, Vm, CALL_TIMEOUT, CREATE_TIMEOUT,
};
use crate::config::Secret;

impl GrpcBoxd {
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
        let answer = self
            .unary(
                "CreateVm",
                &self.home(),
                request,
                CREATE_TIMEOUT,
                |mut c, r| async move { c.create_vm(r).await },
            )
            .await?;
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

    async fn mint_key(&self, name: &str, lifetime: Duration) -> Result<MintedKey, BoxdError> {
        let request = proto::CreateApiKeyRequest {
            name: name.to_string(),
            // At least a second: 0 would be a key that never expires.
            expires_in_secs: lifetime.as_secs().max(1),
            org: self.org().await?,
            kind: wire::ORG_KEY_KIND.to_string(),
        };
        let answer = self
            .unary(
                "CreateApiKey",
                &self.home(),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.create_api_key(r).await },
            )
            .await?;
        Ok(MintedKey {
            id: answer.id,
            secret: Secret::new(answer.api_key),
        })
    }

    async fn keys_named(&self, name: &str) -> Result<Vec<KeyInfo>, BoxdError> {
        let answer = self
            .unary(
                "ListApiKeys",
                &self.home(),
                proto::ListApiKeysRequest {},
                CALL_TIMEOUT,
                |mut c, r| async move { c.list_api_keys(r).await },
            )
            .await?;
        Ok(answer
            .keys
            .into_iter()
            .filter(|key| key.name == name)
            .map(|key| KeyInfo {
                id: key.id,
                name: key.name,
            })
            .collect())
    }

    async fn delete_key(&self, id: &str) -> Result<(), BoxdError> {
        let request = proto::DeleteApiKeyRequest { id: id.to_string() };
        let answer = self
            .unary(
                "DeleteApiKey",
                &self.home(),
                request,
                CALL_TIMEOUT,
                |mut c, r| async move { c.delete_api_key(r).await },
            )
            .await;
        match answer {
            Ok(_) | Err(BoxdError::NotFound { .. }) => Ok(()),
            Err(err) => Err(err),
        }
    }

    fn as_key(&self, key: &Secret) -> Arc<dyn Boxd> {
        Arc::new(self.with_key(key))
    }
}
