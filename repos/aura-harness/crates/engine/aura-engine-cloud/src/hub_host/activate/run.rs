//! `aura cloud activate` as one run (`docs/aura-in-the-cloud.md` P6a-3):
//! the activation steps in order, each failing closed, safe to run
//! again.
//!
//! ## Steps
//!
//! 0. The review ([`review`]): the org's other members and the machines
//!    that aren't isolated, named for the user to confirm. Declining
//!    stops the run before anything is made.
//! 1. This install's hub machine: the one boxd lists (woken when it
//!    sleeps), else a new one ([`create_hub_machine`]). Never a second.
//! 2. The cloud build on it ([`put_hub_build`]).
//! 3. Its unit ([`install_hub_unit`]).
//! 4. The hub's checks ([`check_hub`]).
//! 5. Its own `org`-kind key: minted or given, fenced, handed over
//!    (`key.rs`).
//! 6. Its grant in aura-api (`grant.rs`).
//! 7. A restart, so the hub starts with its key and grant.
//!
//! ## Re-running
//!
//! A second run finds the same machine, keeps a build it already has,
//! reinstalls the same unit, checks again, gives the hub a new key and
//! deletes the one before (a rotation), grants again and restarts the
//! hub. A run that stopped part way is finished by the next.

use super::build::put_hub_build;
use super::grant::{grant_hub, HubGrants};
use super::key::{give_key, HubKey, KeyHandedOver};
use super::review::{review, ConfirmExposure};
use super::{
    check_hub, create_hub_machine, existing_hub, install_hub_unit, provider, run_step,
    ActivationError, HubActivation,
};
use crate::api_keys::KeyReach;
use crate::boot::{BootReporter, BootStage};
use crate::build_cache::CachedBuild;
use crate::hub_host::HUB_UNIT_NAME;
use crate::machine_up;
use crate::provider::{MachineInfo, VmProvider};
use crate::roster::OrgRoster;

/// A step of the run, said before it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationStep {
    /// Naming who else reaches the user's machines, to confirm.
    Review,
    /// Finding or making the hub's machine.
    Machine,
    /// Putting the cloud build on it.
    Build,
    /// Installing its unit.
    Unit,
    /// Checking the hub is a cloud hub on its own machine.
    Checks,
    /// Minting (or taking) the hub's own boxd key.
    Key,
    /// Checking that key can't reach the hub's machine.
    Fence,
    /// Handing the key over.
    HandOver,
    /// Registering the hub and granting its own key in aura-api.
    Grant,
    /// Restarting the hub.
    Start,
}

impl ActivationStep {
    /// What the step does, for the user.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Review => "naming who else in your boxd org reaches your machines",
            Self::Machine => "finding or making the hub's machine (private, isolated)",
            Self::Build => "putting the cloud build on it",
            Self::Unit => "installing the hub's service (user aura-hub, no sudo)",
            Self::Checks => {
                "checking the hub runs --cloud as aura-hub, without sudo or local-shell"
            }
            Self::Key => "minting the hub's own org-kind boxd key",
            Self::Fence => "checking the hub's key can't reach its own machine",
            Self::HandOver => "handing the key to the hub",
            Self::Grant => "granting the hub's own key in aura-api",
            Self::Start => "restarting the hub",
        }
    }
}

/// What one run needs.
pub struct Activation<'a> {
    /// The device's own boxd client: its `member` key, the only one that
    /// reaches the hub's machine.
    pub device: &'a dyn VmProvider,
    /// The device's own roster calls, for the review.
    pub roster: &'a dyn OrgRoster,
    /// Asked to confirm what the review names.
    pub confirm: &'a dyn ConfirmExposure,
    /// The hub machine to find or make.
    pub plan: HubActivation,
    /// The cloud build the device adopted, held in the cloud.
    pub build: CachedBuild,
    /// Where the hub's own key comes from.
    pub key: HubKey<'a>,
    /// Makes a client acting with the hub's key, for the fence check.
    pub reach: &'a dyn KeyReach,
    /// aura-api's hub routes, with the user's zID sign-in.
    pub grants: &'a dyn HubGrants,
    /// Told each step as it starts.
    pub on_step: &'a (dyn Fn(ActivationStep) + Send + Sync),
}

/// What a run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activated {
    /// The hub's machine.
    pub machine: String,
    /// Whether it was made now.
    pub created: bool,
    /// Whether the cloud build was installed now (else it was there).
    pub build_installed: bool,
    /// The key the hub got.
    pub key: KeyHandedOver,
    /// The hub's id in aura-api.
    pub hub_id: String,
    /// Its user.
    pub user: String,
    /// What went wrong without stopping the run (an old key not deleted).
    pub warnings: Vec<String>,
}

/// Run every activation step in order, stopping at the first that fails.
///
/// # Errors
///
/// The first step's [`ActivationError`]; nothing after it runs.
pub async fn activate(run: Activation<'_>) -> Result<Activated, ActivationError> {
    let step = run.on_step;
    step(ActivationStep::Review);
    review(&run).await?;
    step(ActivationStep::Machine);
    let (info, created) = hub_machine(run.device, &run.plan).await?;
    let machine = info.name.clone();
    step(ActivationStep::Build);
    let build_installed = put_hub_build(run.device, &machine, &run.build).await?;
    step(ActivationStep::Unit);
    install_hub_unit(run.device, &machine).await?;
    step(ActivationStep::Checks);
    check_hub(run.device, &machine).await?;
    let (key, warnings) = give_key(&run, &machine).await?;
    step(ActivationStep::Grant);
    let grant = grant_hub(run.device, run.grants, &info).await?;
    step(ActivationStep::Start);
    let restart = format!("sudo systemctl restart {HUB_UNIT_NAME}");
    run_step(run.device, &machine, "restarting the hub", &restart, None).await?;
    Ok(Activated {
        machine,
        created,
        build_installed,
        key,
        hub_id: grant.hub_id,
        user: grant.user,
        warnings,
    })
}

/// This install's hub machine, awake, and whether it was made now.
async fn hub_machine(
    device: &dyn VmProvider,
    plan: &HubActivation,
) -> Result<(MachineInfo, bool), ActivationError> {
    let Some(found) = existing_hub(device, plan).await? else {
        return Ok((create_hub_machine(device, plan).await?, true));
    };
    if !found.status.is_asleep() {
        return Ok((found, false));
    }
    let name = found.name;
    device
        .wake(&name)
        .await
        .map_err(provider(&name, "WakeVm"))?;
    machine_up::await_up(device, &name, BootStage::Wake, &BootReporter::none())
        .await
        .map_err(provider(&name, "GetVm"))?;
    let woken = device
        .get(&name)
        .await
        .map_err(provider(&name, "GetVm"))?
        .ok_or_else(|| super::refused(&name, "boxd no longer lists the hub's machine."))?;
    Ok((woken, false))
}

#[cfg(test)]
#[path = "run_tests/mod.rs"]
mod tests;
