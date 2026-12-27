//! Aura's one GitHub App's repository tokens, minted by aura-api for this
//! hub ([`aura_engine_cloud::TokenBroker`]): aura-api holds the App's
//! key, so no hub ever does.
//!
//! - [`ZidBroker`]: a hub on the user's own computer asks with their ZID
//!   sign-in (`aura login`).
//! - [`HubBroker`]: a cloud hub asks as itself, with its grant
//!   ([`crate::hub_access`]), which needs the `hub:github` scope.
//!
//! [`install`] gives a [`CloudHub`] its broker. The self-hosting override
//! (`AURA_GITHUB_APP_*`) is unavailable on a grant-backed hub.
//!
//! # Invariants
//!
//! - Tokens are never logged: [`MintedToken`]'s and [`BrokerToken`]'s
//!   `Debug` hide them, and a minted token goes straight into
//!   [`Zeroizing`].
//! - aura-api's refusals map onto [`BrokerError`] by their stable codes
//!   ([`refusal`]); anything else is [`BrokerError::Failed`].

use crate::cloud::CloudHub;
use async_trait::async_trait;
use aura_auth::AuthManager;
use aura_engine_cloud::{
    ApiRepoTokens, BrokerAccess, BrokerApp, BrokerAsk, BrokerError, BrokerToken, TokenBroker,
};
use aura_hub_client::github::{codes, AppView, MintedToken, TokenAccess, TokenAsk};
use aura_hub_client::{DeviceApi, HubApi, HubApiError};
use std::sync::Arc;
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

/// How close to its expiry the ZID access token is renewed before a mint.
const TOKEN_MARGIN_SECS: i64 = 60;

/// What a signed-out user is told when a push needs a token.
pub(crate) const SIGN_IN: &str = "sign in to Aura (aura login) to push to GitHub";

/// Who asks aura-api for tokens, for what a refusal tells the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asker {
    /// The user, with their ZID sign-in
    User,
    /// A cloud hub, with its grant
    CloudHub,
}

/// Tokens asked for with the user's ZID sign-in.
pub(crate) struct ZidBroker {
    api: DeviceApi,
    auth: Arc<AuthManager>,
}

impl ZidBroker {
    /// A broker at aura-api's `origin`, signed in as `auth`'s ZID session.
    ///
    /// # Errors
    /// When the HTTP client can't be built.
    pub(crate) fn new(origin: &str, auth: Arc<AuthManager>) -> Result<Self, HubApiError> {
        Ok(Self {
            api: DeviceApi::new(origin, aura_hub_client::TIMEOUT)?,
            auth,
        })
    }

    /// The ZID access token, or why there is none.
    async fn bearer(&self) -> Result<Zeroizing<String>, BrokerError> {
        let unavailable = || BrokerError::Unavailable {
            message: SIGN_IN.to_string(),
        };
        match self.auth.zid_access_token(TOKEN_MARGIN_SECS).await {
            Ok(Some(token)) => Ok(token),
            Ok(None) => Err(unavailable()),
            Err(error) => {
                debug!(%error, "No ZID token for GitHub tokens");
                Err(unavailable())
            }
        }
    }
}

#[async_trait]
impl TokenBroker for ZidBroker {
    async fn app(&self) -> Result<BrokerApp, BrokerError> {
        let zid = self.bearer().await?;
        let app = self.api.github_app(&zid).await;
        app.map(broker_app).map_err(|e| refusal(&e, Asker::User))
    }

    async fn mint(&self, ask: BrokerAsk) -> Result<BrokerToken, BrokerError> {
        let zid = self.bearer().await?;
        let minted = self.api.github_token(&zid, &token_ask(&ask)).await;
        minted
            .map(broker_token)
            .map_err(|e| refusal(&e, Asker::User))
    }
}

/// Tokens asked for by a cloud hub, as itself.
pub(crate) struct HubBroker {
    api: Arc<HubApi>,
}

impl HubBroker {
    pub(crate) const fn new(api: Arc<HubApi>) -> Self {
        Self { api }
    }
}

#[async_trait]
impl TokenBroker for HubBroker {
    async fn app(&self) -> Result<BrokerApp, BrokerError> {
        let body = self
            .api
            .call(reqwest::Method::GET, "/v1/github/app", None)
            .await
            .map_err(|e| refusal(&e, Asker::CloudHub))?;
        let app: AppView = serde_json::from_value(body).map_err(|e| BrokerError::Failed {
            message: format!("aura-api's answer was malformed: the GitHub App: {e}"),
        })?;
        Ok(broker_app(app))
    }

    async fn mint(&self, ask: BrokerAsk) -> Result<BrokerToken, BrokerError> {
        let minted = self.api.github_token(&token_ask(&ask)).await;
        minted
            .map(broker_token)
            .map_err(|e| refusal(&e, Asker::CloudHub))
    }
}

/// A cloud hub requests repository grants as itself. The desktop can
/// use a self-hosted GitHub App or its ZID sign-in.
pub(crate) fn install(hub: &CloudHub, cloud_hub: bool, auth: &Arc<AuthManager>) {
    if hub.grant_backed() {
        // No desktop fallback, including when opening the grant or building
        // the client fails. Clear any self-hosting override on this hub.
        hub.set_repo_tokens(None);
    } else if hub.has_env_github_app() {
        info!("GitHub tokens come from this hub's own GitHub App (AURA_GITHUB_APP_*)");
        return;
    }
    let broker: Arc<dyn TokenBroker> = match crate::hub_access::client().filter(|_| cloud_hub) {
        Some(api) => {
            info!("GitHub tokens come from aura-api, asked for by this cloud hub's grant");
            Arc::new(HubBroker::new(api))
        }
        None if hub.grant_backed() => {
            warn!("No GitHub tokens: cloud hub grant unavailable");
            return;
        }
        None => {
            let origin = aura_config::aura_api_env::aura_api_origin();
            match ZidBroker::new(&origin, Arc::clone(auth)) {
                Ok(broker) => {
                    info!(%origin, "GitHub tokens come from aura-api, asked for with the ZID sign-in");
                    Arc::new(broker)
                }
                Err(error) => {
                    warn!(%error, "No GitHub tokens: aura-api's client could not be built");
                    return;
                }
            }
        }
    };
    match ApiRepoTokens::new(broker) {
        Ok(tokens) => hub.set_repo_tokens(Some(Arc::new(tokens))),
        Err(error) => warn!(%error, "No GitHub tokens: GitHub's client could not be built"),
    }
}

fn broker_app(app: AppView) -> BrokerApp {
    BrokerApp {
        slug: app.slug,
        bot_id: app.bot_id,
    }
}

fn token_ask(ask: &BrokerAsk) -> TokenAsk {
    TokenAsk {
        repo: ask.repo.full_name(),
        repository_id: ask.repository_id,
        access: match ask.access {
            BrokerAccess::Member => TokenAccess::Member,
            BrokerAccess::Land => TokenAccess::Land,
            BrokerAccess::Read => TokenAccess::Read,
        },
    }
}

fn broker_token(minted: MintedToken) -> BrokerToken {
    let MintedToken {
        token,
        expires_at_ms,
        repository_id,
        full_name,
        workflows,
        statuses,
    } = minted;
    BrokerToken {
        token: Zeroizing::new(token),
        expires_at_ms,
        repository_id,
        full_name,
        workflows,
        statuses,
    }
}

/// The [`BrokerError`] for aura-api's `error`, asked by `asker`.
pub(crate) fn refusal(error: &HubApiError, asker: Asker) -> BrokerError {
    let HubApiError::Refused {
        status,
        code,
        message,
        detail,
    } = error
    else {
        return BrokerError::Failed {
            message: error.to_string(),
        };
    };
    let unavailable = |message: String| BrokerError::Unavailable { message };
    match (code.as_str(), *status) {
        (codes::NOT_CONNECTED, _) => BrokerError::NotConnected,
        (codes::NOT_INSTALLED, _) => BrokerError::NotInstalled {
            install_url: detail["install_url"].as_str().map(str::to_string),
        },
        (codes::NO_ACCESS, _) => BrokerError::NoAccess {
            message: message.clone(),
        },
        (codes::UNAVAILABLE, _) => {
            unavailable(format!("aura-api has no GitHub App set up: {message}"))
        }
        ("INSUFFICIENT_SCOPE", 403) if asker == Asker::CloudHub => unavailable(
            "your cloud hub's access predates GitHub through Aura: in the Aura app on your \
             computer, right-click a channel's coordinator and choose Renew cloud hub access"
                .to_string(),
        ),
        ("HUB_GRANT_NOT_LIVE", _) => unavailable(
            "the cloud hub's grant is revoked or expired: open Aura on a device to grant it again"
                .to_string(),
        ),
        (_, 401) if asker == Asker::User => unavailable(format!(
            "aura-api refused your sign-in ({message}): {SIGN_IN}"
        )),
        (_, 401 | 403) => unavailable(format!("aura-api refused ({code}): {message}")),
        (code, _) if code.starts_with("HUB_") => {
            unavailable(format!("aura-api refused ({code}): {message}"))
        }
        _ => BrokerError::Failed {
            message: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests;
