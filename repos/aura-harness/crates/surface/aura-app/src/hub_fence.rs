//! A cloud hub's check at start that its own boxd key can't reach its
//! own machine (`docs/aura-in-the-cloud.md` P6a, "A hub whose own boxd
//! key reaches `HUB1` refuses to start"; `docs/cloud-isolation.md` D5).
//!
//! ## Invariants
//!
//! - The key checked is the one in [`HUB_BOXD_KEY_FILE`], the only boxd
//!   credential a cloud hub uses. The machine is the one activation
//!   named in [`HUB_MACHINE_FILE`].
//! - The check is activation's own fence check
//!   ([`aura_engine_cloud::hub_host::check_fence`]): `GetVm`, `ListVms`
//!   and an `Exec` of `true` on the hub's machine must all be refused.
//! - It fails closed. A key that reaches the machine, a key without the
//!   machine's name, or an answer boxd gives that isn't a refusal all
//!   keep the hub from running. systemd starts it again 5 s later, so an
//!   outage of boxd only delays it.
//! - With no key file there is nothing to check: such a hub places
//!   nothing and already says why.

use std::path::Path;

use aura_config::CloudConfig;
use aura_engine_cloud::api_keys::KeyReach;
use aura_engine_cloud::boxd::BoxdKeyReach;
use aura_engine_cloud::hub_host::{check_fence, ActivationError};
pub use aura_engine_cloud::hub_host::{HUB_BOXD_KEY_FILE, HUB_MACHINE_FILE};

use crate::event_loop::cloud_mode::boxd_key::read_hub_key;

/// Why a hub that has a key but not its machine's name won't run.
pub const NO_HUB_MACHINE: &str = "This cloud hub has a boxd key but doesn't know its own \
     machine's name (machine in its data folder), so it can't check that the key can't reach \
     that machine. It won't run. Run `aura cloud activate` again from a desktop.";

/// Where a hub's key and machine name are.
#[derive(Debug, Clone, Copy)]
pub struct HubFiles<'a> {
    /// The hub's own boxd key.
    pub key: &'a Path,
    /// Its machine's name.
    pub machine: &'a Path,
}

impl HubFiles<'static> {
    /// Where activation writes them on the hub's machine.
    #[must_use]
    pub fn installed() -> Self {
        Self {
            key: Path::new(HUB_BOXD_KEY_FILE),
            machine: Path::new(HUB_MACHINE_FILE),
        }
    }
}

/// What a passed check found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnFence {
    /// The key can't reach the hub's machine.
    Fenced {
        /// The hub's machine.
        machine: String,
    },
    /// No key yet, so nothing to check.
    NoKey,
}

/// Check, with this machine's cloud settings, the installed key against
/// the installed machine name.
///
/// # Errors
///
/// Why the hub won't run, as a sentence for the hub journal.
pub async fn check_installed() -> Result<OwnFence, String> {
    let config = tokio::task::spawn_blocking(CloudConfig::reload)
        .await
        .map_err(|err| format!("reading the cloud settings stopped: {err}"))?
        .map_err(|err| format!("reading the cloud settings: {err}"))?;
    check(HubFiles::installed(), &BoxdKeyReach::new(config)).await
}

/// Check that the key in `files` can't reach the machine named there,
/// acting with it through `reach`.
///
/// # Errors
///
/// Why the hub won't run, as a sentence for the hub journal.
pub async fn check(files: HubFiles<'_>, reach: &dyn KeyReach) -> Result<OwnFence, String> {
    let Some(key) = read_hub_key(files.key).await? else {
        return Ok(OwnFence::NoKey);
    };
    let machine = read_machine(files.machine).await?;
    let client = reach
        .with_key(&key)
        .map_err(|err| format!("a boxd client for the hub's own key: {err}"))?;
    match check_fence(client.as_ref(), &machine).await {
        Ok(()) => Ok(OwnFence::Fenced { machine }),
        Err(ActivationError::FenceBreached { how, .. }) => Err(format!(
            "This cloud hub's own boxd key reaches its own machine {machine} ({how}): whoever \
             holds that key would be root on the hub. It won't run. Run `aura cloud activate` \
             from a desktop to give it an org-kind key that can't."
        )),
        Err(err) => Err(format!(
            "This cloud hub couldn't check that its own boxd key can't reach its machine \
             {machine}, so it won't run yet: {err}"
        )),
    }
}

/// The machine name in `file`.
async fn read_machine(file: &Path) -> Result<String, String> {
    let raw = match tokio::fs::read_to_string(file).await {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(NO_HUB_MACHINE.to_string());
        }
        Err(err) => return Err(format!("reading {}: {err}", file.display())),
    };
    let name = raw.trim();
    if name.is_empty() {
        return Err(NO_HUB_MACHINE.to_string());
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests;
