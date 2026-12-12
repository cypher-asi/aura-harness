//! The hub's grant at activation (`docs/cloud-isolation.md` I3, D3, D4):
//! the device registers the cloud hub with aura-api, has the hub make its
//! own Ed25519 key on `HUB1`, grants that key with the user's fresh zID
//! sign-in, and has the hub keep the grant.
//!
//! ## Invariants
//!
//! - No zID token, session or `DATABASE_URL` goes to `HUB1`: only the
//!   hub's id, its user's id and aura-api's origin, on the command line
//!   of `aura hub granted`, each checked to be plain text first.
//! - The hub's private key never leaves `HUB1`; the device reads only the
//!   public half `aura hub key` prints.
//! - Both commands run as [`HUB_USER`] with its own home, so they write
//!   where the hub's unit reads.

use async_trait::async_trait;

use super::{refused, run_step, ActivationError};
use crate::hub_host::{HUB_DATA_DIR, HUB_USER};
use crate::provider::{MachineInfo, VmProvider};

/// What aura-api's `hubs` row says of a cloud hub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubRegistration {
    /// The boxd machine it runs on.
    pub machine: String,
    /// The machine's region.
    pub region: String,
    /// Its domain, which clients open the hub's door at.
    pub domain: String,
}

impl HubRegistration {
    /// The registration of the hub on `info`.
    #[must_use]
    pub fn of(info: &MachineInfo) -> Self {
        Self {
            machine: info.name.clone(),
            region: info.region.clone(),
            domain: info.domain.clone(),
        }
    }
}

/// A grant aura-api made for the hub's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubGrant {
    /// The hub's id (the `hubs` row's `hub_id`).
    pub hub_id: String,
    /// Its user, a zID identity id.
    pub user: String,
    /// aura-api's origin.
    pub api: String,
}

/// aura-api's hub routes as the user's device calls them, with the
/// user's own zID sign-in.
#[async_trait]
pub trait HubGrants: Send + Sync {
    /// The id of the user's cloud hub `hub`: the row kept for that machine,
    /// else a new registration.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence.
    async fn hub_id(&self, hub: &HubRegistration) -> Result<String, String>;

    /// Grant `public_key` (what `aura hub key` printed) to hub `hub_id`.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence.
    async fn grant(&self, hub_id: &str, public_key: &str) -> Result<HubGrant, String>;
}

/// `aura` as [`HUB_USER`] with its own home and nothing else in its
/// environment, from `/` (so no folder's `.env` is read).
fn as_hub_user(args: &str) -> String {
    format!(
        "cd / && sudo -n -u {HUB_USER} env -i HOME={HUB_DATA_DIR} LANG=C.UTF-8 \
         /usr/local/bin/aura {args}"
    )
}

/// The command that makes the hub's own key if it has none and prints
/// its public half.
#[must_use]
pub fn hub_key_script() -> String {
    as_hub_user("hub key")
}

/// Whether `value` is safe on a command line: 1 to 253 letters, digits
/// and `-._:/`.
fn plain(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 253
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:/".contains(&b))
}

/// The command that has the hub keep `grant`; `None` when any part of it
/// isn't plain text.
#[must_use]
pub fn hub_granted_script(grant: &HubGrant) -> Option<String> {
    let HubGrant { hub_id, user, api } = grant;
    (plain(hub_id) && plain(user) && plain(api)).then(|| {
        as_hub_user(&format!(
            "hub granted --hub-id '{hub_id}' --user '{user}' --api '{api}'"
        ))
    })
}

/// Register the hub on `info` and grant its own key, through `grants`
/// and boxd `Exec` on the machine with the device's key.
pub(super) async fn grant_hub(
    device: &dyn VmProvider,
    grants: &dyn HubGrants,
    info: &MachineInfo,
) -> Result<HubGrant, ActivationError> {
    let machine = info.name.as_str();
    let api = |what| {
        move |reason| ActivationError::Api {
            machine: machine.to_string(),
            what,
            reason,
        }
    };
    let hub_id = grants
        .hub_id(&HubRegistration::of(info))
        .await
        .map_err(api("registering the hub with aura-api"))?;
    let key = run_step(
        device,
        machine,
        "making the hub's own key",
        &hub_key_script(),
        None,
    )
    .await?;
    let grant = grants
        .grant(&hub_id, key.stdout_text().trim())
        .await
        .map_err(api("granting the hub's key"))?;
    let keep = hub_granted_script(&grant).ok_or_else(|| {
        refused(
            machine,
            "aura-api answered a hub id, user or origin that isn't plain text.",
        )
    })?;
    run_step(device, machine, "keeping the hub's grant", &keep, None).await?;
    Ok(grant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grant_goes_on_the_command_line_only_when_plain() {
        let grant = HubGrant {
            hub_id: "0190a1b2-c3d4".into(),
            user: "zid-user-1".into(),
            api: "https://api.aura.ai".into(),
        };
        let script = hub_granted_script(&grant).expect("plain");
        assert!(script.contains("sudo -n -u aura-hub env -i HOME=/var/lib/aura-hub"));
        assert!(script.contains("--hub-id '0190a1b2-c3d4' --user 'zid-user-1'"));
        for bad in ["", "x'; rm -rf /", "a b", "$(id)"] {
            let grant = HubGrant {
                user: bad.into(),
                ..grant.clone()
            };
            assert!(hub_granted_script(&grant).is_none(), "{bad}");
        }
        assert!(hub_key_script().ends_with("/usr/local/bin/aura hub key"));
    }
}
