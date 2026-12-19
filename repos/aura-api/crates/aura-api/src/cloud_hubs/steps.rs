//! Each step of making a hub ([`Step`]), run once per call by
//! [`super::run`]. Every step is safe to run again: it finds what an
//! earlier run of it made.

use super::boxd::{
    BoxdError, BuildSnapshot, ExecOut, NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER, ROLE_HUB,
};
use super::making::{Making, Step};
use super::{scripts, CloudHubs, Owner, HUB_SIZE};
use crate::hub_auth::{AuditEvent, Grant, Jwk};
use crate::hubs::{HubKind, HubRecord, HubState, Registration};
use std::collections::BTreeMap;
use std::time::Duration;

/// Limit on a quick command on the hub's machine.
const QUICK: Duration = Duration::from_secs(20);

/// What a step came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Flow {
    /// Done: go on to the next step.
    Next,
    /// Not yet: poll again later.
    Wait,
    /// Go back to this step.
    Back(Step),
}

/// Why a step didn't finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StepError {
    /// Worth another try on a later poll.
    Transient(String),
    /// For good: the attempt fails and is cleaned up.
    Fatal(String),
}

impl From<BoxdError> for StepError {
    fn from(error: BoxdError) -> Self {
        if error.is_transient() {
            Self::Transient(error.to_string())
        } else {
            Self::Fatal(error.to_string())
        }
    }
}

impl From<aura_db::DbError> for StepError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Transient(format!("the database: {error}"))
    }
}

type StepResult = Result<Flow, StepError>;

impl CloudHubs {
    /// Run `making`'s current step once; a machine not made yet is
    /// restored from `release`, the release CI published.
    pub(super) async fn step(
        &self,
        making: &mut Making,
        owner: &Owner<'_>,
        release: &BuildSnapshot,
    ) -> StepResult {
        match making.step {
            Step::Machine => self.find_or_create(making, owner, release).await,
            Step::Running => self.await_running(making, owner).await,
            Step::Build => self.start_build(making).await,
            Step::BuildWait => self.await_build(making).await,
            Step::Checks => self.check(making, owner).await,
            Step::Key => self.tell_machine(making).await,
            Step::Grant => self.grant(making, owner).await,
            Step::Start => {
                self.run_ok(
                    &making.machine,
                    &scripts::restart(),
                    None,
                    "restarting the hub",
                )
                .await
            }
            Step::Done => Ok(Flow::Next),
        }
    }

    /// The user's hub machine, else a new one restored from `release`'s
    /// snapshot. Either way boxd's restore timer is disarmed, so a
    /// request cut off after the create is finished by the next one.
    async fn find_or_create(
        &self,
        making: &mut Making,
        owner: &Owner<'_>,
        release: &BuildSnapshot,
    ) -> StepResult {
        let user = owner.tenant.user_id.to_string();
        if let Some(vm) = self.boxd.get(&making.machine).await? {
            labelled_for(&vm, &user)?;
            let (_, id) = self.boxd.runner_instance(&making.machine).await?;
            self.boxd.retain_claimed(&id).await?;
            return Ok(Flow::Next);
        }
        let labelled = self
            .boxd
            .list(&[(LABEL_ROLE, ROLE_HUB), (LABEL_USER, user.as_str())])
            .await?;
        if let Some(other) = labelled.iter().find(|vm| vm.name != making.machine) {
            return Err(StepError::Fatal(format!(
                "boxd already has a hub machine for you, {}; not making a second one",
                other.name
            )));
        }
        let vm = NewHubVm {
            name: making.machine.clone(),
            size: HUB_SIZE.to_string(),
            labels: BTreeMap::from([
                (LABEL_ROLE.to_string(), ROLE_HUB.to_string()),
                (LABEL_USER.to_string(), user),
            ]),
        };
        // The machine is what the attempt checks, so it names the release
        // it is restored from, even when a newer one was published since
        // the attempt started.
        making.take_release(release);
        match self.boxd.build_machine(&vm, Some(&release.snapshot)).await {
            Ok((made, id)) => {
                if made.name != vm.name || !made.isolated || made.shared || made.labels != vm.labels
                {
                    return Err(StepError::Fatal(
                        "boxd didn't make the hub's machine private, isolated and labelled as \
                         asked"
                            .to_string(),
                    ));
                }
                self.boxd.retain_claimed(&id).await?;
                Ok(Flow::Next)
            }
            Err(BoxdError::AlreadyExists { .. }) => Ok(Flow::Back(Step::Machine)),
            Err(error) => Err(error.into()),
        }
    }

    /// Wait until the hub's machine runs, starting or waking it. A woken
    /// hub then goes where [`Making::after_wake`] says.
    async fn await_running(&self, making: &mut Making, owner: &Owner<'_>) -> StepResult {
        let vm = self.hub_vm(making).await?;
        match vm.status {
            VmStatus::Running => {
                hub_refusal(&vm, &owner.tenant.user_id.to_string())?;
                making.asleep = false;
                Ok(making.after_wake.take().map_or(Flow::Next, Flow::Back))
            }
            VmStatus::Stopped => {
                self.boxd.start(&making.machine).await?;
                Ok(Flow::Wait)
            }
            VmStatus::Starting | VmStatus::Other(_) => Ok(Flow::Wait),
        }
    }

    async fn check(&self, making: &Making, owner: &Owner<'_>) -> StepResult {
        let out = self
            .boxd
            .exec(&making.machine, &scripts::checks(), None, QUICK)
            .await?;
        if !out.success() {
            return Err(StepError::Fatal(format!(
                "the hub failed its checks: {}",
                out.stdout_text().trim()
            )));
        }
        let vm = self.hub_vm(making).await?;
        hub_refusal(&vm, &owner.tenant.user_id.to_string())?;
        Ok(Flow::Next)
    }

    /// Tell the hub its machine's name. The hub gets no boxd key of its
    /// own (`aura-in-the-cloud.md` C34): boxd lets no API key mint one,
    /// and aura-api holds only its `BOXD_API_KEY`. A hub without one
    /// places no machines and says why where it would need one.
    async fn tell_machine(&self, making: &Making) -> StepResult {
        let name = Some(format!("{}\n", making.machine).into_bytes());
        self.run_ok(
            &making.machine,
            &scripts::machine_file(),
            name,
            "telling the hub its machine",
        )
        .await
    }

    async fn grant(&self, making: &mut Making, owner: &Owner<'_>) -> StepResult {
        let vm = self.hub_vm(making).await?;
        let hub_id = self.register(making, owner, &vm).await?;
        making.hub_id = Some(hub_id);
        let out = self
            .run(&making.machine, &scripts::hub_key(), None, "the hub's key")
            .await?;
        let jwk = parse_jwk(&out.stdout_text())?;
        let jkt = jwk
            .thumbprint()
            .map_err(|_| StepError::Fatal("the hub's key is not an Ed25519 key".to_string()))?;
        let now = self.now();
        let grant = Grant {
            hub_id,
            user: owner.caller.user.to_string(),
            public_key: jwk,
            jkt,
            scopes: crate::hub_auth::scopes::GRANTED
                .iter()
                .chain(
                    self.coordinator_slots
                        .then_some(&crate::hub_auth::scopes::COORDINATOR),
                )
                .map(ToString::to_string)
                .collect(),
            session_id: owner.caller.session_id.clone(),
            created_at_ms: now,
            expires_at_ms: now + crate::hub_auth::grants::GRANT_MS,
            revoked_at_ms: None,
        };
        owner.grants.put(owner.tenant, &grant).await?;
        owner.hub_auth.forget(hub_id);
        let event = AuditEvent {
            at_ms: now,
            event: "grant.created".to_string(),
            hub_id,
            session_id: owner.caller.session_id.clone(),
        };
        owner.grants.audit(owner.tenant, &event, true).await?;
        let granted = scripts::hub_granted(&hub_id.to_string(), &grant.user, &self.api_origin)
            .ok_or_else(|| StepError::Fatal("the grant's values aren't plain".to_string()))?;
        self.run_ok(&making.machine, &granted, None, "the hub keeping its grant")
            .await
    }

    /// The hub's `hubs` row: the one already naming its machine, else a
    /// new one, `activating`. A live hub elsewhere is never replaced,
    /// except the user's own desktop's (a local hub moving to the cloud).
    async fn register(
        &self,
        making: &Making,
        owner: &Owner<'_>,
        vm: &Vm,
    ) -> Result<aura_db::Uuid, StepError> {
        let now = self.now();
        let current = owner.hubs.get(owner.tenant).await?;
        if let Some(row) = current.as_ref().filter(|row| {
            row.registration.machine.as_deref() == Some(making.machine.as_str())
                && row.registration.state != HubState::Retired
        }) {
            return Ok(row.hub_id);
        }
        if let Some(row) = current.as_ref() {
            if row.registration.kind == HubKind::Cloud && crate::hubs::is_live(row, now) {
                return Err(StepError::Fatal(
                    "another cloud hub of yours is live; destroy it first".to_string(),
                ));
            }
        }
        let registration = Registration {
            kind: HubKind::Cloud,
            state: HubState::Activating,
            device_id: None,
            machine: Some(making.machine.clone()),
            region: Some(vm.region.clone()).filter(|r| !r.is_empty()),
            domain: Some(vm.domain.clone()),
            wire_version: 0,
            public_key: None,
            session_id: owner.caller.session_id.clone(),
        };
        crate::hubs::check(&registration)
            .map_err(|why| StepError::Fatal(format!("the hub's registration: {why}")))?;
        let record = HubRecord {
            hub_id: aura_db::Uuid::now_v7(),
            registration,
            created_at_ms: now,
            last_seen_at_ms: now,
        };
        owner.hubs.put(owner.tenant, &record).await?;
        Ok(record.hub_id)
    }

    async fn hub_vm(&self, making: &Making) -> Result<Vm, StepError> {
        self.boxd.get(&making.machine).await?.ok_or_else(|| {
            StepError::Fatal(format!(
                "boxd no longer lists the hub's machine {}",
                making.machine
            ))
        })
    }

    pub(super) async fn run(
        &self,
        machine: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        what: &str,
    ) -> Result<ExecOut, StepError> {
        let out = self.boxd.exec(machine, command, stdin, QUICK).await?;
        if out.success() {
            Ok(out)
        } else {
            Err(StepError::Fatal(format!(
                "{what} on {machine} exited with {}: {}",
                out.exit_code,
                out.tail()
            )))
        }
    }

    pub(super) async fn run_ok(
        &self,
        machine: &str,
        command: &str,
        stdin: Option<Vec<u8>>,
        what: &str,
    ) -> StepResult {
        self.run(machine, command, stdin, what)
            .await
            .map(|_| Flow::Next)
    }
}

/// A machine of the hub's name must be labelled as this user's hub.
fn labelled_for(vm: &Vm, user: &str) -> Result<(), StepError> {
    if vm.has_label(LABEL_ROLE, ROLE_HUB) && vm.has_label(LABEL_USER, user) {
        Ok(())
    } else {
        Err(StepError::Fatal(format!(
            "boxd has a machine called {} that isn't labelled as your hub; not taking it",
            vm.name
        )))
    }
}

/// Why boxd's view of the hub's machine isn't a cloud hub's, if it isn't.
fn hub_refusal(vm: &Vm, user: &str) -> Result<(), StepError> {
    labelled_for(vm, user)?;
    let refusal = if !vm.isolated {
        "the hub's machine is not isolated, so it carries a boxd credential"
    } else if vm.shared {
        "the hub's machine is shared with the org, so every org-kind key of the org would reach it"
    } else if vm.domain.is_empty() {
        return Err(StepError::Transient(
            "the hub's machine has no domain yet".to_string(),
        ));
    } else {
        return Ok(());
    };
    Err(StepError::Fatal(refusal.to_string()))
}

/// The JWK `aura hub key` prints (`{"jwk":..,"jkt":..}`, or the JWK).
fn parse_jwk(raw: &str) -> Result<Jwk, StepError> {
    let bad = || StepError::Fatal("the hub's public key isn't an Ed25519 JWK".to_string());
    let value: serde_json::Value = serde_json::from_str(raw.trim()).map_err(|_| bad())?;
    let jwk = value.get("jwk").cloned().unwrap_or(value);
    serde_json::from_value(jwk).map_err(|_| bad())
}
