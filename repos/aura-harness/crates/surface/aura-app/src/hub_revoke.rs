//! `/cloud revoke-hub` and `aura cloud revoke-hub`
//! (`docs/cloud-isolation.md` I9, section 5.3): what a device does when
//! the user's cloud hub may be compromised.
//!
//! In order:
//!
//! 1. **aura-api.** The hub's grant is revoked with the user's own zID
//!    sign-in. aura-api refuses the hub within a minute: no heartbeat, no
//!    record copy, no gateway tokens.
//! 2. **The hub's machine.** `HUB1`, as the `hubs` row names it, is
//!    hibernated with the device's own boxd key: the hub stops, its disk
//!    is kept for a look at what happened.
//! 3. **What only the user can rotate** is listed ([`ROTATE`]): the boxd
//!    key minted for the hub, the GitHub App key, plan sessions and
//!    integration secrets.
//!
//! The hub's `hubs` row is left as it is: a new hub replaces it once it is
//! stale, and the user sees which machine it named.

use aura_engine_cloud::provider::VmProvider;
use aura_hub_client::{DeviceApi, HubApiError};

/// What the user rotates by hand after a hub is revoked, in order.
pub const ROTATE: &[&str] = &[
    "boxd: delete the hub's own key (aura-hub-<install>) in boxd's console, if one was made for it",
    "GitHub: generate a new private key for the GitHub App and delete the old one in the App's settings",
    "Plans: sign out the Claude and ChatGPT sessions in their own account pages",
    "Integrations: rotate each integration's secret at its provider (the vault's audit lists them)",
    "Restore: start a new hub from a backup taken before, with a new key and grant",
];

/// What revoking did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revoked {
    /// The hub whose grant was revoked.
    pub hub_id: String,
    /// The hub's machine, and whether it was stopped: `Ok(())` stopped,
    /// `Err(why)` not; `None` when the hub names no machine (a local hub).
    pub machine: Option<(String, Result<(), String>)>,
}

/// Revoke the user's hub with their zID token `zid` at aura-api through
/// `device`, and stop its machine with `provider` when there is one.
///
/// # Errors
/// [`HubApiError`] when the user has no hub or aura-api can't revoke the
/// grant; the machine is then left alone.
pub async fn revoke(
    device: &DeviceApi,
    zid: &str,
    provider: Option<&dyn VmProvider>,
) -> Result<Revoked, HubApiError> {
    let hub = device.hub(zid).await?.ok_or_else(|| HubApiError::Refused {
        status: 404,
        code: "NOT_FOUND".to_string(),
        message: "you have no live hub".to_string(),
        detail: serde_json::Value::Null,
    })?;
    device.revoke(zid, &hub.hub_id).await?;
    tracing::warn!(hub_id = %hub.hub_id, "The hub's grant is revoked");
    let machine = match (hub.machine, provider) {
        (Some(machine), Some(provider)) => {
            let stopped = provider
                .hibernate(&machine)
                .await
                .map_err(|error| error.to_string());
            Some((machine, stopped))
        }
        (Some(machine), None) => Some((machine, Err("boxd is not set up here".to_string()))),
        (None, _) => None,
    };
    Ok(Revoked {
        hub_id: hub.hub_id,
        machine,
    })
}

/// [`revoke`] at aura-api's configured origin, stopping the machine with
/// the boxd key `config` holds, if any.
///
/// # Errors
/// As [`revoke`].
pub async fn revoke_with(
    config: &aura_config::CloudConfig,
    zid: &str,
) -> Result<Revoked, HubApiError> {
    let origin = aura_config::aura_api_env::aura_api_origin();
    let device = DeviceApi::new(&origin, aura_hub_client::TIMEOUT)?;
    let provider = aura_engine_cloud::BoxdProvider::from_config(config).ok();
    let provider = provider.as_ref().map(|p| p as &dyn VmProvider);
    revoke(&device, zid, provider).await
}

/// What the first ask says, naming `confirm` as how to go on.
#[must_use]
pub fn warning(confirm: &str) -> String {
    aura_ui::host::REVOKE_HUB_WARNING.replace("/cloud revoke-hub confirm", confirm)
}

/// What to tell the user once [`revoke`] ran.
#[must_use]
pub fn describe(revoked: &Revoked) -> String {
    let mut lines = vec![format!(
        "Revoked hub {}'s access to aura-api: it is refused within a minute.",
        revoked.hub_id
    )];
    match &revoked.machine {
        Some((machine, Ok(()))) => lines.push(format!("Stopped its machine {machine}.")),
        Some((machine, Err(why))) => lines.push(format!(
            "Could not stop its machine {machine} ({why}): stop it in boxd's console."
        )),
        None => {}
    }
    lines.push("Now rotate by hand:".to_string());
    lines.extend(ROTATE.iter().map(|step| format!("- {step}")));
    lines.join("\n")
}

#[cfg(test)]
#[path = "hub_revoke_tests.rs"]
mod tests;
