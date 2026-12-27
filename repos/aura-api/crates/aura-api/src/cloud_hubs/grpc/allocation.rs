//! Every new machine goes through one CreateVm and one binding check.
//! Only a legacy fleet request can use a name without an allocation ID.
use super::{plan::RESTORE_SECS, proto, wire, GrpcBoxd};
use crate::cloud_hubs::boxd::{
    validate_runner, Boxd, BoxdError, Capture, NewHubVm, CALL_TIMEOUT, CREATE_TIMEOUT,
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum Allocation<'a> {
    Legacy,
    /// A timed publisher scratch VM, or a verified hub or agent image.
    Image(Option<&'a Capture>),
    Runner {
        secret: &'a str,
        snapshot: &'a str,
    },
}

impl Allocation<'_> {
    pub(super) fn request(self, vm: &NewHubVm, org: &str) -> proto::CreateVmRequest {
        let (base, secret, timer) = match self {
            Self::Legacy => (None, None, None),
            Self::Runner { secret, snapshot } => (Some(snapshot), Some(secret), None),
            Self::Image(snapshot) => (
                snapshot.map(|pin| pin.id.as_str()),
                None,
                Some(RESTORE_SECS),
            ),
        };
        let mut request = wire::private_machine(vm, org, base, secret);
        request.delete_after_secs = timer;
        request
    }

    /// Pin only an ID from this create. A runner must also carry its
    /// original machine spec, including the one requested GitHub secret.
    pub(super) fn pin<'a>(
        self,
        answer: &'a proto::CreateVmResponse,
        vm: &NewHubVm,
    ) -> Result<Option<&'a str>, BoxdError> {
        let invalid = || BoxdError::Failed {
            op: "CreateVm",
            why: "invalid allocation identity".into(),
        };
        let mut id = answer.vm_id.as_str();
        if let Self::Runner { secret, .. } = self {
            let made = answer.machine.as_ref().ok_or_else(invalid)?;
            wire::check_machine(made, vm, &[secret], true)?;
            if id.is_empty() {
                id = &made.vm_id;
            }
        }
        if !answer.name.is_empty() && answer.name != vm.name {
            return Err(invalid());
        }
        if matches!(self, Self::Legacy) && id.is_empty() {
            return Ok(None);
        }
        if id.is_empty()
            || id.trim() != id
            || id == vm.name
            || answer.paused_automations != 0
            || answer
                .machine
                .as_ref()
                .is_some_and(|m| m.vm_id != id || m.name != vm.name)
        {
            return Err(invalid());
        }
        Ok(Some(id))
    }

    pub(super) fn check(
        self,
        current: &proto::GetVmResponse,
        receipt: Option<&proto::GetVmResponse>,
        id: Option<&str>,
        vm: &NewHubVm,
    ) -> Result<(), BoxdError> {
        if id.is_some_and(|id| current.vm_id != id)
            || receipt.is_some_and(|made| {
                !made.isolated
                    || !made.org.is_empty()
                    || !made.org_id.is_empty()
                    || !made.networks.is_empty()
                    || made.labels != current.labels
                    || made
                        .spec
                        .as_ref()
                        .is_some_and(|spec| current.spec.as_ref() != Some(spec))
            })
        {
            return Err(BoxdError::Failed {
                op: "CreateVm",
                why: "conflicting allocation readback".into(),
            });
        }
        match self {
            Self::Legacy => wire::check_machine(current, vm, &[], false),
            Self::Image(_) => wire::check_machine(current, vm, &[], true),
            Self::Runner { secret, .. } => wire::check_machine(current, vm, &[secret], true),
        }
    }
}

impl GrpcBoxd {
    async fn read_allocation(
        &self,
        kind: Allocation<'_>,
        id: &str,
        started: Instant,
    ) -> Result<proto::GetVmResponse, BoxdError> {
        let (limit, missing) = match kind {
            Allocation::Legacy => (
                CREATE_TIMEOUT
                    .saturating_sub(started.elapsed())
                    .max(Duration::from_secs(1)),
                BoxdError::Failed {
                    op: "CreateVm",
                    why: "boxd created no machine it can read back".into(),
                },
            ),
            _ => (CALL_TIMEOUT, BoxdError::NotFound { op: "GetVm" }),
        };
        self.get_raw(id, limit).await?.ok_or(missing)
    }

    pub(super) async fn allocate(
        &self,
        vm: &NewHubVm,
        kind: Allocation<'_>,
    ) -> Result<proto::GetVmResponse, BoxdError> {
        if let Allocation::Runner { secret, snapshot } = kind {
            validate_runner(vm, secret, snapshot)?;
        }
        let started = Instant::now();
        let request = kind.request(vm, &self.org().await?);
        let mut answer = self.create_raw(request).await?;
        let pin = kind.pin(&answer, vm)?.map(str::to_owned);
        let id = pin.as_deref();
        if let (Some(id), Some(machine)) = (id, &answer.machine) {
            self.remember(id, &machine.region);
        }
        // Older Ensure calls may rely on the embedded machine alone.
        // A managed machine always has a fresh, ID-addressed readback.
        let current = if matches!(kind, Allocation::Legacy) {
            answer.machine.take()
        } else {
            None
        };
        let current = match current {
            Some(machine) => machine,
            None => {
                self.read_allocation(kind, id.unwrap_or(&vm.name), started)
                    .await?
            }
        };
        if let Err(error) = kind.check(&current, answer.machine.as_ref(), id, vm) {
            // Only timed image creates allow immediate rollback. Never
            // destroy a machine found by name or touch an existing runner.
            if let (Allocation::Image(snapshot), Some(id)) = (kind, id) {
                let absent =
                    self.destroy(id).await.is_ok() && matches!(self.get(id).await, Ok(None));
                tracing::warn!(absent, "rejected image allocation cleanup");
                if snapshot.is_none() {
                    self.report_key_kind().await;
                }
            }
            return Err(error);
        }
        self.remember(&current.name, &current.region);
        if let Allocation::Image(Some(_)) = kind {
            self.record_restore(&current.vm_id);
        }
        Ok(current)
    }
}
