//! Aura's one GitHub App, held here (the plan "One Aura GitHub App").
//!
//! aura-api holds the App's private key and OAuth client secret; a hub
//! never does. A user links their GitHub account through the App's
//! install or authorize page ([`connect`]); from then on aura-api mints
//! one-repository installation tokens for them ([`flow`]), each only
//! after checking live, with the token itself, that the linked GitHub
//! user can still push to the repository. `protect` keeps a ruleset that
//! lets only the merge queue's status land on a branch.
//!
//! | Part | What |
//! |---|---|
//! | [`GithubApi`] | The GitHub calls, a trait: [`HttpGithub`] for real, [`fake::FakeGithub`] in tests. |
//! | [`AppKey`] | The App's RS256 JWT, with `ring`. |
//! | [`Sealer`] | HMAC-signed `state` and `pending` tokens, keyed with the client secret. |
//! | [`GithubLinks`] | Each user's link, in `keyed_rows` (table 57). |
//! | [`GithubService`] | All of it, as the routes use it. |
//!
//! # Invariants
//!
//! - No token, key or secret is logged, put in an error or kept: the
//!   user's OAuth token lives for one callback, installation tokens are
//!   handed to the caller (or revoked) and never stored.
//! - A token is minted only for a linked account, and handed over only
//!   when GitHub says, to that token, that the account's user id has
//!   push (or for `read`, any) access to the repository; otherwise it is
//!   revoked at once.

mod api;
pub mod connect;
#[doc(hidden)]
pub mod fake;
pub mod flow;
mod http;
mod jwt;
pub mod links;
mod signed;

pub use api::{
    parse_timestamp_ms, role_of, Collaborator, GhToken, GithubApi, GithubError, GithubUser,
    Installation, MintAsk, Minted, RepoAccess, RepoName, RepoTarget, RulesetRef, UserInstallation,
};
pub use connect::{ConnectState, Pending, PENDING_KIND, STATE_KIND};
pub use flow::Refusal;
pub use http::{GithubUrls, HttpGithub, CALL_TIMEOUT, CONNECT_TIMEOUT, GITHUB_API, GITHUB_WEB};
pub use jwt::AppKey;
pub use links::{
    GithubLink, GithubLinks, MemoryGithubLinks, PgGithubLinks, GITHUB_LINKS, GITHUB_WRITER,
};
pub use signed::{SealError, Sealer};

use crate::config::GithubAppConfig;
use aura_hub_client::github::AppView;
use std::sync::Arc;

/// The path of the App's OAuth callback on aura-api.
pub const CALLBACK_PATH: &str = "/v1/github/callback";

/// The GitHub App as the routes use it.
pub struct GithubService {
    /// GitHub itself.
    pub api: Arc<dyn GithubApi>,
    /// Signs and opens the connect flow's tokens.
    pub sealer: Sealer,
    /// The App's numeric id, which rulesets pin the queue's status to.
    pub app_id: u64,
    /// The App's OAuth client id (not secret).
    pub client_id: String,
    /// `{origin}/v1/github/callback`.
    pub callback_url: String,
}

impl std::fmt::Debug for GithubService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GithubService")
            .field("app_id", &self.app_id)
            .field("client_id", &self.client_id)
            .field("callback_url", &self.callback_url)
            .finish_non_exhaustive()
    }
}

impl GithubService {
    /// The App `app_id` over `api`, its OAuth client `client_id` keyed
    /// with `client_secret`, called back at aura-api's `origin`.
    #[must_use]
    pub fn new(
        api: Arc<dyn GithubApi>,
        app_id: u64,
        client_id: impl Into<String>,
        client_secret: &str,
        origin: &str,
    ) -> Self {
        Self {
            api,
            sealer: Sealer::new(client_secret.as_bytes()),
            app_id,
            client_id: client_id.into(),
            callback_url: format!("{}{CALLBACK_PATH}", origin.trim_end_matches('/')),
        }
    }

    /// The App of `config` over GitHub's live API, called back at
    /// aura-api's `origin`.
    ///
    /// # Errors
    /// [`GithubError::Key`] for a key that doesn't read (the config check
    /// already refused one), [`GithubError::Transport`] when the HTTP
    /// client can't be built.
    pub fn live(config: &GithubAppConfig, origin: &str) -> Result<Self, GithubError> {
        let key = AppKey::from_pem(config.app_id, config.private_key.expose())
            .map_err(GithubError::Key)?;
        let api = HttpGithub::new(
            key,
            config.client_id.clone(),
            config.client_secret.clone(),
            GithubUrls::default(),
        )?;
        Ok(Self::new(
            Arc::new(api),
            config.app_id,
            config.client_id.clone(),
            config.client_secret.expose(),
            origin,
        ))
    }

    /// The App, its id as configured.
    ///
    /// # Errors
    /// [`GithubError`] when GitHub can't say.
    pub async fn app(&self) -> Result<AppView, GithubError> {
        let mut app = self.api.app().await?;
        app.app_id = Some(self.app_id);
        Ok(app)
    }

    /// The App's install page, `state` passed through when given.
    #[must_use]
    pub fn install_url(slug: &str, state: Option<&str>) -> String {
        let base = format!("{GITHUB_WEB}/apps/{slug}/installations/new");
        match state {
            Some(state) => with_query(&base, &[("state", state)]),
            None => base,
        }
    }
}

/// `base` with `pairs` as its URL-encoded query.
#[must_use]
pub fn with_query(base: &str, pairs: &[(&str, &str)]) -> String {
    let query: Vec<String> = pairs
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect();
    format!("{base}?{}", query.join("&"))
}

/// `text` percent-encoded for a query: everything but unreserved
/// characters (RFC 3986).
#[must_use]
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(encode("a b/c?d=e&f"), "a%20b%2Fc%3Fd%3De%26f");
        assert_eq!(encode("Iv1.ab-c_d~"), "Iv1.ab-c_d~");
        assert_eq!(
            with_query("https://x.test/p", &[("a", "1 2"), ("b", "https://y/z")]),
            "https://x.test/p?a=1%202&b=https%3A%2F%2Fy%2Fz"
        );
    }

    #[test]
    fn the_callback_is_under_the_origin() {
        let service = GithubService::new(
            Arc::new(fake::FakeGithub::default()),
            1,
            "Iv1.c",
            "s",
            "https://api.aura.test/",
        );
        assert_eq!(
            service.callback_url,
            "https://api.aura.test/v1/github/callback"
        );
        assert!(!format!("{service:?}").contains("Sealer(["));
    }
}
