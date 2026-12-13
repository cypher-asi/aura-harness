//! Each step of making a hub ([`Step`]), run once per call by
//! [`super::run`]. Every step is safe to run again: it finds what an
//! earlier run of it made.

use super::boxd::{
    Boxd, BoxdError, ExecOut, NewHubVm, Vm, VmStatus, LABEL_ROLE, LABEL_USER, ROLE_HUB,
};
use super::making::{key_name, Making, Step};
use super::{scripts, CloudHubs, Owner, HUB_KEY_LIFETIME, HUB_SIZE};
use crate::config::{is_sha256, Secret};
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
    /// Run `making`'s current step once.
    pub(super) async fn step(&self, making: &mut Making, owner: &Owner<'_>) -> StepResult {
        match making.step {
            Step::Machine => self.find_or_create(making, owner).await,
            Step::Running => self.await_running(making, owner).await,
            Step::Build => self.start_build(making).await,
            Step::BuildWait => self.await_build(making).await,
            Step::Checks => self.check(making, owner).await,
            Step::Key => self.give_key(making).await,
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

    async fn find_or_create(&self, making: &Making, owner: &Owner<'_>) -> StepResult {
        let user = owner.tenant.user_id.to_string();
        if let Some(vm) = self.boxd.get(&making.machine).await? {
            return labelled_for(&vm, &user).map(|()| Flow::Next);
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
        match self.boxd.create(&vm).await {
            Ok(_) | Err(BoxdError::AlreadyExists { .. }) => Ok(Flow::Next),
            Err(error) => Err(error.into()),
        }
    }

    async fn await_running(&self, making: &Making, owner: &Owner<'_>) -> StepResult {
        let vm = self.hub_vm(making).await?;
        match vm.status {
            VmStatus::Running => {
                hub_refusal(&vm, &owner.tenant.user_id.to_string())?;
                Ok(Flow::Next)
            }
            VmStatus::Stopped => {
                self.boxd.start(&making.machine).await?;
                Ok(Flow::Wait)
            }
            VmStatus::Starting | VmStatus::Other(_) => Ok(Flow::Wait),
        }
    }

    async fn start_build(&self, making: &mut Making) -> StepResult {
        let sha256 = match &making.sha256 {
            Some(sha) => sha.clone(),
            None => self.build_sha256().await?,
        };
        making.sha256 = Some(sha256.clone());
        let job = scripts::setup_job(&self.build.url, &sha256).ok_or_else(|| {
            StepError::Fatal("the hub build's URL or sha256 isn't plain".to_string())
        })?;
        self.run_ok(&making.machine, &job, None, "starting the hub's setup")
            .await
    }

    async fn await_build(&self, making: &Making) -> StepResult {
        let status = self
            .run(
                &making.machine,
                &scripts::setup_status(),
                None,
                "reading the setup",
            )
            .await?;
        match scripts::JobStatus::parse(&status.stdout_text()) {
            scripts::JobStatus::Running => Ok(Flow::Wait),
            scripts::JobStatus::Ended { code: 0, .. } => Ok(Flow::Next),
            scripts::JobStatus::Ended { code, log } => Err(StepError::Fatal(format!(
                "installing the hub's build and service exited with {code}: {log}"
            ))),
            scripts::JobStatus::Lost => Ok(Flow::Back(Step::Build)),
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

    /// Mint the hub's own key, check the fence with it, hand it over, then
    /// delete every other key of its name. All in one call: the key's
    /// secret is never stored, so a later call starts this step again.
    /// The key before stays until the new one is handed over, so a
    /// rotation that stops leaves the hub with a working key.
    async fn give_key(&self, making: &mut Making) -> StepResult {
        let name = key_name(&making.machine);
        let minted = self.boxd.mint_key(&name, HUB_KEY_LIFETIME).await?;
        let handed = self.fence_and_hand_over(making, &minted.secret).await;
        if handed.is_err() {
            if let Err(error) = self.boxd.delete_key(&minted.id).await {
                tracing::warn!(%error, machine = %making.machine, "deleting a hub key not handed over");
            }
            return handed;
        }
        making.key_minted_at_ms = Some(self.now());
        for old in self.boxd.keys_named(&name).await? {
            if old.id != minted.id {
                self.boxd.delete_key(&old.id).await?;
            }
        }
        handed
    }

    async fn fence_and_hand_over(&self, making: &Making, key: &Secret) -> StepResult {
        check_fence(self.boxd.as_key(key).as_ref(), &making.machine).await?;
        let stdin = Some(key.expose().as_bytes().to_vec());
        self.run_ok(
            &making.machine,
            &scripts::key_file(),
            stdin,
            "writing the hub's key",
        )
        .await?;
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

    pub(super) async fn build_sha256(&self) -> Result<String, StepError> {
        if let Some(sha) = &self.build.sha256 {
            return Ok(sha.clone());
        }
        super::run::fetch_sha256(&self.build.url).await
    }

    async fn run(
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

    async fn run_ok(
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
        "the hub's machine is shared with the org, so the hub's own key would reach it"
    } else if vm.domain.is_empty() {
        return Err(StepError::Transient(
            "the hub's machine has no domain yet".to_string(),
        ));
    } else {
        return Ok(());
    };
    Err(StepError::Fatal(refusal.to_string()))
}

/// The fence: with the hub's own key, `GetVm` finds nothing or is
/// refused, `ListVms` doesn't list the machine, and `Exec` is refused.
/// Anything that reaches it is a breach; an answer that is neither is an
/// error, never a pass.
pub(super) async fn check_fence(key: &dyn Boxd, machine: &str) -> Result<(), StepError> {
    let breach = |how: &str| {
        StepError::Fatal(format!(
            "the hub's own boxd key reaches its machine ({how}); it would be root on the hub. \
             Not handed over"
        ))
    };
    match key.get(machine).await {
        Ok(None) => {}
        Ok(Some(_)) => return Err(breach("GetVm finds it")),
        Err(error) if error.is_out_of_reach() => {}
        Err(error) => return Err(error.into()),
    }
    if key.list(&[]).await?.iter().any(|vm| vm.name == machine) {
        return Err(breach("ListVms lists it"));
    }
    match key.exec(machine, "true", None, QUICK).await {
        Ok(_) => Err(breach("Exec runs on it")),
        Err(error) if error.is_out_of_reach() => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// The JWK `aura hub key` prints (`{"jwk":..,"jkt":..}`, or the JWK).
fn parse_jwk(raw: &str) -> Result<Jwk, StepError> {
    let bad = || StepError::Fatal("the hub's public key isn't an Ed25519 JWK".to_string());
    let value: serde_json::Value = serde_json::from_str(raw.trim()).map_err(|_| bad())?;
    let jwk = value.get("jwk").cloned().unwrap_or(value);
    serde_json::from_value(jwk).map_err(|_| bad())
}

/// Whether `text` holds a sha256 as its first word.
pub(super) fn first_sha256(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?.to_ascii_lowercase();
    is_sha256(&word).then_some(word)
}
