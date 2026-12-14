//! [`GithubUser`]: the user's own GitHub calls to aura-api, which
//! `/github` makes, and [`UserApi`], which makes them with the ZID
//! sign-in. A cloud hub without one reads the link as itself (its grant's
//! `hub:github`) but can't connect, protect or disconnect.

use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_hub_client::github::{ConnectStart, Connections, ProtectAsk, Protection};
use aura_hub_client::{DeviceApi, HubApi, HubApiError};
use std::sync::Arc;
use tracing::debug;
use zeroize::Zeroizing;

/// How close to its expiry the ZID access token is renewed before a call.
const TOKEN_MARGIN_SECS: i64 = 60;

/// Why a `/github` call wasn't answered.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum AskError {
    /// No ZID sign-in here, and no cloud hub grant to read with.
    SignedOut,
    /// A cloud hub without a ZID sign-in: only a signed-in device can.
    DeviceOnly,
    /// aura-api refused, or couldn't be reached.
    Api(HubApiError),
}

/// The calls `/github` makes, as the user.
#[async_trait]
pub(super) trait GithubUser: Send + Sync {
    /// Start linking the user's GitHub account.
    async fn connect(&self) -> Result<ConnectStart, AskError>;
    /// The link and the repositories it reaches.
    async fn connections(&self) -> Result<Connections, AskError>;
    /// Forget the link.
    async fn disconnect(&self) -> Result<(), AskError>;
    /// Make a branch land only through the merge queue.
    async fn protect(&self, ask: &ProtectAsk) -> Result<Protection, AskError>;
}

/// [`GithubUser`] over aura-api: the ZID sign-in's, else the cloud hub's
/// grant's for reading the link.
pub(super) struct UserApi {
    device: Result<DeviceApi, HubApiError>,
    auth: Arc<AuthManager>,
    hub: Option<Arc<HubApi>>,
}

impl UserApi {
    /// Calls to aura-api at `origin` as `auth`'s ZID session, falling back
    /// to `hub` (a cloud hub's client) to read the link.
    pub(super) fn new(origin: &str, auth: Arc<AuthManager>, hub: Option<Arc<HubApi>>) -> Self {
        Self {
            device: DeviceApi::new(origin, aura_hub_client::TIMEOUT),
            auth,
            hub,
        }
    }

    /// The device client and the ZID token, when signed in.
    async fn signed_in(&self) -> Result<Option<(&DeviceApi, Zeroizing<String>)>, AskError> {
        let token = match self.auth.zid_access_token(TOKEN_MARGIN_SECS).await {
            Ok(token) => token,
            Err(error) => {
                debug!(%error, "No ZID token for /github");
                None
            }
        };
        let Some(token) = token else {
            return Ok(None);
        };
        let device = self.device.as_ref().map_err(|e| AskError::Api(e.clone()))?;
        Ok(Some((device, token)))
    }

    /// The device client and the ZID token, or why a device must ask.
    async fn device(&self) -> Result<(&DeviceApi, Zeroizing<String>), AskError> {
        match self.signed_in().await? {
            Some(signed_in) => Ok(signed_in),
            None if self.hub.is_some() => Err(AskError::DeviceOnly),
            None => Err(AskError::SignedOut),
        }
    }
}

#[async_trait]
impl GithubUser for UserApi {
    async fn connect(&self) -> Result<ConnectStart, AskError> {
        let (api, zid) = self.device().await?;
        api.github_connect(&zid).await.map_err(AskError::Api)
    }

    async fn connections(&self) -> Result<Connections, AskError> {
        if let Some((api, zid)) = self.signed_in().await? {
            return api.github_connections(&zid).await.map_err(AskError::Api);
        }
        match &self.hub {
            Some(hub) => hub.github_connections().await.map_err(AskError::Api),
            None => Err(AskError::SignedOut),
        }
    }

    async fn disconnect(&self) -> Result<(), AskError> {
        let (api, zid) = self.device().await?;
        api.github_disconnect(&zid).await.map_err(AskError::Api)
    }

    async fn protect(&self, ask: &ProtectAsk) -> Result<Protection, AskError> {
        let (api, zid) = self.device().await?;
        api.github_protect(&zid, ask).await.map_err(AskError::Api)
    }
}
