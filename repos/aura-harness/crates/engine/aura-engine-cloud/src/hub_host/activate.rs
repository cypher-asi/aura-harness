//! Activating a cloud hub's machine (`HUB1`, `docs/aura-in-the-cloud.md`
//! P6a, "Private and isolated, in the org Aura already uses" and
//! "Activation checks it all"), done by a desktop over boxd with its own
//! `member` key ("the device").
//!
//! ## Invariants
//!
//! - `HUB1` is made isolated (no in-machine boxd credential), **private**
//!   (not shared with the org), labelled `aura.role=hub` and
//!   `aura.install=<id>`, with no environment, secrets or networks. One
//!   install has at most one: a second is refused.
//! - It is made fresh or from a snapshot, never forked: a fork inherits
//!   its parent's files and secrets.
//! - Nothing is trusted before [`check_hub`] passes: the unit runs
//!   `--cloud` as `aura-hub` with no sudo from a build without
//!   `local-shell`, and boxd says the machine is isolated, private and
//!   labelled as the hub.
//! - The hub's own fleet key is handed over only after [`check_fence`]
//!   shows it can't reach `HUB1` (an `org`-kind key reaches only shared
//!   machines). It travels on `Exec` stdin into [`HUB_BOXD_KEY_FILE`],
//!   never on a command line, in the unit or in the environment.
//!
//! ## Failure modes
//!
//! Every step fails closed with an [`ActivationError`] naming the
//! machine and the reason: a boxd error the fence check can't read as a
//! refusal is an error, not a pass.

use std::collections::BTreeMap;
use std::time::Duration;

use aura_config::MachineSize;

use super::{
    hub_checks_script, install_hub_unit_script, parse_hub_checks, HUB_DATA_DIR, HUB_UNIT, HUB_USER,
};
use crate::boot::{BootReporter, BootStage};
use crate::error::CloudError;
use crate::machine_up;
use crate::names::{self, LABEL_INSTALL, LABEL_ROLE, ROLE_HUB};
use crate::provider::{ExecOutput, MachineInfo, MachineOrigin, NewMachine, VmProvider};

/// Where the hub's own boxd key (its fleet key) lives on `HUB1`: `0600`,
/// owned by [`HUB_USER`], in its data folder.
pub const HUB_BOXD_KEY_FILE: &str = "/var/lib/aura-hub/boxd.key";

/// Longest a step run on `HUB1` may take (installing the unit starts it).
const STEP_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest the fence's `Exec` of `true` may take.
const FENCE_TIMEOUT: Duration = crate::boxd::CALL_TIMEOUT;
/// How much of a failed step's stderr an error carries.
const STDERR_TAIL: usize = 2000;
/// Why a fleet key that reaches `HUB1` is refused.
const FENCE_BREACH: &str =
    "The hub's boxd key reaches its own machine; it would be root on the hub. Not handed over.";

/// The hub machine an activation makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubActivation {
    /// The install the hub belongs to, on its `aura.install` label.
    pub install_id: String,
    /// The machine's name (`HUB1`).
    pub machine: String,
    /// What it is made from: fresh or a snapshot; a fork is refused.
    pub origin: MachineOrigin,
    /// Its size.
    pub size: MachineSize,
}

impl HubActivation {
    /// The machine to create: isolated, private, labelled as this
    /// install's hub, with no environment, secrets or networks.
    #[must_use]
    pub fn spec(&self) -> NewMachine {
        NewMachine {
            size: self.size,
            isolated: true,
            shared: false,
            labels: BTreeMap::from([
                (LABEL_ROLE.to_string(), ROLE_HUB.to_string()),
                (LABEL_INSTALL.to_string(), self.install_id.clone()),
            ]),
            env: BTreeMap::new(),
            networks: Vec::new(),
            secrets: Vec::new(),
            ..NewMachine::named(self.machine.clone())
        }
    }
}

/// Why activating a cloud hub stopped.
#[derive(Debug, thiserror::Error)]
pub enum ActivationError {
    /// The install already has a machine labelled `aura.role=hub`.
    #[error("install {install} already has a hub machine, {machine}; not making a second one")]
    HubExists {
        /// The install id.
        install: String,
        /// The hub machine boxd lists for it.
        machine: String,
    },
    /// A boxd call about the hub's machine failed.
    #[error("boxd {op} for hub machine {machine} failed: {source}")]
    Provider {
        /// The hub's machine.
        machine: String,
        /// The call.
        op: &'static str,
        /// What boxd said.
        #[source]
        source: CloudError,
    },
    /// A step run on the hub's machine exited with an error.
    #[error("{step} on hub machine {machine} exited with {exit_code}: {stderr}")]
    StepFailed {
        /// The hub's machine.
        machine: String,
        /// What the step does.
        step: &'static str,
        /// Its exit code.
        exit_code: i32,
        /// The end of its stderr.
        stderr: String,
    },
    /// The hub or its machine is not as a cloud hub must be.
    #[error("hub machine {machine} refused: {reason}")]
    Refused {
        /// The hub's machine.
        machine: String,
        /// Why, as a sentence.
        reason: String,
    },
    /// The hub's own boxd key reaches its machine.
    #[error("{FENCE_BREACH} (hub machine {machine}: {how})")]
    FenceBreached {
        /// The hub's machine.
        machine: String,
        /// Which call reached it.
        how: &'static str,
    },
    /// boxd won't let the minting key make the hub's `org`-kind key.
    #[error(
        "boxd won't let this key mint the hub's own key ({source}). Mint it by hand: an \
         `org`-kind boxd key named {name}, expiring in 90 days, in the org the hub's machine \
         is in; then run `aura cloud activate --hub-key-stdin` with the key on stdin"
    )]
    MintRefused {
        /// The name the key should have.
        name: String,
        /// What boxd said.
        #[source]
        source: CloudError,
    },
    /// The cloud build couldn't be put on the hub's machine.
    #[error("the cloud build didn't go onto hub machine {machine}: {reason}")]
    Build {
        /// The hub's machine.
        machine: String,
        /// Why, as a sentence.
        reason: String,
    },
    /// The user didn't confirm what the review named; nothing was made.
    #[error("activation stopped before anything changed: {reason}")]
    NotConfirmed {
        /// Why, as a sentence.
        reason: String,
    },
    /// aura-api refused or couldn't be reached while granting the hub.
    #[error("{what} for hub machine {machine} failed: {reason}")]
    Api {
        /// The hub's machine.
        machine: String,
        /// What was being done.
        what: &'static str,
        /// What aura-api said.
        reason: String,
    },
}

/// Maps a boxd error about `machine`'s `op` call.
pub(super) fn provider<'a>(
    machine: &'a str,
    op: &'static str,
) -> impl FnOnce(CloudError) -> ActivationError + 'a {
    move |source| ActivationError::Provider {
        machine: machine.to_string(),
        op,
        source,
    }
}

pub(super) fn refused(machine: &str, reason: impl Into<String>) -> ActivationError {
    ActivationError::Refused {
        machine: machine.to_string(),
        reason: reason.into(),
    }
}

/// Create `plan`'s hub machine with the device's own key and wait until
/// it runs; what boxd says of it then.
///
/// # Errors
///
/// When the install already has a hub machine, the origin is a fork,
/// boxd refuses the create, or the machine doesn't come up.
pub async fn create_hub_machine(
    device: &dyn VmProvider,
    plan: &HubActivation,
) -> Result<MachineInfo, ActivationError> {
    if let MachineOrigin::Fork(parent) = &plan.origin {
        return Err(refused(
            &plan.machine,
            format!(
                "A hub machine is never forked (from {parent}): \
                 a fork inherits its parent's files and secrets."
            ),
        ));
    }
    if let Some(existing) = existing_hub(device, plan).await? {
        return Err(ActivationError::HubExists {
            install: plan.install_id.clone(),
            machine: existing.name,
        });
    }
    let made = device
        .create(&plan.spec(), &plan.origin)
        .await
        .map_err(provider(&plan.machine, "CreateVm"))?;
    machine_up::await_up(device, &made.name, BootStage::Create, &BootReporter::none())
        .await
        .map_err(provider(&made.name, "GetVm"))?;
    device
        .get(&made.name)
        .await
        .map_err(provider(&made.name, "GetVm"))?
        .ok_or_else(|| refused(&made.name, "boxd no longer lists the hub's new machine."))
}

/// The machine of `plan`'s install labelled as its hub, if it has one.
pub(super) async fn existing_hub(
    device: &dyn VmProvider,
    plan: &HubActivation,
) -> Result<Option<MachineInfo>, ActivationError> {
    let selector = names::install_selector(&plan.install_id);
    let listed = device
        .list(&[selector])
        .await
        .map_err(provider(&plan.machine, "ListVms"))?;
    Ok(listed
        .into_iter()
        .find(|m| m.labels.get(LABEL_ROLE).map(String::as_str) == Some(ROLE_HUB)))
}

/// Run `command` on `machine` with `stdin` as the device; its output when
/// it exits 0.
pub(super) async fn run_step(
    device: &dyn VmProvider,
    machine: &str,
    step: &'static str,
    command: &str,
    stdin: Option<Vec<u8>>,
) -> Result<ExecOutput, ActivationError> {
    let output = device
        .exec(machine, command, stdin, STEP_TIMEOUT)
        .await
        .map_err(provider(machine, "Exec"))?;
    if !output.success() {
        return Err(ActivationError::StepFailed {
            machine: machine.to_string(),
            step,
            exit_code: output.exit_code,
            stderr: output.stderr_tail(STDERR_TAIL),
        });
    }
    Ok(output)
}

/// Install, enable and start [`HUB_UNIT`] on `machine`, the unit given on
/// stdin.
///
/// # Errors
///
/// When boxd's `Exec` fails or the install exits with an error.
pub async fn install_hub_unit(
    device: &dyn VmProvider,
    machine: &str,
) -> Result<(), ActivationError> {
    let unit = Some(HUB_UNIT.as_bytes().to_vec());
    run_step(
        device,
        machine,
        "installing the hub's unit",
        &install_hub_unit_script(),
        unit,
    )
    .await?;
    Ok(())
}

/// Check, as the device, that the hub on `machine` is a cloud hub
/// ([`super::HubCheck::refusal`]) and that boxd says its machine is
/// isolated, private and labelled `aura.role=hub`.
///
/// # Errors
///
/// [`ActivationError::Refused`] with the first reason found, or a failed
/// boxd call or check script.
pub async fn check_hub(device: &dyn VmProvider, machine: &str) -> Result<(), ActivationError> {
    let report = run_step(
        device,
        machine,
        "the hub's checks",
        &hub_checks_script(),
        None,
    )
    .await?;
    if let Some(reason) = parse_hub_checks(&report.stdout_text()).refusal() {
        return Err(refused(machine, reason));
    }
    let info = device
        .get(machine)
        .await
        .map_err(provider(machine, "GetVm"))?
        .ok_or_else(|| refused(machine, "boxd lists no such machine."))?;
    machine_refusal(&info).map_or(Ok(()), |reason| Err(refused(machine, reason)))
}

/// Why boxd's view of the hub's machine is not a cloud hub's, if it isn't.
fn machine_refusal(info: &MachineInfo) -> Option<&'static str> {
    if !info.isolated {
        return Some("The hub's machine is not isolated, so it carries a boxd credential.");
    }
    if info.shared {
        return Some(
            "The hub's machine is shared with the org, so the hub's own boxd key would reach it.",
        );
    }
    if info.labels.get(LABEL_ROLE).map(String::as_str) != Some(ROLE_HUB) {
        return Some("The hub's machine is not labelled `aura.role=hub`.");
    }
    None
}

/// Whether boxd's `err` refuses the call as out of the key's reach.
fn out_of_reach(err: &CloudError) -> bool {
    err.is_not_found() || err.is_permission_denied()
}

/// Check, with the hub's own key `fleet_key`, that it can't reach
/// `machine`: `GetVm` finds nothing or is refused, `ListVms` doesn't list
/// it, and an `Exec` of `true` is refused. Run before
/// [`hand_over_fleet_key`].
///
/// # Errors
///
/// [`ActivationError::FenceBreached`] when any call reaches it, and
/// [`ActivationError::Provider`] for an answer that is neither.
pub async fn check_fence(fleet_key: &dyn VmProvider, machine: &str) -> Result<(), ActivationError> {
    let breach = |how| ActivationError::FenceBreached {
        machine: machine.to_string(),
        how,
    };
    match fleet_key.get(machine).await {
        Ok(None) => {}
        Ok(Some(_)) => return Err(breach("GetVm finds it")),
        Err(err) if out_of_reach(&err) => {}
        Err(source) => return Err(provider(machine, "GetVm")(source)),
    }
    let listed = fleet_key
        .list(&[])
        .await
        .map_err(provider(machine, "ListVms"))?;
    if listed.iter().any(|m| m.name == machine) {
        return Err(breach("ListVms lists it"));
    }
    match fleet_key.exec(machine, "true", None, FENCE_TIMEOUT).await {
        Ok(_) => Err(breach("Exec runs on it")),
        Err(err) if out_of_reach(&err) => Ok(()),
        Err(source) => Err(provider(machine, "Exec")(source)),
    }
}

/// The command that writes the key given on its stdin into
/// [`HUB_BOXD_KEY_FILE`], `0600` and owned by [`HUB_USER`]. The key is
/// never on its command line.
#[must_use]
pub fn hub_key_file_script() -> String {
    format!(
        "set -e; umask 077; sudo install -d -o {HUB_USER} -g {HUB_USER} -m 0700 {HUB_DATA_DIR}; \
         sudo install -o {HUB_USER} -g {HUB_USER} -m 0600 /dev/stdin {HUB_BOXD_KEY_FILE}"
    )
}

/// Hand the hub its own boxd key `key`, on `Exec` stdin, as the device.
/// Call only after [`check_fence`] passed with that key.
///
/// # Errors
///
/// When the key is empty, boxd's `Exec` fails or the write exits with an
/// error.
pub async fn hand_over_fleet_key(
    device: &dyn VmProvider,
    machine: &str,
    key: &str,
) -> Result<(), ActivationError> {
    if key.trim().is_empty() {
        return Err(refused(machine, "The hub's boxd key is empty."));
    }
    let stdin = Some(key.as_bytes().to_vec());
    run_step(
        device,
        machine,
        "writing the hub's boxd key",
        &hub_key_file_script(),
        stdin,
    )
    .await?;
    Ok(())
}

mod build;
mod grant;
mod key;
mod machine_file;
mod review;
mod run;

pub use build::{installed_build_script, put_hub_build};
pub use grant::{hub_granted_script, hub_key_script, HubGrant, HubGrants, HubRegistration};
pub use key::{hub_key_name, HubKey, KeyHandedOver, HUB_KEY_LIFETIME_SECS};
pub use machine_file::{hub_machine_file_script, tell_hub_its_machine, HUB_MACHINE_FILE};
pub use review::{survey, ConfirmExposure, ExposedMachine, Exposure};
pub use run::{activate, Activated, Activation, ActivationStep};

#[cfg(test)]
mod tests;
