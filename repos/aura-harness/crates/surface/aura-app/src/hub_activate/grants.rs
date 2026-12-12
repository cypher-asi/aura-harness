//! [`HubGrants`] and [`HubAccount`] over aura-api's hub routes with the
//! user's own zID token (`aura-hub-client`'s [`DeviceApi`]).

use async_trait::async_trait;
use aura_engine_cloud::hub_host::activate::{HubGrant, HubGrants, HubRegistration};
use aura_hub_client::{DeviceApi, HubApiError, Jwk};
use serde_json::json;

/// The user's hub as aura-api's `hubs` row has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HubRow {
    /// Its id.
    pub hub_id: String,
    /// `activating`, `active`, `moving` or `retired`.
    pub state: String,
    /// The boxd machine a cloud hub runs on; `None` for a local hub.
    pub machine: Option<String>,
}

impl HubRow {
    /// Whether it is a cloud hub that runs: active, on a machine. An
    /// `activating` row is a run that stopped part way, or a hub that
    /// hasn't said it is up yet; activating again finishes it.
    #[must_use]
    pub fn is_running_cloud_hub(&self) -> bool {
        self.state == "active" && self.machine.as_deref().is_some_and(|m| !m.is_empty())
    }
}

/// The user's hub as aura-api has it (`GET /v1/hub`), with their own zID
/// sign-in.
#[async_trait]
pub trait HubAccount: Send + Sync {
    /// The user's live hub, if any.
    ///
    /// # Errors
    /// aura-api's answer, as a sentence.
    async fn current_hub(&self) -> Result<Option<HubRow>, String>;
}

/// A device registering and granting the user's cloud hub.
#[derive(Debug, Clone)]
pub struct DeviceGrants {
    api: DeviceApi,
    origin: String,
    zid: String,
}

impl DeviceGrants {
    /// Calls to aura-api at `origin` with the zID token `zid`, which must
    /// be under 10 minutes old for a grant.
    ///
    /// # Errors
    /// When the HTTP client can't be built.
    pub fn new(origin: &str, zid: &str) -> Result<Self, HubApiError> {
        Ok(Self {
            api: DeviceApi::new(origin, aura_hub_client::TIMEOUT)?,
            origin: origin.trim_end_matches('/').to_string(),
            zid: zid.to_string(),
        })
    }
}

/// aura-api's refusal, with what the user does about the ones they can.
fn explain(err: &HubApiError) -> String {
    match err {
        HubApiError::Refused { code, .. } if code == "HUB_TAKEN" => format!(
            "{err}. Another live hub holds your account; stop it (or wait 10 minutes after \
             it stops) and run this again"
        ),
        HubApiError::Refused { code, .. } if code == "FRESH_SIGN_IN_REQUIRED" => {
            format!("{err}. Sign in again (aura login) and run this again")
        }
        _ => err.to_string(),
    }
}

#[async_trait]
impl HubAccount for DeviceGrants {
    async fn current_hub(&self) -> Result<Option<HubRow>, String> {
        let row = self.api.hub(&self.zid).await.map_err(|e| explain(&e))?;
        Ok(row.map(|row| HubRow {
            hub_id: row.hub_id,
            state: row.state,
            machine: row.machine,
        }))
    }
}

#[async_trait]
impl HubGrants for DeviceGrants {
    async fn hub_id(&self, hub: &HubRegistration) -> Result<String, String> {
        let current = self.api.hub(&self.zid).await.map_err(|e| explain(&e))?;
        if let Some(current) = current {
            if current.machine.as_deref() == Some(hub.machine.as_str()) {
                return Ok(current.hub_id);
            }
        }
        let mut registration = json!({
            "kind": "cloud",
            "state": "activating",
            "machine": hub.machine,
            "domain": hub.domain,
        });
        if !hub.region.is_empty() {
            registration["region"] = json!(hub.region);
        }
        self.api
            .register(&self.zid, &registration)
            .await
            .map(|registered| registered.hub_id)
            .map_err(|e| explain(&e))
    }

    async fn grant(&self, hub_id: &str, public_key: &str) -> Result<HubGrant, String> {
        let jwk = parse_hub_key(public_key).map_err(|why| format!("the hub's key: {why}"))?;
        let grant = self
            .api
            .grant(&self.zid, hub_id, &jwk)
            .await
            .map_err(|e| explain(&e))?;
        Ok(HubGrant {
            hub_id: grant.hub_id,
            user: grant.user,
            api: self.origin.clone(),
        })
    }
}

/// The key as `aura hub key` prints it (`{"jwk":..,"jkt":..}`), or the
/// JWK alone.
///
/// # Errors
/// When it isn't JSON or isn't an Ed25519 JWK.
pub fn parse_hub_key(raw: &str) -> Result<Jwk, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|_| "the key is not JSON".to_string())?;
    let jwk = value.get("jwk").cloned().unwrap_or(value);
    serde_json::from_value(jwk).map_err(|_| "the key is not an Ed25519 JWK".to_string())
}
