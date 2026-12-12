//! The run's first step: naming who else reaches what the hub will hold,
//! and asking the user to confirm before anything is made
//! (`docs/aura-in-the-cloud.md` P6a, "Private and isolated, in the org
//! Aura already uses").
//!
//! ## Why
//!
//! - The org's other members reach every shared machine, and every
//!   machine the hub places is shared.
//! - A machine of the user's that isn't isolated holds an in-machine
//!   boxd token acting as the user, so it reaches the private hub
//!   machine too. boxd doesn't say who owns a shared machine, so a
//!   shared one that isn't isolated is named as possibly the user's.
//!
//! ## Invariants
//!
//! - The survey only reads (`Whoami`, `GetOrgMembers`, `ListVms`).
//!   Nothing is made, minted or written before the user confirms.
//! - With nothing to name, the run doesn't ask.

use async_trait::async_trait;

use super::run::Activation;
use super::{provider, ActivationError};
use crate::provider::VmProvider;
use crate::roster::{OrgMember, OrgRoster};

/// A machine in the org that isn't isolated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExposedMachine {
    /// Its name.
    pub name: String,
    /// Whether it is shared with the org. A private one is the user's
    /// own; boxd doesn't say whose a shared one is.
    pub shared: bool,
}

/// Who else reaches what the hub will hold, as the survey found it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exposure {
    /// The org's members other than the user.
    pub members: Vec<OrgMember>,
    /// The machines the user's key lists that aren't isolated.
    pub machines: Vec<ExposedMachine>,
}

impl Exposure {
    /// Whether there is nothing to name.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty() && self.machines.is_empty()
    }

    /// What the user is asked to confirm, one line each.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut lines = Vec::new();
        if !self.members.is_empty() {
            lines.push(
                "Others in your boxd org reach every machine your cloud hub places (they are \
                 all shared with the org):"
                    .to_string(),
            );
            lines.extend(self.members.iter().map(|m| format!("  - {}", m.describe())));
        }
        if !self.machines.is_empty() {
            lines.push(
                "Machines that aren't isolated hold a boxd token acting as their owner; one of \
                 yours reaches your cloud hub's own machine:"
                    .to_string(),
            );
            lines.extend(self.machines.iter().map(|m| {
                let whose = if m.shared {
                    "shared; yours or another member's"
                } else {
                    "private, yours"
                };
                format!("  - {} ({whose})", m.name)
            }));
        }
        lines.join("\n")
    }
}

/// Asks the user whether to go on, given what the survey named.
#[async_trait]
pub trait ConfirmExposure: Send + Sync {
    /// `Ok` to go on; `Err` with why not to stop the run.
    async fn confirm(&self, exposure: &Exposure) -> Result<(), String>;
}

/// Name the org's other members and the machines that aren't isolated,
/// with the device's own key. Reads only.
///
/// # Errors
///
/// [`ActivationError::Provider`] when boxd can't answer: the run stops
/// rather than going on without naming them.
pub async fn survey(
    device: &dyn VmProvider,
    roster: &dyn OrgRoster,
    hub_machine: &str,
) -> Result<Exposure, ActivationError> {
    let me = roster
        .caller()
        .await
        .map_err(provider(hub_machine, "Whoami"))?;
    let members = roster
        .org_members()
        .await
        .map_err(provider(hub_machine, "GetOrgMembers"))?
        .into_iter()
        .filter(|member| member.user_id != me)
        .collect();
    let machines = device
        .list(&[])
        .await
        .map_err(provider(hub_machine, "ListVms"))?
        .into_iter()
        .filter(|machine| !machine.isolated)
        .map(|machine| ExposedMachine {
            name: machine.name,
            shared: machine.shared,
        })
        .collect();
    Ok(Exposure { members, machines })
}

/// Survey, and when anything is named, ask `run`'s confirmer.
pub(super) async fn review(run: &Activation<'_>) -> Result<Exposure, ActivationError> {
    let exposure = survey(run.device, run.roster, &run.plan.machine).await?;
    if exposure.is_empty() {
        return Ok(exposure);
    }
    run.confirm
        .confirm(&exposure)
        .await
        .map_err(|reason| ActivationError::NotConfirmed { reason })?;
    Ok(exposure)
}
