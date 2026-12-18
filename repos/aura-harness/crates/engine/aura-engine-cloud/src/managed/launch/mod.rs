//! The client side of `/v1/cloud/launches` (`docs/cloud-boot/`): start a
//! launch, advance it through the server phases, confirm it ready, cancel
//! it. The only launch path: an API that does not answer launch protocol
//! 1 ([`ManagedProvider::require_launches`]) fails the launch with
//! `SERVICE_NOT_READY`, and no `/v1/cloud/vms` launch request is made.
//!
//! The client draws the node token, sends its hash at start and the token
//! with each advance, so a lost reply loses nothing: the next advance
//! carries on from the launch record. Every failure is the server's
//! [`LaunchFailure`], shown as written.

mod client;
mod lifecycle;
mod model_check;
pub(crate) mod probe;
mod receipt;
pub(crate) mod register;
mod request;
mod sync;

pub(crate) use receipt::check_plan;

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use aura_config::BoxdToken;
use aura_launch::wire::messages::{self, Prerequisite};
use aura_launch::wire::{
    AdvanceRequest, LaunchState, LaunchView, NodeToken, Phase, PlanAccess, ReadyRequest,
    StartRequest, LAUNCH_PROTOCOL,
};
use uuid::Uuid;

use super::bootstrap::GENERATION;
use super::{CloudResult, MachineInfo, ManagedProvider};
use crate::provider::BootstrappedAgent;
use crate::CloudError;

/// The most advances one launch makes: a 5-minute boot polled every 2 s,
/// plus every other phase and a cleanup.
pub(super) const MAX_ADVANCES: u32 = 240;
/// Requests in a row the API may not answer before the launch is given up
/// for now (it stays recorded, and the next start finds it).
const MAX_UNANSWERED: u32 = 3;
/// The longest wait between advances the client honours.
pub(super) const MAX_WAIT: Duration = Duration::from_secs(60);

/// A launch this client started: what cancel and ready need.
#[derive(Clone)]
pub(crate) struct Launched {
    pub(super) id: Uuid,
    pub(super) token: NodeToken,
    /// The machine's `aura.generation`, so a cancel for an earlier machine
    /// of the same name never reaches this launch.
    pub(super) generation: String,
    /// Whether its agent's first turn reached the model
    /// ([`ManagedProvider::needs_model_check`]).
    pub(super) model_checked: bool,
}

/// The launches of this provider, by machine name.
pub(crate) type LaunchedMachines = parking_lot::Mutex<HashMap<String, Launched>>;

impl ManagedProvider {
    /// Check the API serves [`LAUNCH_PROTOCOL`] before a launch. Only that
    /// answer is kept: an API that is not ready, or did not answer, is
    /// asked again on the next launch.
    ///
    /// # Errors
    /// `SERVICE_NOT_READY` ([`Prerequisite::LaunchProtocol`]) when the API
    /// has no launches (404) or serves another protocol; `API_UNREACHABLE`
    /// in [`Phase::Preflight`] when it did not answer.
    pub(crate) async fn require_launches(&self) -> CloudResult<()> {
        if self.launches_served.load(Ordering::Acquire) {
            return Ok(());
        }
        match self.capabilities().await {
            Ok(Some(served)) if served.launch_protocol == LAUNCH_PROTOCOL => {
                self.launches_served.store(true, Ordering::Release);
                Ok(())
            }
            Ok(_) => Err(CloudError::Launch(Box::new(messages::service_not_ready(
                &Prerequisite::LaunchProtocol,
            )))),
            Err(error) if is_unanswered(&error) => Err(unreachable(Phase::Preflight)),
            Err(error) => Err(error),
        }
    }

    /// Run the server phases of a launch for `agent` and return its
    /// machine, claimed with this client's token.
    ///
    /// # Errors
    /// The server's [`LaunchFailure`] as [`CloudError::Launch`], or
    /// [`CloudError::Launch`] with `API_UNREACHABLE` when the API stopped
    /// answering mid-way.
    pub(crate) async fn launch(
        &self,
        name: &str,
        agent: &str,
        owner: &str,
        install: &str,
        plan: Option<PlanAccess>,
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
        let started = self.start_launch(&start).await?;
        let advance = AdvanceRequest {
            protocol: LAUNCH_PROTOCOL,
            node_token: token.clone(),
            plan,
        };
        let view = self.advance_until_settled(started, &advance).await?;
        let slot = receipt::validate(&view, name, agent, owner, install, &token)?;
        let generation = slot
            .machine
            .labels
            .get(GENERATION)
            .cloned()
            .unwrap_or_default();
        self.launched.lock().insert(
            slot.machine.name.clone(),
            Launched {
                id: view.id,
                token,
                generation,
                model_checked: false,
            },
        );
        Ok(slot)
    }

    /// Start, retrying a start the API did not answer with the same key,
    /// so at most one launch is made.
    async fn start_launch(&self, start: &StartRequest) -> CloudResult<LaunchView> {
        let mut unanswered = 0;
        loop {
            match self.launch_call(request::Call::Start, start).await {
                Err(error) if is_unanswered(&error) && unanswered + 1 < MAX_UNANSWERED => {
                    unanswered += 1;
                }
                Err(error) if is_unanswered(&error) => return Err(unreachable(Phase::Reserve)),
                other => return other,
            }
        }
    }

    /// Advance until the server phases end. A failed launch is its failure.
    async fn advance_until_settled(
        &self,
        mut view: LaunchView,
        advance: &AdvanceRequest,
    ) -> CloudResult<LaunchView> {
        let mut unanswered = 0;
        for _ in 0..MAX_ADVANCES {
            match view.state {
                LaunchState::ReadyServer | LaunchState::Ready => return Ok(view),
                LaunchState::Running | LaunchState::Pending | LaunchState::CleanupPending => {}
                _ => return Err(failed(view)),
            }
            let wait = Duration::from_secs(u64::from(view.retry_after.unwrap_or(0)));
            tokio::time::sleep(wait.min(MAX_WAIT)).await;
            tracing::debug!(phase = %view.phase, state = ?view.state, "advancing the launch");
            match self
                .launch_call(request::Call::Advance(view.id), advance)
                .await
            {
                Ok(next) => {
                    unanswered = 0;
                    view = next;
                }
                Err(error) if is_unanswered(&error) && unanswered + 1 < MAX_UNANSWERED => {
                    unanswered += 1;
                }
                Err(error) if is_unanswered(&error) => return Err(unreachable(view.phase)),
                Err(error) => return Err(error),
            }
        }
        Err(unreachable(view.phase))
    }

    /// Tell the API the client phases are done, for a machine this client
    /// launched; nothing for any other. `commit` is the one its workspace was seeded at.
    pub(crate) async fn launch_ready(
        &self,
        machine: &MachineInfo,
        commit: &str,
    ) -> CloudResult<()> {
        let Some(launched) = self.launched.lock().get(&machine.name).cloned() else {
            return Ok(());
        };
        let ready = ReadyRequest {
            protocol: LAUNCH_PROTOCOL,
            commit: commit.to_owned(),
        };
        let view = self
            .launch_call(request::Call::Ready(launched.id), &ready)
            .await?;
        if view.state != LaunchState::Ready {
            tracing::warn!(state = ?view.state, "the API did not record the launch ready");
        }
        Ok(())
    }

    /// Undo a machine this client launched: its launch is cancelled and
    /// advanced until cleanup confirms it gone. `None` for any other
    /// machine, including an earlier launch of the same name (another
    /// generation), which nothing cancels.
    pub(crate) async fn cancel_launched(&self, machine: &MachineInfo) -> Option<CloudResult<()>> {
        let launched = self
            .launched
            .lock()
            .get(&machine.name)
            .filter(|launched| machine.labels.get(GENERATION) == Some(&launched.generation))
            .cloned()?;
        Some(self.cancel_launch(&machine.name, &launched).await)
    }

    /// Cancel until the launch is `failed`, which after a cancel means
    /// cleaned: the machine and its reservation are confirmed gone.
    pub(super) async fn cancel_launch(&self, name: &str, launched: &Launched) -> CloudResult<()> {
        let advance = AdvanceRequest {
            protocol: LAUNCH_PROTOCOL,
            node_token: launched.token.clone(),
            plan: None,
        };
        let mut view = self
            .launch_call(request::Call::Cancel(launched.id), &())
            .await?;
        for _ in 0..MAX_ADVANCES {
            let call = match view.state {
                LaunchState::Failed | LaunchState::Refused => {
                    let mut machines = self.launched.lock();
                    // A newer launch of the same name stays tracked.
                    if machines
                        .get(name)
                        .is_some_and(|kept| kept.id == launched.id)
                    {
                        machines.remove(name);
                    }
                    return Ok(());
                }
                // Another request held the launch: ask again.
                LaunchState::ReadyServer | LaunchState::Ready | LaunchState::Sleeping => {
                    request::Call::Cancel(launched.id)
                }
                _ => request::Call::Advance(launched.id),
            };
            let wait = Duration::from_secs(u64::from(view.retry_after.unwrap_or(1)));
            tokio::time::sleep(wait.min(MAX_WAIT)).await;
            view = match call {
                request::Call::Advance(_) => self.launch_call(call, &advance).await?,
                _ => self.launch_call(call, &()).await?,
            };
        }
        Err(failed(view))
    }
}

/// A launch that stopped short of ready: its failure, or one saying so.
pub(super) fn failed(view: LaunchView) -> CloudError {
    let failure = view
        .failure
        .unwrap_or_else(|| messages::api_unreachable(view.phase).for_launch(view.id));
    CloudError::Launch(Box::new(failure.with_cleanup(view.cleanup)))
}

fn unreachable(phase: Phase) -> CloudError {
    CloudError::Launch(Box::new(messages::api_unreachable(phase)))
}

/// A request the API did not answer, which may have taken effect.
fn is_unanswered(error: &CloudError) -> bool {
    matches!(
        error,
        CloudError::Timeout { .. } | CloudError::Transport { .. }
    )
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
