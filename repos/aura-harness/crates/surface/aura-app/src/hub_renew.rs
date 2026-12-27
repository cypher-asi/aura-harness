//! Renewing the user's cloud hub's access from a device: the desktop's
//! "Renew cloud hub access" (a channel coordinator's right-click menu,
//! `/cloud renew-hub`), and quietly when the user connects GitHub.
//! Explicit Cloud activation also requires
//! orchestration access, checked by [`crate::hub_switch`].
//!
//! The device extends the hub's grant with the user's own ZID sign-in
//! (`POST /v1/hub/grants/{hub_id}/extend`). aura-api then gives the grant
//! every scope a new grant gets that it lacks (`hub:github`, which a hub
//! granted before Aura's GitHub App moved to aura-api doesn't have) and
//! pushes its end out when it is near. The hub's next call to aura-api has
//! the scope: its client exchanges its token again on a scope refusal. So
//! this does for a running hub what `aura cloud grant-hub` does, without
//! the hub's key or a terminal.
//!
//! ## Invariants
//!
//! - Only a device renews, never the cloud hub itself, and only with the
//!   user's sign-in; nothing runs on the hub's machine.
//! - A grant that is revoked or expired is never revived here: aura-api
//!   refuses, and the user is told the hub has to be made again.

use async_trait::async_trait;
use aura_hub_client::{DeviceApi, GrantView, HubApiError, HubView};

/// The scope a hub needs for GitHub tokens through aura-api.
pub const GITHUB_SCOPE: &str = "hub:github";

/// What renewing did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renewed {
    /// The hub whose grant was renewed.
    pub hub_id: String,
    /// Whether the grant now lets the hub ask for GitHub tokens.
    pub github: bool,
    /// When the grant ends now, Unix milliseconds.
    pub expires_at_ms: i64,
}

/// Why the hub's access wasn't renewed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenewError {
    /// No ZID sign-in on this device.
    #[error("sign in to Aura first: renewing needs your own sign-in")]
    SignedOut,
    /// The user has no cloud hub that runs.
    #[error(
        "you have no cloud hub to renew; flipping a channel coordinator's switch to Cloud makes one"
    )]
    NoCloudHub,
    /// The grant is revoked or expired: only a new hub fixes that.
    #[error("your cloud hub's access was revoked or has expired, so it can't be renewed: the hub has to be made again")]
    NotLive,
    /// aura-api couldn't be reached or refused for another reason.
    #[error("aura-api: {0}")]
    Api(String),
}

/// aura-api's hub routes a renewal uses, as the user calls them.
#[async_trait]
pub trait HubGrants: Send + Sync {
    /// The user's hub row, retired or not.
    async fn hub(&self, zid: &str) -> Result<Option<HubView>, HubApiError>;
    /// Extend `hub_id`'s grant, adding the scopes it lacks.
    async fn extend(&self, zid: &str, hub_id: &str) -> Result<GrantView, HubApiError>;
}

#[async_trait]
impl HubGrants for DeviceApi {
    async fn hub(&self, zid: &str) -> Result<Option<HubView>, HubApiError> {
        DeviceApi::hub(self, zid).await
    }

    async fn extend(&self, zid: &str, hub_id: &str) -> Result<GrantView, HubApiError> {
        DeviceApi::extend(self, zid, hub_id).await
    }
}

/// Renew the user's cloud hub's grant through `api` with their ZID token
/// `zid`.
///
/// # Errors
/// [`RenewError`]: no cloud hub, a grant that isn't live, or aura-api's
/// trouble.
pub async fn renew(api: &dyn HubGrants, zid: &str) -> Result<Renewed, RenewError> {
    let hub = api
        .hub(zid)
        .await
        .map_err(|error| RenewError::Api(error.to_string()))?
        .filter(is_cloud_hub)
        .ok_or(RenewError::NoCloudHub)?;
    let grant = api
        .extend(zid, &hub.hub_id)
        .await
        .map_err(|error| refusal(&error))?;
    if grant.revoked_at_ms.is_some() {
        return Err(RenewError::NotLive);
    }
    tracing::info!(hub_id = %hub.hub_id, scopes = %grant.scopes.join(" "), "Renewed the cloud hub's grant");
    Ok(Renewed {
        github: grant.scopes.iter().any(|scope| scope == GITHUB_SCOPE),
        hub_id: hub.hub_id,
        expires_at_ms: grant.expires_at_ms,
    })
}

/// How close to its expiry the ZID access token is renewed first.
const TOKEN_MARGIN_SECS: i64 = 60;

/// [`renew`] at aura-api's configured origin, signed in as `auth`'s ZID
/// session.
///
/// # Errors
/// [`RenewError::SignedOut`] without a sign-in; else as [`renew`].
pub async fn renew_signed_in(auth: &aura_auth::AuthManager) -> Result<Renewed, RenewError> {
    let Ok(Some(zid)) = auth.zid_access_token(TOKEN_MARGIN_SECS).await else {
        return Err(RenewError::SignedOut);
    };
    let origin = aura_config::aura_api_env::aura_api_origin();
    let api = DeviceApi::new(&origin, aura_hub_client::TIMEOUT)
        .map_err(|error| RenewError::Api(error.to_string()))?;
    renew(&api, &zid).await
}

/// Whether `hub` is a cloud hub that hasn't been given up.
fn is_cloud_hub(hub: &HubView) -> bool {
    hub.state != "retired" && hub.machine.as_deref().is_some_and(|m| !m.is_empty())
}

/// aura-api's refusal of the extend as a [`RenewError`]: a grant that
/// isn't live is refused as taken (409), one that isn't there as 404.
fn refusal(error: &HubApiError) -> RenewError {
    match error {
        HubApiError::Refused { status: 409, .. } => RenewError::NotLive,
        HubApiError::Refused { status: 404, .. } => RenewError::NoCloudHub,
        _ => RenewError::Api(error.to_string()),
    }
}

/// What to tell the user once [`renew`] ran.
#[must_use]
pub fn describe(renewed: &Result<Renewed, RenewError>) -> String {
    match renewed {
        Ok(Renewed { github: true, .. }) => "Renewed your cloud hub's access: it can get GitHub \
             tokens through Aura's GitHub App again, starting with its next push."
            .to_string(),
        Ok(Renewed { github: false, .. }) => "Renewed your cloud hub's access, but aura-api \
             didn't give it GitHub access; it may run an older aura-api. Try again later."
            .to_string(),
        Err(error) => format!("Could not renew your cloud hub's access: {error}."),
    }
}

#[cfg(test)]
#[path = "hub_renew_tests.rs"]
mod tests;
