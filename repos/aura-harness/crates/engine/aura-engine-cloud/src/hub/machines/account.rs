//! The signed-in account's cloud machines, listed for the user, and one
//! with no agent on it destroyed by name at their request
//! (`/cloud machines`, `/cloud destroy-machine <name>`).
//!
//! A machine can hold one of the account's slots after its agent is gone,
//! and nothing else frees it: `/cloud destroy` needs the machine's agent,
//! and the orphan sweep ([`crate::fleet::VmFleet::sweep_orphans`]) skips
//! managed fleets on purpose, since this app's placements are not a full
//! list of the account's slots. That stays as it is.
//!
//! ## Invariants
//!
//! - Only an explicit request destroys a machine, and only the one it
//!   names. Nothing here runs on a timer or at start.
//! - A machine is destroyed only when all of these hold, checked by
//!   [`check_agentless`] right before the request:
//!   - a ZID owner is signed in;
//!   - the name is one of that owner's slots;
//!   - the account's own session lists it;
//!   - it has no agent recorded on it (`aura.agent` absent or empty);
//!   - this app holds it for nothing: no fleet entry, placement (live or
//!     offline) or renewed machine claim names it;
//!   - no placement transfer is under way.
//! - Requests go through the managed provider with the session's own
//!   ZID token; no token is read, formatted or logged here.
//!
//! ## Failure modes
//!
//! A refusal sends no destroy request and says why. A failed list or
//! destroy returns the API's error and changes nothing here.

use std::collections::HashSet;
use std::sync::Arc;

use crate::managed::account::account_slot;
use crate::managed::ManagedProvider;
use crate::names::{LABEL_AGENT, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineStatus};
use crate::{CloudError, CloudResult};

use super::super::CloudHub;

/// One of the signed-in account's cloud machines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountMachine {
    /// Its name, `aura-vm-…`
    pub name: String,
    /// Its state, as the API reports it
    pub status: MachineStatus,
    /// The agent recorded on it (hex), when one is
    pub agent: Option<String>,
    /// Its role label (`agent`, `kept`, `queue-runner`, …), when it has one
    pub role: Option<String>,
    /// Whether this app holds it: an agent's, a placement's or a claimed
    /// runner's or build provider's machine
    pub held_here: bool,
}

impl AccountMachine {
    fn new(machine: MachineInfo, held: &HashSet<String>) -> Self {
        let agent = (machine.labels.get(LABEL_AGENT))
            .filter(|agent| !agent.trim().is_empty())
            .cloned();
        Self {
            held_here: held.contains(&machine.name),
            role: machine.labels.get(LABEL_ROLE).cloned(),
            agent,
            status: machine.status,
            name: machine.name,
        }
    }

    /// Whether `/cloud destroy-machine` may destroy it: no agent is
    /// recorded on it and this app doesn't hold it.
    #[must_use]
    pub const fn may_destroy(&self) -> bool {
        self.agent.is_none() && !self.held_here
    }
}

/// Why a machine isn't destroyed by name.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    /// No ZID owner is signed in
    SignedOut,
    /// The name is not one of the signed-in owner's slots
    NotYours,
    /// The account's session doesn't list it
    NotListed,
    /// An agent is recorded on it (hex)
    HasAgent(String),
    /// This app holds it
    HeldHere,
    /// A placement transfer is under way
    Moving,
}

impl Refusal {
    fn into_error(self, name: &str) -> CloudError {
        let busy = |state: String| CloudError::BadState {
            machine: name.to_string(),
            state,
            op: "destroy it by name (only an account machine with no agent on it can be)",
        };
        match self {
            Self::SignedOut => CloudError::declined(
                aura_launch::wire::Phase::Authorize,
                aura_launch::wire::Code::SignInRequired,
                aura_launch::wire::Next::SignIn,
                aura_config::ZID_REQUIRED_NOTICE,
            ),
            Self::NotYours => busy("not one of the signed-in account's machines".into()),
            Self::NotListed => CloudError::NotInAccount {
                machine: name.to_string(),
            },
            Self::HasAgent(agent) => {
                let short: String = agent.chars().take(8).collect();
                busy(format!("the machine of agent {short}"))
            }
            Self::HeldHere => busy("in use by this app".into()),
            Self::Moving => busy("busy: an agent is moving between machines".into()),
        }
    }
}

/// Whether `name` may be asked for at all: a slot of the signed-in
/// owner whose slot 0 is `base`.
fn check_name(name: &str, base: Option<&str>) -> Result<(), Refusal> {
    let base = base.ok_or(Refusal::SignedOut)?;
    if account_slot(base, name) {
        Ok(())
    } else {
        Err(Refusal::NotYours)
    }
}

/// Whether `name` may be destroyed, given the account machines `listed`
/// and whether a placement transfer is `moving`.
fn check_agentless(
    name: &str,
    base: Option<&str>,
    listed: &[AccountMachine],
    moving: bool,
) -> Result<(), Refusal> {
    check_name(name, base)?;
    if moving {
        return Err(Refusal::Moving);
    }
    let machine = (listed.iter())
        .find(|machine| machine.name == name)
        .ok_or(Refusal::NotListed)?;
    if let Some(agent) = &machine.agent {
        return Err(Refusal::HasAgent(agent.clone()));
    }
    if machine.held_here {
        return Err(Refusal::HeldHere);
    }
    Ok(())
}

impl CloudHub {
    /// The signed-in account's cloud machines, as its session lists them.
    ///
    /// # Errors
    ///
    /// Without the aura-api fleet or a ZID sign-in, or when the list fails.
    pub async fn account_machines(&self) -> CloudResult<Vec<AccountMachine>> {
        let provider = self.account_provider()?;
        if provider.account_base().is_none() {
            return Err(Refusal::SignedOut.into_error(""));
        }
        let listed = provider.account_vms().await?;
        // Read after the list, which is the slow part, so it is current.
        let held = self.held_machines();
        Ok(listed
            .into_iter()
            .map(|machine| AccountMachine::new(machine, &held))
            .collect())
    }

    /// Destroy account machine `name`, at the user's request, when it has
    /// no agent on it ([`check_agentless`]); its slot is free after.
    ///
    /// # Errors
    ///
    /// A refusal, with why, before any destroy request; or the API's error.
    pub async fn destroy_agentless_machine(&self, name: &str) -> CloudResult<()> {
        let provider = self.account_provider()?;
        let base = provider.account_base();
        check_name(name, base.as_deref()).map_err(|refusal| refusal.into_error(name))?;
        let listed = self.account_machines().await?;
        check_agentless(name, base.as_deref(), &listed, self.transfer_under_way())
            .map_err(|refusal| refusal.into_error(name))?;
        provider.destroy_account_vm(name).await?;
        tracing::info!(machine = %name, "destroyed an account machine with no agent at the user's request");
        Ok(())
    }

    fn account_provider(&self) -> CloudResult<&Arc<ManagedProvider>> {
        // Only the signed-in Aura API fleet lists an account's machines.
        self.managed
            .as_ref()
            .ok_or(CloudError::NotOnManaged("account machines"))
    }

    /// The machines this app holds: its fleet's, its placements' (live
    /// and offline) and its renewed machine claims'.
    fn held_machines(&self) -> HashSet<String> {
        let mut held: HashSet<String> = (self.fleet.views().into_iter())
            .map(|view| view.machine.name)
            .collect();
        {
            let placements = self.placements.lock();
            let placed = placements
                .agents
                .values()
                .chain(placements.offline.values());
            held.extend(placed.map(|agent| agent.machine.clone()));
        }
        held.extend(self.fleet.claimed_machine_names());
        held
    }

    /// Whether any agent's placement transfer holds its gate now.
    fn transfer_under_way(&self) -> bool {
        (self.transfers.lock().values()).any(|gate| gate.try_lock().is_err())
    }
}

#[cfg(test)]
mod tests;
