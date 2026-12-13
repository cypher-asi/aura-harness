//! The wire of aura-api's GitHub routes (`/v1/github/*`), shared by
//! aura-api, which serves them, and the harness, which calls them.
//!
//! Aura has one GitHub App. aura-api holds its private key; a hub never
//! does. A user links their GitHub account to Aura through the App's
//! install or authorize page ([`ConnectStart`]); from then on their hub
//! asks aura-api for one-repository installation tokens ([`TokenAsk`]),
//! which aura-api mints only while that GitHub user can push to the
//! repository.
//!
//! | Route | Auth | Body | Answer |
//! |---|---|---|---|
//! | `GET /v1/github/app` | none | | [`AppView`] |
//! | `POST /v1/github/connect` | bearer | | [`ConnectStart`] |
//! | `GET /v1/github/callback` | the browser, a signed `state` | | the confirm page |
//! | `POST /v1/github/confirm` | the browser, a signed form | | the done page |
//! | `GET /v1/github/connections` | bearer or hub (`hub:github`) | | [`Connections`] |
//! | `DELETE /v1/github/connections` | bearer | | 204 |
//! | `POST /v1/github/token` | bearer or hub (`hub:github`) | [`TokenAsk`] | [`MintedToken`] |
//! | `POST /v1/github/protect` | bearer | [`ProtectAsk`] | [`Protection`] |
//!
//! Refusals carry these codes ([`codes`]) besides aura-api's usual ones.

use crate::{DeviceApi, HubApi, HubApiError};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The stable codes of the GitHub routes' refusals.
pub mod codes {
    /// 503: aura-api has no GitHub App configured.
    pub const UNAVAILABLE: &str = "GITHUB_UNAVAILABLE";
    /// 404: the caller hasn't linked a GitHub account (`/github connect`).
    pub const NOT_CONNECTED: &str = "GITHUB_NOT_CONNECTED";
    /// 404: the App isn't installed on the repository; the error's
    /// `install_url` says where to install it.
    pub const NOT_INSTALLED: &str = "GITHUB_NOT_INSTALLED";
    /// 403: the linked GitHub user can't push to (or for `read`, read)
    /// the repository, or isn't its admin for `protect`.
    pub const NO_ACCESS: &str = "GITHUB_NO_ACCESS";
    /// 409: Aura can't protect the branch itself; the error's `message`
    /// is the one step the user takes and `url` where.
    pub const MANUAL_STEP: &str = "GITHUB_MANUAL_STEP";
    /// 502: GitHub refused or failed.
    pub const GITHUB_ERROR: &str = "GITHUB_ERROR";
    /// 400: the ask isn't well formed.
    pub const INVALID: &str = "INVALID_GITHUB_ASK";
}

/// The commit status the merge queue posts, which a protected target
/// requires (`repos/aura-harness/docs/merge-queue-runner.md`).
pub const QUEUE_STATUS_CONTEXT: &str = "aura/merge-queue";

/// The name of the ruleset `protect` keeps on a repository.
pub const RULESET_NAME: &str = "Aura merge queue";

/// The App, as its bot commits and pull requests show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppView {
    /// Its slug (`cypher-asi-aura`); the bot is `<slug>[bot]`.
    pub slug: String,
    /// The bot account's GitHub id, for its noreply email; `None` when
    /// GitHub didn't say.
    #[serde(default)]
    pub bot_id: Option<u64>,
    /// The App's numeric id, which a ruleset pins the queue's status to.
    #[serde(default)]
    pub app_id: Option<u64>,
}

/// Where the user goes to connect: GitHub's install page, or for an App
/// already installed on their account, its authorize page. Both come back
/// to aura-api's callback with the same signed `state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectStart {
    pub install_url: String,
    pub authorize_url: String,
    /// When the links stop working, Unix milliseconds.
    pub expires_at_ms: i64,
}

/// The caller's GitHub link and what it reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connections {
    pub app: AppView,
    /// The linked GitHub account; `None` before `/github connect`.
    #[serde(default)]
    pub account: Option<GithubAccount>,
    /// The repositories the App's installations reach that the account
    /// could see when it was linked. For display: tokens check access
    /// live.
    #[serde(default)]
    pub repos: Vec<ConnectedRepo>,
}

impl Connections {
    /// The repository named `full_name` (`owner/name`, any case), if
    /// connected.
    #[must_use]
    pub fn repo(&self, full_name: &str) -> Option<&ConnectedRepo> {
        self.repos
            .iter()
            .find(|repo| repo.full_name.eq_ignore_ascii_case(full_name))
    }
}

/// A GitHub account linked to an Aura user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubAccount {
    pub id: u64,
    pub login: String,
    /// When it was linked or last re-linked, Unix milliseconds.
    pub linked_at_ms: i64,
}

/// A repository the App's installation reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedRepo {
    /// `owner/name`.
    pub full_name: String,
    /// GitHub's immutable repository id.
    pub id: u64,
    pub installation_id: u64,
    /// The linked user's role when linked: `admin`, `maintain`, `write`,
    /// `triage` or `read`.
    pub permission: String,
}

/// What a token is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenAccess {
    /// A member's (an agent's): contents and pull requests write. Never
    /// workflows, statuses or checks.
    Member,
    /// The merge queue runner's: a member's, workflows write and commit
    /// statuses write, each dropped while the installation doesn't grant
    /// it. Only a token with statuses can post the queue's status, which
    /// a protected target requires.
    Land,
    /// Contents read alone.
    Read,
}

/// `POST /v1/github/token`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenAsk {
    /// `owner/name`, which finds the installation.
    pub repo: String,
    /// Restrict the token to this repository id rather than the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_id: Option<u64>,
    pub access: TokenAccess,
}

/// An installation token for one repository. Never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MintedToken {
    /// `ghs_…`.
    pub token: String,
    /// When GitHub stops taking it, Unix milliseconds.
    pub expires_at_ms: u64,
    /// The repository it is restricted to, and its name now.
    pub repository_id: u64,
    pub full_name: String,
    /// Whether it carries workflows write (a land token whose
    /// installation granted it).
    #[serde(default)]
    pub workflows: bool,
    /// Whether it carries commit statuses write (likewise).
    #[serde(default)]
    pub statuses: bool,
}

impl std::fmt::Debug for MintedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MintedToken")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("repository_id", &self.repository_id)
            .field("full_name", &self.full_name)
            .field("workflows", &self.workflows)
            .field("statuses", &self.statuses)
            .finish_non_exhaustive()
    }
}

/// `POST /v1/github/protect`: protect `branch` of `repo` so only the
/// merge queue updates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectAsk {
    pub repo: String,
    pub branch: String,
}

/// The ruleset that protects the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protection {
    pub ruleset_id: u64,
    /// Its settings page.
    pub url: String,
    /// Whether it was made now (`false`: an existing one was updated).
    pub created: bool,
}

impl DeviceApi {
    /// The App aura-api mints with.
    ///
    /// # Errors
    /// [`HubApiError`]; `GITHUB_UNAVAILABLE` without one.
    pub async fn github_app(&self, zid: &str) -> Result<AppView, HubApiError> {
        let body = self.call(zid, Method::GET, "/v1/github/app", None).await?;
        parsed(body, "the GitHub App")
    }

    /// Start connecting the user's GitHub account.
    ///
    /// # Errors
    /// [`HubApiError`]; `GITHUB_UNAVAILABLE` without an App.
    pub async fn github_connect(&self, zid: &str) -> Result<ConnectStart, HubApiError> {
        let body = self
            .call(zid, Method::POST, "/v1/github/connect", None)
            .await?;
        parsed(body, "the connect links")
    }

    /// The user's GitHub link and the repositories it reaches.
    ///
    /// # Errors
    /// [`HubApiError`] when aura-api can't be reached or refuses.
    pub async fn github_connections(&self, zid: &str) -> Result<Connections, HubApiError> {
        let body = self
            .call(zid, Method::GET, "/v1/github/connections", None)
            .await?;
        parsed(body, "the GitHub connections")
    }

    /// Forget the user's GitHub link. Succeeds when there is none.
    ///
    /// # Errors
    /// [`HubApiError`] when aura-api can't be reached or refuses.
    pub async fn github_disconnect(&self, zid: &str) -> Result<(), HubApiError> {
        self.call(zid, Method::DELETE, "/v1/github/connections", None)
            .await
            .map(|_| ())
    }

    /// A token for one repository, as the user.
    ///
    /// # Errors
    /// [`HubApiError`]: see [`codes`].
    pub async fn github_token(
        &self,
        zid: &str,
        ask: &TokenAsk,
    ) -> Result<MintedToken, HubApiError> {
        let body = to_value(ask)?;
        let answer = self
            .call(zid, Method::POST, "/v1/github/token", Some(&body))
            .await?;
        parsed(answer, "the GitHub token")
    }

    /// Protect a branch so only the merge queue lands on it.
    ///
    /// # Errors
    /// [`HubApiError`]: `GITHUB_MANUAL_STEP` when the user must do it.
    pub async fn github_protect(
        &self,
        zid: &str,
        ask: &ProtectAsk,
    ) -> Result<Protection, HubApiError> {
        let body = to_value(ask)?;
        let answer = self
            .call(zid, Method::POST, "/v1/github/protect", Some(&body))
            .await?;
        parsed(answer, "the protection")
    }
}

impl HubApi {
    /// The user's GitHub link, as the hub (`hub:github`).
    ///
    /// # Errors
    /// As [`HubApi::call`].
    pub async fn github_connections(&self) -> Result<Connections, HubApiError> {
        let body = self
            .call(Method::GET, "/v1/github/connections", None)
            .await?;
        parsed(body, "the GitHub connections")
    }

    /// A token for one repository, as the hub (`hub:github`).
    ///
    /// # Errors
    /// As [`HubApi::call`]; see [`codes`].
    pub async fn github_token(&self, ask: &TokenAsk) -> Result<MintedToken, HubApiError> {
        let body = to_value(ask)?;
        let answer = self
            .call(Method::POST, "/v1/github/token", Some(&body))
            .await?;
        parsed(answer, "the GitHub token")
    }
}

fn to_value<T: Serialize>(ask: &T) -> Result<Value, HubApiError> {
    serde_json::to_value(ask).map_err(|e| HubApiError::Malformed(format!("the ask: {e}")))
}

fn parsed<T: serde::de::DeserializeOwned>(body: Value, what: &str) -> Result<T, HubApiError> {
    serde_json::from_value(body).map_err(|e| HubApiError::Malformed(format!("{what}: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minted_tokens_debug_hides_the_token() {
        let minted = MintedToken {
            token: "ghs_secret".into(),
            expires_at_ms: 1,
            repository_id: 2,
            full_name: "o/r".into(),
            workflows: false,
            statuses: true,
        };
        assert!(!format!("{minted:?}").contains("ghs_secret"));
    }

    #[test]
    fn token_access_is_snake_case_on_the_wire() {
        let ask = TokenAsk {
            repo: "o/r".into(),
            repository_id: None,
            access: TokenAccess::Land,
        };
        let wire = serde_json::to_value(&ask).unwrap();
        assert_eq!(wire, serde_json::json!({"repo": "o/r", "access": "land"}));
    }

    #[test]
    fn a_connected_repo_is_found_by_name_in_any_case() {
        let connections = Connections {
            app: AppView {
                slug: "aura".into(),
                bot_id: None,
                app_id: None,
            },
            account: None,
            repos: vec![ConnectedRepo {
                full_name: "Cypher-ASI/aura-harness".into(),
                id: 1,
                installation_id: 2,
                permission: "admin".into(),
            }],
        };
        assert!(connections.repo("cypher-asi/AURA-harness").is_some());
        assert!(connections.repo("cypher-asi/other").is_none());
    }
}
