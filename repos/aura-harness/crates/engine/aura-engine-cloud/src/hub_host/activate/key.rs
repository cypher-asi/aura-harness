//! The hub's own boxd key at activation: minted as an `org`-kind key (or
//! given, minted by hand), checked against the fence, handed over, and
//! the keys it replaces deleted.
//!
//! ## Invariants
//!
//! - The key that mints (an org admin's) stays in the [`ApiKeys`] client
//!   on the device: nothing here sends it to the hub's machine.
//! - A key is handed over only after [`check_fence`] passed with it; a
//!   minted key that fails the fence, or isn't handed over, is deleted.
//! - Only keys the caller made, with the hub's exact key name, are ever
//!   deleted, and only once the new one is on the machine: a hand-minted
//!   key is never deleted.

use aura_config::BoxdApiKey;

use super::run::Activation;
use super::{check_fence, hand_over_fleet_key, provider, ActivationError, ActivationStep};
use crate::api_keys::{refuses_minting, ApiKeyKind, ApiKeys, MintedKey, NewApiKey};

/// How long a minted hub key lives: 90 days (C28).
pub const HUB_KEY_LIFETIME_SECS: u64 = 90 * 24 * 60 * 60;

/// Where the hub's key comes from.
pub enum HubKey<'a> {
    /// Mint an `org`-kind key with `keys` (an org admin's key) in `org`
    /// (`""`: the minting key's own).
    Mint {
        /// The minting client.
        keys: &'a dyn ApiKeys,
        /// The org the key is fenced to.
        org: String,
    },
    /// A key the user minted by hand, because boxd lets no API key mint.
    Given(BoxdApiKey),
}

/// The key the hub was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyHandedOver {
    /// One minted now.
    Minted {
        /// boxd's id for it.
        id: String,
        /// Its name.
        name: String,
        /// How many earlier keys of that name were deleted.
        replaced: usize,
    },
    /// The one the user gave.
    Given,
}

/// The name of `install`'s hub key: the same on every run, so a re-run
/// finds the key it replaces.
#[must_use]
pub fn hub_key_name(install: &str) -> String {
    format!("aura-hub-{install}")
}

/// Give the hub on `machine` its own key, as `run` says; what it got, and
/// what went wrong after the hand-over (an old key not deleted).
pub(super) async fn give_key(
    run: &Activation<'_>,
    machine: &str,
) -> Result<(KeyHandedOver, Vec<String>), ActivationError> {
    (run.on_step)(ActivationStep::Key);
    let name = hub_key_name(&run.plan.install_id);
    let (key, minted) = match &run.key {
        HubKey::Given(key) => (key.clone(), None),
        HubKey::Mint { keys, org } => {
            let minted = mint(*keys, &name, org).await?;
            (minted.key.clone(), Some((*keys, minted)))
        }
    };
    if let Err(err) = fence_and_hand_over(run, machine, &key).await {
        if let Some((keys, minted)) = &minted {
            // Logged by `forget`; the error the user needs is `err`.
            let _ = forget(*keys, &minted.id).await;
        }
        return Err(err);
    }
    let Some((keys, minted)) = minted else {
        return Ok((KeyHandedOver::Given, Vec::new()));
    };
    let (replaced, warnings) = retire_older(keys, &name, &minted.id).await;
    let given = KeyHandedOver::Minted {
        id: minted.id,
        name,
        replaced,
    };
    Ok((given, warnings))
}

/// Check the fence with `key`, then hand it to the hub on `machine`
/// with that machine's name, for the hub's own check at start.
async fn fence_and_hand_over(
    run: &Activation<'_>,
    machine: &str,
    key: &BoxdApiKey,
) -> Result<(), ActivationError> {
    (run.on_step)(ActivationStep::Fence);
    let fleet = run
        .reach
        .with_key(key)
        .map_err(provider(machine, "a client for the hub's key"))?;
    check_fence(fleet.as_ref(), machine).await?;
    (run.on_step)(ActivationStep::HandOver);
    hand_over_fleet_key(run.device, machine, key.expose()).await?;
    super::tell_hub_its_machine(run.device, machine).await
}

/// Mint the hub's `org`-kind key `name` in `org`.
async fn mint(keys: &dyn ApiKeys, name: &str, org: &str) -> Result<MintedKey, ActivationError> {
    let request = NewApiKey {
        name: name.to_string(),
        expires_in_secs: HUB_KEY_LIFETIME_SECS,
        org: org.to_string(),
        kind: ApiKeyKind::Org,
    };
    keys.create_api_key(&request).await.map_err(|source| {
        if refuses_minting(&source) {
            ActivationError::MintRefused {
                name: name.to_string(),
                source,
            }
        } else {
            provider(name, "CreateApiKey")(source)
        }
    })
}

/// Delete key `id`; why not, as a sentence.
async fn forget(keys: &dyn ApiKeys, id: &str) -> Result<(), String> {
    keys.delete_api_key(id).await.map_err(|err| {
        tracing::warn!(key = %id, error = %err, "a hub key wasn't deleted");
        format!("boxd key {id} wasn't deleted ({err}); delete it in boxd's console")
    })
}

/// Delete the keys the caller made named `name`, other than `keep`: how
/// many went, and why any didn't.
async fn retire_older(keys: &dyn ApiKeys, name: &str, keep: &str) -> (usize, Vec<String>) {
    let listed = match keys.list_api_keys().await {
        Ok(listed) => listed,
        Err(err) => {
            let why = format!("boxd's keys couldn't be listed ({err}); earlier {name} keys stay");
            return (0, vec![why]);
        }
    };
    let mut replaced = 0;
    let mut warnings = Vec::new();
    let older = listed
        .iter()
        .filter(|key| key.mine && key.name == name && key.id != keep);
    for key in older {
        match forget(keys, &key.id).await {
            Ok(()) => replaced += 1,
            Err(why) => warnings.push(why),
        }
    }
    (replaced, warnings)
}
