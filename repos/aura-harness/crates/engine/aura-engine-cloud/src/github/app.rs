//! [`GithubApp`]: a GitHub App's JWTs, installation lookups and
//! one-repository tokens over GitHub's REST API.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use aura_config::GithubAppConfig;
use aura_core_types::time::now_ms;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::rest::{self, Answer, Repository};
use super::workflows::Granted;
use super::{
    BotIdentity, GithubError, RepoIdentity, RepoRef, RepoToken, RepoTokens, API_BASE,
    ASSUMED_TOKEN_LIFETIME_MS, JWT_BACKDATE_SECS, JWT_LIFETIME_SECS,
};

/// The workflows and statuses drop-and-retry of the merge queue runner's
/// tokens.
#[path = "land.rs"]
mod land;
/// Read-only tokens, over this module's lookups and grants.
#[path = "read.rs"]
mod read;

/// A GitHub App over GitHub's REST API.
pub struct GithubApp {
    config: GithubAppConfig,
    api: String,
    http: reqwest::Client,
    /// Last installation lookup for each repository, including approval evidence.
    installations: Mutex<HashMap<RepoRef, Installation>>,
    identity: Mutex<Option<BotIdentity>>,
    warned_key_mode: AtomicBool,
}

impl std::fmt::Debug for GithubApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GithubApp")
            .field("app_id", &self.config.app_id)
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Deserialize)]
struct Installation {
    id: u64,
    #[serde(default, rename = "permissions")]
    granted: Granted,
}

#[derive(Deserialize)]
struct AccessToken {
    token: String,
    expires_at: Option<String>,
    repositories: [Repository; 1],
    #[serde(default, rename = "permissions")]
    granted: Granted,
}

#[derive(Deserialize)]
struct App {
    slug: String,
}

#[derive(Deserialize)]
struct Account {
    id: u64,
}

impl GithubApp {
    /// The App `config` names, over [`API_BASE`].
    ///
    /// # Errors
    ///
    /// When the HTTP client can't be built.
    pub fn new(config: GithubAppConfig) -> Result<Self, GithubError> {
        Self::with_api(config, API_BASE)
    }

    /// The App over the API at `api` (a test server).
    ///
    /// # Errors
    ///
    /// When the HTTP client can't be built.
    pub fn with_api(config: GithubAppConfig, api: impl Into<String>) -> Result<Self, GithubError> {
        Ok(Self {
            config,
            api: api.into().trim_end_matches('/').to_string(),
            http: rest::client()?,
            installations: Mutex::new(HashMap::new()),
            identity: Mutex::new(None),
            warned_key_mode: AtomicBool::new(false),
        })
    }

    /// The permissions a member's (an agent's) token asks for
    /// ([`RepoTokens::mint`]): contents and pull requests, never workflows,
    /// statuses or checks.
    #[must_use]
    pub fn member_permissions() -> Value {
        json!({"contents": "write", "pull_requests": "write"})
    }

    /// The permissions the merge queue runner's token asks for
    /// ([`RepoTokens::mint_land`]): a member's, workflows and commit
    /// statuses (the `aura/merge-queue` status a protected target
    /// requires). `workflows` and `statuses` are each dropped from a mint
    /// whose installation hasn't granted them, and asked for again on the
    /// next.
    #[must_use]
    pub fn land_permissions() -> Value {
        json!({
            "contents": "write",
            "pull_requests": "write",
            "workflows": "write",
            "statuses": "write",
        })
    }

    fn key_error(&self, message: impl Into<String>) -> GithubError {
        GithubError::Key {
            path: self.config.private_key_path.display().to_string(),
            message: message.into(),
        }
    }

    #[cfg(unix)]
    fn warn_if_readable(&self, meta: &std::fs::Metadata) {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o044 != 0
            && !self.warned_key_mode.swap(true, Ordering::Relaxed)
        {
            let path = self.config.private_key_path.display();
            tracing::warn!("{path} holds the GitHub App's private key and other users can read it; run `chmod 600 {path}`");
        }
    }

    #[cfg(not(unix))]
    fn warn_if_readable(&self, _meta: &std::fs::Metadata) {
        let _ = &self.warned_key_mode;
    }

    /// A fresh App JWT: RS256, issued a minute ago, nine minutes left.
    async fn app_jwt(&self) -> Result<Zeroizing<String>, GithubError> {
        let path = &self.config.private_key_path;
        let pem = Zeroizing::new(
            tokio::fs::read(path)
                .await
                .map_err(|err| self.key_error(format!("could not read it: {err}")))?,
        );
        if let Ok(meta) = tokio::fs::metadata(path).await {
            self.warn_if_readable(&meta);
        }
        let key = EncodingKey::from_rsa_pem(&pem)
            .map_err(|err| self.key_error(format!("not an RSA private key in PEM form ({err})")))?;
        let now = chrono::Utc::now().timestamp();
        let issuer = self
            .config
            .app_id
            .parse::<u64>()
            .map_or_else(|_| json!(self.config.app_id), |id| json!(id));
        let claims = json!({
            "iat": now - JWT_BACKDATE_SECS,
            "exp": now + JWT_LIFETIME_SECS,
            "iss": issuer,
        });
        jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &key)
            .map(Zeroizing::new)
            .map_err(|err| self.key_error(format!("could not sign the App JWT ({err})")))
    }

    async fn not_installed(&self, repo: &RepoRef) -> GithubError {
        GithubError::NotInstalled {
            repo: repo.full_name(),
            install_url: self.identity().await.ok().map(|bot| bot.install_url()),
        }
    }

    async fn installation(
        &self,
        repo: &RepoRef,
        jwt: &str,
    ) -> Result<Option<Installation>, GithubError> {
        if let Some(installation) = self.installations.lock().get(repo).copied() {
            return Ok(Some(installation));
        }
        const OP: &str = "installation lookup";
        let url = format!(
            "{}/repos/{}/{}/installation",
            self.api, repo.owner, repo.name
        );
        let (status, body) = rest::call(OP, self.http.get(url).bearer_auth(jwt)).await?;
        match status {
            200 => {
                let installation = rest::parse::<Installation>(OP, &body)?;
                self.installations.lock().insert(repo.clone(), installation);
                Ok(Some(installation))
            }
            404 => Ok(None),
            _ => Err(rest::api_error(OP, status, &body)),
        }
    }
}

#[async_trait]
impl RepoTokens for GithubApp {
    async fn identity(&self) -> Result<BotIdentity, GithubError> {
        if let Some(identity) = self.identity.lock().clone() {
            return Ok(identity);
        }
        const OP: &str = "app lookup";
        let jwt = self.app_jwt().await?;
        let request = self
            .http
            .get(format!("{}/app", self.api))
            .bearer_auth(jwt.as_str());
        let (status, body) = rest::call(OP, request).await?;
        if status != 200 {
            return Err(rest::api_error(OP, status, &body));
        }
        let slug = rest::parse::<App>(OP, &body)?.slug;
        if !rest::is_slug(&slug) {
            return Err(GithubError::InvalidResponse {
                op: OP,
                message: format!("app slug {slug:?}"),
            });
        }
        // The bot account is public; its id makes the commit email link.
        let account = format!("{}/users/{slug}%5Bbot%5D", self.api);
        let account_id = match rest::call("bot lookup", self.http.get(account)).await {
            Ok((200, body)) => serde_json::from_str::<Account>(&body).ok().map(|a| a.id),
            _ => None,
        };
        let identity = BotIdentity { slug, account_id };
        if identity.account_id.is_some() {
            *self.identity.lock() = Some(identity.clone());
        }
        Ok(identity)
    }

    async fn mint(&self, repo: &RepoRef) -> Result<RepoToken, GithubError> {
        self.mint_scoped(repo, None, Self::member_permissions())
            .await
    }

    async fn mint_id(&self, repo: &RepoRef, id: u64) -> Result<RepoToken, GithubError> {
        self.mint_scoped(repo, Some(id), Self::member_permissions())
            .await
    }

    async fn mint_land(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.mint_scoped(repo, id, Self::land_permissions()).await
    }

    async fn mint_read(&self, repo: &RepoRef, id: Option<u64>) -> Result<RepoToken, GithubError> {
        self.mint_read_only(repo, id).await
    }

    async fn identify(&self, repo: &RepoRef, via: &RepoToken) -> Result<RepoIdentity, GithubError> {
        rest::identify(&self.http, &self.api, repo, via).await
    }
}

impl GithubApp {
    /// A token for `repo` (restricted to `id` when given) with
    /// `permissions`; `workflows` and `statuses`, when asked for and not
    /// granted, are dropped and the mint retried.
    async fn mint_scoped(
        &self,
        repo: &RepoRef,
        id: Option<u64>,
        mut permissions: Value,
    ) -> Result<RepoToken, GithubError> {
        const OP: &str = "token mint";
        let jwt = self.app_jwt().await?;
        let Some(installation) = self.installation(repo, &jwt).await? else {
            return Err(self.not_installed(repo).await);
        };
        let (status, body) = self
            .request_granting(&jwt, installation.id, (repo, id), &mut permissions)
            .await?;
        match status {
            200 | 201 => {
                let (token, effective) = Self::parse_grant(OP, &body, repo, id)?;
                tracing::info!(
                    repo = %token.canonical,
                    repository_id = token.repository_id,
                    installation_id = installation.id,
                    workflows_requested = asked(&permissions, "workflows"),
                    workflows_effective = effective.workflows.as_str(),
                    workflows_installation_lookup = installation.granted.workflows.as_str(),
                    statuses_requested = asked(&permissions, "statuses"),
                    statuses_effective = effective.statuses.as_str(),
                    statuses_installation_lookup = installation.granted.statuses.as_str(),
                    "minted repository-scoped GitHub App token"
                );
                Ok(token)
            }
            // The installation is gone, or no longer includes the repo.
            404 | 422 => {
                self.installations.lock().remove(repo);
                Err(self.not_installed(repo).await)
            }
            _ => Err(rest::api_error(OP, status, &body)),
        }
    }

    /// Ask GitHub for an installation token with `permissions`, for the
    /// repository `id` when pinned, else by name.
    async fn request_token(
        &self,
        jwt: &str,
        installation: u64,
        repo: &RepoRef,
        id: Option<u64>,
        permissions: &Value,
    ) -> Result<Answer, GithubError> {
        let url = format!(
            "{}/app/installations/{installation}/access_tokens",
            self.api
        );
        let mut grant = json!({ "permissions": permissions });
        match id {
            Some(id) => grant["repository_ids"] = json!([id]),
            None => grant["repositories"] = json!([repo.name]),
        }
        let request = self.http.post(url).bearer_auth(jwt).json(&grant);
        rest::call("token mint", request).await
    }

    fn parse_grant(
        op: &'static str,
        body: &str,
        repo: &RepoRef,
        id: Option<u64>,
    ) -> Result<(RepoToken, Granted), GithubError> {
        let invalid = |message: String| GithubError::InvalidResponse { op, message };
        let AccessToken {
            token,
            expires_at,
            granted,
            repositories: [repository],
        } = rest::parse(op, body)?;
        let token = Zeroizing::new(token);
        if token.is_empty() {
            return Err(invalid("no token".into()));
        }
        let expires_at_ms = expires_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .and_then(|at| u64::try_from(at.timestamp_millis()).ok())
            .unwrap_or_else(|| now_ms() + ASSUMED_TOKEN_LIFETIME_MS);
        // The grant names the repository GitHub actually scoped the token
        // to: its immutable id must match the pin, and its name the one
        // asked for, so a stale label never passes as identity.
        if repository.id == 0
            || id.is_some_and(|expected| expected != repository.id)
            || !repository.full_name.eq_ignore_ascii_case(&repo.full_name())
        {
            return Err(invalid(format!("unexpected repository grant for {repo}")));
        }
        let canonical = RepoRef::from_full_name(&repository.full_name)
            .ok_or_else(|| invalid("invalid repository full_name".into()))?;
        Ok((
            RepoToken {
                repository_id: repository.id,
                canonical,
                token,
                expires_at_ms,
            },
            granted,
        ))
    }
}

/// How `permissions` asks for `name`: `write`, or `none` when it doesn't.
fn asked(permissions: &Value, name: &str) -> &'static str {
    permissions.get(name).map_or("none", |_| "write")
}
