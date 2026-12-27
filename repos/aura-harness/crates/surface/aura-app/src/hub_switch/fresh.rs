//! [`AuraApiHubs`]: aura-api's cloud hub routes with a ZID token renewed
//! for each call. Making the hub takes minutes and aura-api takes it only
//! from a sign-in under 10 minutes old, so a token read once at the start
//! could be too old by the end.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_hub_client::{DeviceApi, HubApiError};

use super::{CloudHubView, CloudHubs, HubRow, HubSwitch, Poll, StepError};

/// How far ahead the token is renewed: a token renewed with under 5.5 of
/// its 15 minutes left is at most 9.5 minutes old.
const FRESH_MARGIN_SECS: i64 = 330;

/// How long one make call may take: aura-api runs steps for about 40 s
/// per call.
const MAKE_TIMEOUT: Duration = Duration::from_secs(75);

/// The user calling aura-api's cloud hub routes with their ZID sign-in.
pub struct AuraApiHubs {
    auth: Arc<AuthManager>,
    owner: aura_core_auth::Owner,
    origin: String,
}

impl AuraApiHubs {
    /// Calls to aura-api at `origin` as `auth`'s ZID user.
    #[must_use]
    pub fn new(auth: Arc<AuthManager>, origin: &str) -> Self {
        Self {
            owner: auth.owner(),
            auth,
            origin: origin.to_string(),
        }
    }

    /// A ZID token fresh enough for a make.
    async fn token(&self) -> Result<zeroize::Zeroizing<String>, StepError> {
        let token = self
            .auth
            .zid_access_token(FRESH_MARGIN_SECS)
            .await
            .map_err(|err| StepError::Unreachable(format!("renewing your ZID sign-in: {err}")))?
            .ok_or_else(|| StepError::Refused(aura_config::ZID_REQUIRED_NOTICE.to_string()))?;
        // Placement and follower setup run in the background. A delayed
        // callback must never activate or grant access to the next account.
        if self.auth.owner() != self.owner {
            return Err(StepError::Refused("The signed-in account changed.".into()));
        }
        Ok(token)
    }

    fn api(&self, timeout: Duration) -> Result<DeviceApi, StepError> {
        DeviceApi::new(&self.origin, timeout).map_err(|err| StepError::Refused(err.to_string()))
    }
}

#[async_trait]
impl CloudHubs for AuraApiHubs {
    async fn running(&self) -> Result<Option<HubRow>, String> {
        let token = self.token().await.map_err(|err| err.to_string())?;
        let api = self
            .api(aura_hub_client::TIMEOUT)
            .map_err(|err| err.to_string())?;
        let row = api.hub(&token).await.map_err(|err| explain(&err))?;
        Ok(row.map(|row| HubRow {
            hub_id: row.hub_id,
            state: row.state,
            machine: row.machine,
        }))
    }

    async fn make_step(&self) -> Result<CloudHubView, StepError> {
        let token = self.token().await?;
        self.api(MAKE_TIMEOUT)?
            .make_cloud_hub(&token)
            .await
            .map_err(|err| step_error(&err))
    }

    async fn orchestrate(&self, hub_id: &str) -> Result<(), String> {
        let token = self.token().await.map_err(|err| err.to_string())?;
        self.api(aura_hub_client::TIMEOUT)
            .map_err(|err| err.to_string())?
            .ensure_orchestration(&token, hub_id)
            .await
            .map(|_| ())
            .map_err(|err| explain(&err))
    }

    async fn sleep(&self) -> Result<Option<CloudHubView>, StepError> {
        let token = self.token().await?;
        match self
            .api(aura_hub_client::TIMEOUT)?
            .sleep_cloud_hub(&token)
            .await
        {
            Ok(view) => Ok(Some(view)),
            Err(HubApiError::Refused { status: 404, .. }) => Ok(None),
            Err(err) => Err(step_error(&err)),
        }
    }
}

/// A failed call as a [`StepError`]: only one that didn't reach aura-api
/// is worth another try.
fn step_error(err: &HubApiError) -> StepError {
    match err {
        HubApiError::Transport(_) => StepError::Unreachable(err.to_string()),
        _ => StepError::Refused(explain(err)),
    }
}

/// aura-api's answer, with what the user does about the refusals they
/// can do something about.
#[must_use]
pub(crate) fn explain(err: &HubApiError) -> String {
    let HubApiError::Refused { code, .. } = err else {
        return err.to_string();
    };
    match code.as_str() {
        "FRESH_SIGN_IN_REQUIRED" | "UNAUTHORIZED" => {
            format!("{err}. Sign in again (aura login) and try again")
        }
        "TOO_MANY_HUBS" => {
            format!("{err}. Too many cloud hubs were made today; try again tomorrow")
        }
        "HUB_RELEASE_UNAVAILABLE" => {
            format!("{err}. No cloud hub release is available right now; try again later")
        }
        "CLOUD_ORG_SHARED" => format!(
            "{err}. Another user's hub runs in Aura's boxd org; a second user's hub waits until \
             each user has an org of their own"
        ),
        "CLOUD_HUBS_UNAVAILABLE" => {
            format!("{err}. aura-api can't make cloud hubs right now; try again later")
        }
        _ => err.to_string(),
    }
}

impl HubSwitch {
    /// The cloud hub of `auth`'s signed-in user, at aura-api's configured
    /// origin. Needs no boxd key on this computer.
    #[must_use]
    pub fn for_user(auth: Arc<AuthManager>) -> Self {
        let origin = aura_config::aura_api_env::DEFAULT_AURA_API_URL;
        Self {
            hubs: Arc::new(AuraApiHubs::new(auth, origin)),
            poll: Poll::default(),
        }
    }
}
