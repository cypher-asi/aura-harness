//! [`ApiRepoTokens`]: repository tokens of Aura's one GitHub App, minted
//! by a [`TokenBroker`] (aura-api, which holds the App's key) for the
//! signed-in user, so this hub never holds a private key.
//!
//! The broker is asked for a member's, the merge queue runner's or a
//! read-only token ([`BrokerAccess`]), for one repository, pinned to its
//! immutable id when known. Only the runner's ([`BrokerAccess::Land`])
//! carries `workflows` and commit `statuses` write; a land token without
//! `statuses` (the installation hasn't granted it) still lands, logged,
//! but can't post the `aura/merge-queue` status.
//!
//! ## Invariants
//!
//! - Tokens are [`Zeroizing`] and never logged; [`BrokerToken`]'s and
//!   [`RepoToken`]'s `Debug` hide them.
//! - A grant must name the repository asked for, and its id the pin.
//! - The types here are plain: the broker's wire client lives with its
//!   caller, which adapts it to [`TokenBroker`].

use std::sync::Arc;

use async_trait::async_trait;
use parking_lot::Mutex;
use zeroize::Zeroizing;

use super::{
    rest, BotIdentity, GithubError, RepoIdentity, RepoRef, RepoToken, RepoTokens, API_BASE,
};

/// What a token from the broker may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrokerAccess {
    /// A member's (an agent's): `contents` and `pull_requests` write.
    Member,
    /// The merge queue runner's: a member's, `workflows` and `statuses`
    /// write.
    Land,
    /// `contents: read` alone.
    Read,
}

impl BrokerAccess {
    /// `member`, `land` or `read`, for logs.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Land => "land",
            Self::Read => "read",
        }
    }
}

/// One token asked of the broker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerAsk {
    /// The repository, by name.
    pub repo: RepoRef,
    /// Its immutable GitHub id, when pinned: the token is restricted to it.
    pub repository_id: Option<u64>,
    /// What the token may do.
    pub access: BrokerAccess,
}

/// A token the broker minted.
pub struct BrokerToken {
    /// The installation token (`ghs_…`); never logged.
    pub token: Zeroizing<String>,
    /// When GitHub stops accepting it, Unix milliseconds.
    pub expires_at_ms: u64,
    /// The repository GitHub scoped it to.
    pub repository_id: u64,
    /// That repository's `owner/name` now.
    pub full_name: String,
    /// Whether it carries `workflows` write.
    pub workflows: bool,
    /// Whether it carries commit `statuses` write.
    pub statuses: bool,
}

impl std::fmt::Debug for BrokerToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrokerToken")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("repository_id", &self.repository_id)
            .field("full_name", &self.full_name)
            .field("workflows", &self.workflows)
            .field("statuses", &self.statuses)
            .finish_non_exhaustive()
    }
}

/// The App the broker mints for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokerApp {
    /// Its slug (`cypher-asi-aura`).
    pub slug: String,
    /// Its bot account's GitHub id, when known.
    pub bot_id: Option<u64>,
}

/// Why the broker gave no token.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BrokerError {
    /// The signed-in user hasn't connected their GitHub account.
    #[error("the GitHub account isn't connected to Aura")]
    NotConnected,
    /// The App isn't installed on the repository.
    #[error("the GitHub App isn't installed on the repository")]
    NotInstalled {
        /// Where to install it, when known.
        install_url: Option<String>,
    },
    /// The user may not have that access to the repository.
    #[error("no access: {message}")]
    NoAccess {
        /// Why.
        message: String,
    },
    /// The broker can't mint now (no App configured there, or down).
    #[error("GitHub tokens are unavailable: {message}")]
    Unavailable {
        /// Why.
        message: String,
    },
    /// The broker couldn't be asked, or answered with an error.
    #[error("GitHub token mint failed: {message}")]
    Failed {
        /// Why.
        message: String,
    },
}

/// Where [`ApiRepoTokens`] gets the App and its tokens: aura-api.
#[async_trait]
pub trait TokenBroker: Send + Sync {
    /// The App tokens are minted for.
    ///
    /// # Errors
    /// When the broker can't be asked or has no App.
    async fn app(&self) -> Result<BrokerApp, BrokerError>;

    /// A token as `ask` says.
    ///
    /// # Errors
    /// When the broker refuses it or can't be asked.
    async fn mint(&self, ask: BrokerAsk) -> Result<BrokerToken, BrokerError>;
}

/// [`RepoTokens`] over a [`TokenBroker`]; repository lookups
/// ([`RepoTokens::identify`]) go to GitHub with the minted token.
pub struct ApiRepoTokens {
    broker: Arc<dyn TokenBroker>,
    http: reqwest::Client,
    api: String,
    /// The App's bot, once the broker named it.
    identity: Mutex<Option<BotIdentity>>,
}

impl std::fmt::Debug for ApiRepoTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiRepoTokens")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

impl ApiRepoTokens {
    /// Tokens from `broker`, with lookups over [`API_BASE`].
    ///
    /// # Errors
    /// When the HTTP client can't be built.
    pub fn new(broker: Arc<dyn TokenBroker>) -> Result<Self, GithubError> {
        Self::with_api(broker, API_BASE)
    }

    /// Tokens from `broker`, with lookups over the API at `api` (a test
    /// server).
    ///
    /// # Errors
    /// When the HTTP client can't be built.
    pub fn with_api(
        broker: Arc<dyn TokenBroker>,
        api: impl Into<String>,
    ) -> Result<Self, GithubError> {
        Ok(Self {
            broker,
            http: rest::client()?,
            api: api.into().trim_end_matches('/').to_string(),
            identity: Mutex::new(None),
        })
    }

    /// A token for `repo` (restricted to `id` when given) with `access`.
    async fn ask(
        &self,
        repo: &RepoRef,
        id: Option<u64>,
        access: BrokerAccess,
    ) -> Result<RepoToken, GithubError> {
        let ask = BrokerAsk {
            repo: repo.clone(),
            repository_id: id,
            access,
        };
        let minted = self
            .broker
            .mint(ask)
            .await
            .map_err(|err| self.refusal(err, Some(repo)))?;
        let (workflows, statuses) = (minted.workflows, minted.statuses);
        if access != BrokerAccess::Land && (workflows || statuses) {
            return Err(GithubError::InvalidResponse {
                op: "mint",
                message: "GitHub grant exceeds requested permissions".into(),
            });
        }
        let token = grant(repo, id, minted)?;
        tracing::info!(
            repo = %token.canonical,
            repository_id = token.repository_id,
            access = access.as_str(),
            workflows,
            statuses,
            "minted repository-scoped GitHub App token through aura-api"
        );
        if access == BrokerAccess::Land && !statuses {
            tracing::info!(
                repo = %token.canonical,
                "the App's installation doesn't grant Commit statuses write, so the merge \
                 queue lands without posting aura/merge-queue; once granted on GitHub, the \
                 next mint has it"
            );
        }
        Ok(token)
    }

    /// The [`GithubError`] for the broker's `err` about `repo`.
    fn refusal(&self, err: BrokerError, repo: Option<&RepoRef>) -> GithubError {
        const OP: &str = "mint";
        let repo = repo.map(RepoRef::full_name).unwrap_or_default();
        match err {
            BrokerError::NotConnected => GithubError::NotConnected { repo },
            BrokerError::NotInstalled { install_url } => GithubError::NotInstalled {
                repo,
                install_url: install_url.or_else(|| {
                    let known = self.identity.lock();
                    known.as_ref().map(BotIdentity::install_url)
                }),
            },
            BrokerError::NoAccess { message } => GithubError::Api {
                op: OP,
                status: 403,
                message,
            },
            BrokerError::Unavailable { message } | BrokerError::Failed { message } => {
                GithubError::Transport { op: OP, message }
            }
        }
    }
}

/// `minted` as the token for `repo` (pinned to `id` when given): it must
/// name that repository, by a well-formed name, and carry a token.
fn grant(repo: &RepoRef, id: Option<u64>, minted: BrokerToken) -> Result<RepoToken, GithubError> {
    let invalid = |message: String| GithubError::InvalidResponse {
        op: "mint",
        message,
    };
    if minted.token.is_empty() {
        return Err(invalid("no token".into()));
    }
    if minted.repository_id == 0
        || id.is_some_and(|expected| expected != minted.repository_id)
        || !minted.full_name.eq_ignore_ascii_case(&repo.full_name())
    {
        return Err(invalid(format!("unexpected repository grant for {repo}")));
    }
    let canonical = RepoRef::from_full_name(&minted.full_name)
        .ok_or_else(|| invalid("invalid repository full_name".into()))?;
    Ok(RepoToken {
        repository_id: minted.repository_id,
        canonical,
        token: minted.token,
        expires_at_ms: minted.expires_at_ms,
    })
}

#[async_trait]
impl RepoTokens for ApiRepoTokens {
    async fn identity(&self) -> Result<BotIdentity, GithubError> {
        if let Some(identity) = self.identity.lock().clone() {
            return Ok(identity);
        }
        let app = self
            .broker
            .app()
            .await
            .map_err(|err| self.refusal(err, None))?;
        if !rest::is_slug(&app.slug) {
            return Err(GithubError::InvalidResponse {
                op: "app lookup",
                message: format!("app slug {:?}", app.slug),
            });
        }
        let identity = BotIdentity {
            slug: app.slug,
            account_id: app.bot_id,
        };
        *self.identity.lock() = Some(identity.clone());
        Ok(identity)
    }

    async fn mint(&self, repo: &RepoRef) -> Result<RepoToken, GithubError> {
        self.ask(repo, None, BrokerAccess::Member).await
    }

    async fn mint_id(&self, repo: &RepoRef, id: u64) -> Result<RepoToken, GithubError> {
        self.ask(repo, Some(id), BrokerAccess::Member).await
    }

    async fn mint_land(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.ask(repo, id, BrokerAccess::Land).await
    }

    async fn mint_read(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.ask(repo, id, BrokerAccess::Read).await
    }

    async fn identify(&self, repo: &RepoRef, via: &RepoToken) -> Result<RepoIdentity, GithubError> {
        rest::identify(&self.http, &self.api, repo, via).await
    }
}

#[cfg(test)]
mod tests;
