//! Linking a user's GitHub account: the signed `state` the connect links
//! carry ([`ConnectState`]), what the callback gathers from GitHub, and
//! the signed `pending` the confirm page posts back ([`Pending`]).
//!
//! The confirm step is what stops link-CSRF: a callback only shows a
//! page, and nothing is kept until the user posts it.

use super::api::{GhToken, GithubError};
use super::{with_query, GithubService, SealError, GITHUB_WEB};
use aura_db::{Tenant, Uuid};
use aura_hub_client::github::{ConnectStart, ConnectedRepo};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

/// The kind a connect `state` is sealed as.
pub const STATE_KIND: &str = "state";
/// The kind a confirm page's `pending` is sealed as.
pub const PENDING_KIND: &str = "pending";
/// How long the connect links work.
pub const STATE_SECS: u64 = 15 * 60;
/// How long a confirm page can be posted.
pub const PENDING_SECS: u64 = 10 * 60;
/// Most repositories a confirm page (and a link) carries.
pub const MAX_PENDING_REPOS: usize = 200;
/// Most installations read for one link.
const MAX_INSTALLATIONS: usize = 20;

/// Who started connecting: carried, signed, through GitHub and back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectState {
    pub user_id: Uuid,
    pub org_id: Uuid,
    /// The Aura account, as the confirm page names it.
    pub zos_user_id: String,
    /// Unix seconds.
    pub exp: u64,
    pub nonce: String,
}

impl ConnectState {
    /// The tenant the link goes to.
    #[must_use]
    pub const fn tenant(&self) -> Tenant {
        Tenant {
            org_id: self.org_id,
            user_id: self.user_id,
        }
    }
}

/// A link waiting for the user's confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub user_id: Uuid,
    pub org_id: Uuid,
    pub zos_user_id: String,
    pub github_user_id: u64,
    pub login: String,
    pub repos: Vec<ConnectedRepo>,
    /// Unix seconds.
    pub exp: u64,
}

impl Pending {
    /// The tenant the link goes to.
    #[must_use]
    pub const fn tenant(&self) -> Tenant {
        Tenant {
            org_id: self.org_id,
            user_id: self.user_id,
        }
    }
}

/// Why the callback can't show a confirm page.
#[derive(Debug, thiserror::Error)]
pub enum CallbackError {
    /// The `installation_id` GitHub sent isn't one the user sees.
    #[error("that installation is not one your GitHub account can see")]
    ForeignInstallation,
    /// GitHub refused or failed.
    #[error(transparent)]
    Github(#[from] GithubError),
}

impl GithubService {
    /// The connect links for `tenant`'s user `zos_user_id`, at `now`
    /// (Unix seconds).
    ///
    /// # Errors
    /// [`GithubError`] when GitHub can't name the App, or randomness or
    /// signing fails.
    pub async fn start(
        &self,
        tenant: Tenant,
        zos_user_id: &str,
        now: u64,
    ) -> Result<ConnectStart, GithubError> {
        let app = self.api.app().await?;
        let state = ConnectState {
            user_id: tenant.user_id,
            org_id: tenant.org_id,
            zos_user_id: zos_user_id.to_string(),
            exp: now + STATE_SECS,
            nonce: nonce()?,
        };
        let sealed = self
            .sealer
            .seal(STATE_KIND, &state)
            .map_err(|_| GithubError::Key("the state could not be signed"))?;
        let authorize_url = with_query(
            &format!("{GITHUB_WEB}/login/oauth/authorize"),
            &[
                ("client_id", &self.client_id),
                ("state", &sealed),
                ("redirect_uri", &self.callback_url),
            ],
        );
        Ok(ConnectStart {
            install_url: Self::install_url(&app.slug, Some(&sealed)),
            authorize_url,
            expires_at_ms: i64::try_from(state.exp.saturating_mul(1000)).unwrap_or(i64::MAX),
        })
    }

    /// The `state` a callback brought back, if this App sealed it and it
    /// is current at `now`.
    ///
    /// # Errors
    /// [`SealError`].
    pub fn open_state(&self, state: &str, now: u64) -> Result<ConnectState, SealError> {
        self.sealer.open(STATE_KIND, state, now)
    }

    /// Exchange the callback's `code` and read who the user is on GitHub
    /// and what the App's installations let them reach. `installation_id`,
    /// when GitHub sent one, must be among those installations.
    ///
    /// # Errors
    /// [`CallbackError`].
    pub async fn gather(
        &self,
        state: &ConnectState,
        code: &str,
        installation_id: Option<u64>,
        now: u64,
    ) -> Result<Pending, CallbackError> {
        let token = self.api.exchange_code(code).await?;
        let user = self.api.user(&token).await?;
        let installations = self.api.user_installations(&token).await?;
        if let Some(id) = installation_id {
            if !installations
                .iter()
                .any(|installation| installation.id == id)
            {
                return Err(CallbackError::ForeignInstallation);
            }
        }
        let ids: Vec<u64> = installations
            .iter()
            .take(MAX_INSTALLATIONS)
            .map(|installation| installation.id)
            .collect();
        let repos = self.repos_of(&token, &ids).await?;
        Ok(Pending {
            user_id: state.user_id,
            org_id: state.org_id,
            zos_user_id: state.zos_user_id.clone(),
            github_user_id: user.id,
            login: user.login,
            repos,
            exp: now + PENDING_SECS,
        })
    }

    /// The repositories of `installations` the user's `token` sees, at
    /// most [`MAX_PENDING_REPOS`].
    async fn repos_of(
        &self,
        token: &GhToken,
        installations: &[u64],
    ) -> Result<Vec<ConnectedRepo>, GithubError> {
        let mut repos = Vec::new();
        for id in installations {
            if repos.len() >= MAX_PENDING_REPOS {
                break;
            }
            let found = self.api.installation_repos(token, *id).await?;
            repos.extend(found.into_iter().map(|repo| ConnectedRepo {
                full_name: repo.full_name,
                id: repo.id,
                installation_id: *id,
                permission: repo.role,
            }));
        }
        repos.truncate(MAX_PENDING_REPOS);
        Ok(repos)
    }

    /// `pending`, sealed for the confirm page's form.
    ///
    /// # Errors
    /// [`SealError`] when it can't be encoded.
    pub fn seal_pending(&self, pending: &Pending) -> Result<String, SealError> {
        self.sealer.seal(PENDING_KIND, pending)
    }

    /// The `pending` a confirm form posted, if sealed here and current.
    ///
    /// # Errors
    /// [`SealError`].
    pub fn open_pending(&self, pending: &str, now: u64) -> Result<Pending, SealError> {
        self.sealer.open(PENDING_KIND, pending, now)
    }
}

/// 16 random bytes as hex.
fn nonce() -> Result<String, GithubError> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| GithubError::Key("no randomness for the state"))?;
    Ok(hex::encode(bytes))
}
