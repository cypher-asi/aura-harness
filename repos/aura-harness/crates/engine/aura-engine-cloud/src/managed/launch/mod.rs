//! The client side of `/v1/cloud/launches` (`docs/cloud-boot/`): start a
//! launch, advance it through the server phases, confirm it ready, cancel
//! it. Only a missing or older protocol selects legacy `/v1/cloud/vms`.
//!
//! The client draws the node token, sends its hash at start and the token
//! with each advance, so a lost reply loses nothing: the next advance
//! carries on from the launch record. Server failures are shown as written.

mod driver;
mod lifecycle;
mod receipt;
mod reclaim;
mod request;

use request::Call;
use std::collections::HashMap;

use aura_config::BoxdToken;
use aura_launch::wire::{
    AdvanceRequest, LaunchState, NodeToken, Phase, PlanAccess, ReadyRequest, StartRequest,
    LAUNCH_PROTOCOL,
};
use uuid::Uuid;

use super::{CloudResult, MachineInfo, ManagedProvider};
use crate::boot::BootReporter;
use crate::provider::BootstrappedAgent;
use crate::CloudError;

/// A launch this client started: what cancel and ready need.
#[derive(Clone)]
pub(crate) struct Launched {
    pub(super) id: Uuid,
    pub(super) generation: String,
    pub(super) token: NodeToken,
}

/// The launches of this provider, by machine name.
pub(crate) type LaunchedMachines = parking_lot::Mutex<HashMap<String, Launched>>;

impl ManagedProvider {
    /// An outage is not evidence that the API needs one-shot bootstrap.
    pub(crate) async fn uses_launches(&self) -> CloudResult<bool> {
        self.launches_supported
            .get_or_try_init(|| async {
                Ok(self
                    .capabilities()
                    .await?
                    .is_some_and(|api| api.launch_protocol >= LAUNCH_PROTOCOL))
            })
            .await
            .copied()
    }

    /// Run the server phases of a launch for `agent` and return its
    /// machine, claimed with this client's token.
    ///
    /// # Errors
    /// The server's [`aura_launch::wire::LaunchFailure`] as [`CloudError::Launch`], or
    /// [`CloudError::Launch`] with `API_UNREACHABLE` when the API stopped
    /// answering mid-way.
    pub(crate) async fn launch(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        plan: Option<PlanAccess>,
        boot: &BootReporter,
    ) -> CloudResult<BootstrappedAgent> {
        let token = NodeToken::from_bytes(random_bytes());
        let start = StartRequest {
            protocol: LAUNCH_PROTOCOL,
            agent: agent.to_owned(),
            install: install.to_owned(),
            idempotency_key: format!("launch-{}", Uuid::new_v4().simple()),
            node_token_hash: token.hash(),
            plan: plan.as_ref().map(PlanAccess::choice),
        };
        tracing::info!(operation = "launch", "starting a cloud launch");
        let driver = self.driver(Some(boot));
        let started = driver.reserve(&start).await?;
        let advance = AdvanceRequest {
            protocol: LAUNCH_PROTOCOL,
            node_token: token.clone(),
            plan,
        };
        // An older server can return an existing, already ready machine by
        // member. Only Advance verifies that our token owns this launch.
        let view = driver.advance_launch(started, &advance).await?;
        let slot = receipt::validate(&view, name, agent, owner, install, &token)?;
        let generation = slot
            .machine
            .labels
            .get("aura.generation")
            .ok_or_else(|| super::invalid("launch"))?
            .clone();
        self.launched.lock().insert(
            slot.machine.name.clone(),
            Launched {
                id: view.id,
                token,
                generation,
            },
        );
        Ok(slot)
    }

    /// A deferred receipt must never act on a new occupant of the same name.
    fn receipt_launch(&self, machine: &MachineInfo) -> CloudResult<Option<Launched>> {
        let found = self.launched.lock().get(&machine.name).cloned();
        if found
            .as_ref()
            .is_some_and(|l| machine.labels.get("aura.generation") != Some(&l.generation))
        {
            return Err(CloudError::UnconfirmedBootstrap(
                "receipt no longer matches the launch".into(),
            ));
        }
        Ok(found)
    }

    fn forget_launch(&self, name: &str, id: Uuid) {
        self.launched
            .lock()
            .retain(|key, launch| key != name || launch.id != id);
    }

    /// Only legacy bootstrap may publish without a launch. A cancellation
    /// during the node probe may already have removed a modern receipt.
    pub(crate) async fn launch_ready(
        &self,
        machine: &MachineInfo,
        commit: &str,
    ) -> CloudResult<()> {
        let Some(launched) = self.receipt_launch(machine)? else {
            return if self.launches_supported.get() == Some(&false) {
                Ok(())
            } else {
                Err(CloudError::UnconfirmedBootstrap(
                    "launch was removed before confirmation".into(),
                ))
            };
        };
        let ready = ReadyRequest {
            protocol: LAUNCH_PROTOCOL,
            commit: commit.to_owned(),
        };
        let id = launched.id;
        // After lost acknowledgments, read back this exact launch once.
        let view = match self
            .driver(None)
            .drive(Call::Ready(id), &ready, Phase::Probe, None)
            .await
        {
            Err(CloudError::Launch(error))
                if error.code == aura_launch::wire::Code::ApiUnreachable =>
            {
                self.launch_call(Call::View(id), &()).await?
            }
            other => other?,
        };
        if view.state.is_terminal() {
            self.forget_launch(&machine.name, id);
        }
        if view.state != LaunchState::Ready {
            return Err(driver::failed(view));
        }
        receipt::bound(&view, machine)?;
        if self
            .receipt_launch(machine)?
            .is_none_or(|live| live.id != id)
        {
            return Err(CloudError::UnconfirmedBootstrap(
                "launch was replaced during confirmation".into(),
            ));
        }
        Ok(())
    }

    /// Only an untracked machine uses the old generation-bound cancel.
    pub(crate) async fn cancel_launched(&self, machine: &MachineInfo) -> Option<CloudResult<()>> {
        match self.receipt_launch(machine) {
            Ok(Some(launched)) => Some(self.cancel_launch(&machine.name, launched.id).await),
            Ok(None) => None,
            Err(error) => Some(Err(error)),
        }
    }

    /// Repeat DELETE itself. An advance while a different request holds
    /// the lease could otherwise create the machine we mean to cancel.
    async fn cancel_launch(&self, name: &str, id: Uuid) -> CloudResult<()> {
        let view = self
            .driver(None)
            .drive(Call::Cancel(id), &(), Phase::Cleanup, None)
            .await?;
        if !view.state.is_terminal() {
            return Err(driver::failed(view));
        }
        self.forget_launch(name, id);
        Ok(())
    }
}

/// 32 random bytes for the node token, from the OS through UUIDv4.
fn random_bytes() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes
}

/// The token as the fleet keeps it.
pub(crate) fn fleet_token(token: &NodeToken) -> BoxdToken {
    BoxdToken::new(token.reveal())
}

#[cfg(test)]
mod tests;
