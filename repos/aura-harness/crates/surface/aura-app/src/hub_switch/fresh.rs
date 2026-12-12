//! [`FreshDevice`]: aura-api's hub routes with a zID token renewed for
//! each call. The switch's activation runs for minutes before its grant,
//! and aura-api takes a grant only from a sign-in under 10 minutes old,
//! so a token read once at the start could be too old by then.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_config::CloudConfig;
use aura_engine_cloud::hub_host::activate::{HubGrant, HubGrants, HubRegistration};

use super::HubSwitch;
use crate::hub_activate::{ActivateError, DeviceBoxd, DeviceGrants, HubAccount, HubRow};

/// How far ahead the token is renewed: a token renewed with under 5.5 of
/// its 15 minutes left is at most 9.5 minutes old.
const FRESH_MARGIN_SECS: i64 = 330;

/// The device calling aura-api as its signed-in user.
pub struct FreshDevice {
    auth: Arc<AuthManager>,
    origin: String,
}

impl FreshDevice {
    /// Calls to aura-api at `origin` as `auth`'s zID user.
    #[must_use]
    pub fn new(auth: Arc<AuthManager>, origin: &str) -> Self {
        Self {
            auth,
            origin: origin.to_string(),
        }
    }

    /// Routes with a token fresh enough for a grant.
    async fn signed_in(&self) -> Result<DeviceGrants, String> {
        let token = self
            .auth
            .zid_access_token(FRESH_MARGIN_SECS)
            .await
            .map_err(|err| format!("renewing your zID sign-in: {err}"))?
            .ok_or_else(|| aura_config::ZID_REQUIRED_NOTICE.to_string())?;
        DeviceGrants::new(&self.origin, &token).map_err(|err| err.to_string())
    }
}

#[async_trait]
impl HubAccount for FreshDevice {
    async fn current_hub(&self) -> Result<Option<HubRow>, String> {
        self.signed_in().await?.current_hub().await
    }
}

#[async_trait]
impl HubGrants for FreshDevice {
    async fn hub_id(&self, hub: &HubRegistration) -> Result<String, String> {
        self.signed_in().await?.hub_id(hub).await
    }

    async fn grant(&self, hub_id: &str, public_key: &str) -> Result<HubGrant, String> {
        self.signed_in().await?.grant(hub_id, public_key).await
    }
}

impl HubSwitch {
    /// The switch of `auth`'s signed-in user on this device: its boxd from
    /// `config`, aura-api at its configured origin, and `cloud_home`.
    ///
    /// # Errors
    /// [`ActivateError::NoBoxdKey`] without a boxd key, or a boxd client
    /// that can't be made.
    pub fn for_user(
        config: &CloudConfig,
        auth: Arc<AuthManager>,
        cloud_home: PathBuf,
    ) -> Result<Self, ActivateError> {
        if !config.is_configured() {
            return Err(ActivateError::NoBoxdKey);
        }
        let api = Arc::new(FreshDevice::new(
            auth,
            &aura_config::aura_api_env::aura_api_origin(),
        ));
        Ok(Self {
            account: Arc::clone(&api) as Arc<dyn HubAccount>,
            grants: api,
            device: DeviceBoxd::from_config(config)?,
            cloud_home,
        })
    }
}
