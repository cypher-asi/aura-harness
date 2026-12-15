//! zpay as the gateway calls it: `ZPAY_URL` and the gateway's own zauth
//! sign-in (`ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY`,
//! optional `ZAUTH_MACHINE_KEY_EPOCH`, against `ZAUTH_URL`).
//!
//! None of the three sign-in settings set is allowed: the gateway starts,
//! logs an error, and paid requests answer billing unavailable. Some but
//! not all of them, or a malformed one, stops startup with the setting
//! named; the machine key's value is never repeated.

use std::sync::Arc;

use aura_gateway_proxy::billing::Zpay;
use aura_gateway_proxy::zauth::{ServiceToken, ZauthSignIn, ZidMachineSigner};
use uuid::Uuid;

use super::Settings;

/// zpay, the billing service, unless `ZPAY_URL` names another deployment.
const ZPAY_DEFAULT_URL: &str = "https://zpay.zero.tech";

/// The gateway's zauth service identity (`ZAUTH_IDENTITY_ID`).
pub(super) const IDENTITY_ENV: &str = "ZAUTH_IDENTITY_ID";
/// Its enrolled machine (`ZAUTH_MACHINE_ID`).
pub(super) const MACHINE_ENV: &str = "ZAUTH_MACHINE_ID";
/// The machine key seed, 64 hex digits. Secret.
pub(super) const KEY_ENV: &str = "ZAUTH_MACHINE_KEY";
/// The machine key's epoch, 0 unless the key was rotated in place.
pub(super) const EPOCH_ENV: &str = "ZAUTH_MACHINE_KEY_EPOCH";

/// zpay at `ZPAY_URL` (else [`ZPAY_DEFAULT_URL`]), called with the
/// gateway's service token from zauth at `zauth_url`.
///
/// # Errors
/// A partial or malformed zauth sign-in, named, never the key's value.
pub(super) fn zpay_from(
    settings: &Settings,
    http: reqwest::Client,
    zauth_url: &str,
) -> Result<Zpay, String> {
    if settings.get("ZPAY_API_KEY").is_some() {
        tracing::warn!(
            "ZPAY_API_KEY is set but unused: zpay is called with the gateway's zauth token; delete it"
        );
    }
    let url = settings
        .get("ZPAY_URL")
        .unwrap_or_else(|| ZPAY_DEFAULT_URL.to_string());
    let token = service_token_from(settings, http.clone(), zauth_url)?;
    if token.is_configured() {
        tracing::info!(zpay_url = %url, ?token, "Billing zpay with the gateway's zauth token");
    } else {
        tracing::error!(
            zpay_url = %url,
            "{IDENTITY_ENV}, {MACHINE_ENV} and {KEY_ENV} are not set: paid requests answer \
             BILLING_UNAVAILABLE until they are"
        );
    }
    Ok(Zpay::new(http, &url, token))
}

/// The service token source the sign-in settings describe.
fn service_token_from(
    settings: &Settings,
    http: reqwest::Client,
    zauth_url: &str,
) -> Result<ServiceToken, String> {
    let get = |name: &str| {
        settings
            .get(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let (identity, machine, key) = match (get(IDENTITY_ENV), get(MACHINE_ENV), get(KEY_ENV)) {
        (None, None, None) => return Ok(ServiceToken::unconfigured()),
        (Some(identity), Some(machine), Some(key)) => (identity, machine, key),
        (identity, machine, key) => {
            return Err(partly_set([
                (IDENTITY_ENV, identity.is_some()),
                (MACHINE_ENV, machine.is_some()),
                (KEY_ENV, key.is_some()),
            ]))
        }
    };
    let identity_id = uuid(IDENTITY_ENV, &identity)?;
    let machine_id = uuid(MACHINE_ENV, &machine)?;
    let epoch = match get(EPOCH_ENV) {
        None => 0,
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| format!("{EPOCH_ENV} must be a number, not {value:?}"))?,
    };
    let signer = ZidMachineSigner::from_hex_seed(&key, identity_id, machine_id, epoch)
        .map_err(|e| e.to_string())?;
    let sign_in = ZauthSignIn::new(zauth_url, machine_id);
    Ok(ServiceToken::zauth(http, sign_in, Arc::new(signer)))
}

/// The error for a sign-in with only some of its `(name, is_set)`
/// settings set.
fn partly_set(settings: [(&str, bool); 3]) -> String {
    let missing: Vec<&str> = settings
        .into_iter()
        .filter_map(|(name, is_set)| (!is_set).then_some(name))
        .collect();
    format!(
        "the gateway's zauth sign-in for zpay is partly set: {} must be set too",
        missing.join(", ")
    )
}

fn uuid(name: &str, value: &str) -> Result<Uuid, String> {
    Uuid::parse_str(value).map_err(|_| format!("{name} must be a UUID, not {value:?}"))
}

#[cfg(test)]
mod tests;
