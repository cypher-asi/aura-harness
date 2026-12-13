//! [`HttpGithub`]: [`super::GithubApi`] over GitHub's REST API with
//! reqwest.
//!
//! # Invariants
//!
//! - Every call has a bound: [`CALL_TIMEOUT`] in all, [`CONNECT_TIMEOUT`]
//!   to connect. Bodies are read up to [`MAX_BODY`].
//! - A refusal keeps the call, the status and GitHub's own `message`
//!   (cut to [`MAX_MESSAGE`] characters): never a token, the App's key,
//!   its client secret or a body.
//! - The App's JWT is made per call ([`AppKey::jwt`]), so it is never
//!   older than a request.

mod calls;

use super::api::{GhToken, GithubError};
use super::jwt::AppKey;
use crate::config::Secret;
use aura_hub_client::github::AppView;
use reqwest::{header, Method};
use serde_json::Value;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// GitHub's REST API.
pub const GITHUB_API: &str = "https://api.github.com";
/// GitHub's web origin: OAuth, the install and authorize pages.
pub const GITHUB_WEB: &str = "https://github.com";
/// Limit on one call, connecting included.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(20);
/// Limit on connecting to GitHub.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest answer read.
pub const MAX_BODY: usize = 4 * 1024 * 1024;
/// The longest GitHub `message` an error keeps.
pub const MAX_MESSAGE: usize = 300;
/// The REST API version every call names.
const API_VERSION: &str = "2022-11-28";
/// Items per page of a list, and most pages read.
const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 10;

/// Where GitHub is: the real one by default, a stub in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubUrls {
    /// The REST API's base, like [`GITHUB_API`].
    pub api: String,
    /// The web origin OAuth codes are exchanged at, like [`GITHUB_WEB`].
    pub web: String,
}

impl Default for GithubUrls {
    fn default() -> Self {
        Self {
            api: GITHUB_API.to_string(),
            web: GITHUB_WEB.to_string(),
        }
    }
}

/// How a call authenticates.
#[derive(Clone, Copy)]
enum Auth<'a> {
    /// As the App, with a fresh JWT.
    App,
    /// With a user's or an installation's token.
    Token(&'a GhToken),
    /// Anonymously.
    None,
}

/// GitHub's REST API as the App.
pub struct HttpGithub {
    client: reqwest::Client,
    key: AppKey,
    client_id: String,
    client_secret: Secret,
    urls: GithubUrls,
    /// The App as `GET /app` described it, once its bot's id is known.
    app: Mutex<Option<AppView>>,
}

impl std::fmt::Debug for HttpGithub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpGithub")
            .field("app_id", &self.key.app_id())
            .field("client_id", &self.client_id)
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
}

impl HttpGithub {
    /// GitHub at `urls` as the App of `key`, exchanging OAuth codes as
    /// its client `client_id`.
    ///
    /// # Errors
    /// [`GithubError::Transport`] when the HTTP client can't be built.
    pub fn new(
        key: AppKey,
        client_id: impl Into<String>,
        client_secret: Secret,
        urls: GithubUrls,
    ) -> Result<Self, GithubError> {
        let client = reqwest::Client::builder()
            .timeout(CALL_TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("aura-api/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| GithubError::Transport {
                call: "build the GitHub client",
                why: "the HTTP client could not be built",
            })?;
        Ok(Self {
            client,
            key,
            client_id: client_id.into(),
            client_secret,
            urls,
            app: Mutex::new(None),
        })
    }

    /// `path` on the REST API.
    fn api_url(&self, path: &str) -> String {
        format!("{}{path}", self.urls.api.trim_end_matches('/'))
    }

    /// The `Authorization` header for `auth`, if any.
    fn authorization(&self, auth: Auth<'_>) -> Result<Option<String>, GithubError> {
        Ok(match auth {
            Auth::App => {
                let jwt = self
                    .key
                    .jwt(aura_zauth::unix_now())
                    .map_err(GithubError::Key)?;
                Some(format!("Bearer {jwt}"))
            }
            Auth::Token(token) => Some(format!("Bearer {}", token.expose())),
            Auth::None => None,
        })
    }

    /// `method url` with `auth` and an optional JSON `body`: the answer's
    /// JSON (`Null` when empty) on a 2xx, else a [`GithubError`].
    async fn send(
        &self,
        call: &'static str,
        method: Method,
        url: &str,
        auth: Auth<'_>,
        body: Option<&Value>,
    ) -> Result<Value, GithubError> {
        let mut request = self
            .client
            .request(method, url)
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION);
        if let Some(value) = self.authorization(auth)? {
            let mut value =
                header::HeaderValue::from_str(&value).map_err(|_| GithubError::Key("bad token"))?;
            value.set_sensitive(true);
            request = request.header(header::AUTHORIZATION, value);
        }
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|e| transport(call, &e))?;
        let status = response.status();
        let bytes = read_bounded(call, response).await?;
        let json: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).map_err(|_| GithubError::Malformed { call })?
        };
        if status.is_success() {
            Ok(json)
        } else {
            Err(GithubError::Refused {
                call,
                status: status.as_u16(),
                message: message_of(&json),
            })
        }
    }

    /// Every item of the paged list at `path` (`?per_page=100&page=n`),
    /// found under `field` of each page (or the page itself when `None`),
    /// up to [`MAX_PAGES`] pages.
    async fn pages(
        &self,
        call: &'static str,
        path: &str,
        auth: Auth<'_>,
        field: Option<&str>,
    ) -> Result<Vec<Value>, GithubError> {
        let mut items = Vec::new();
        for page in 1..=MAX_PAGES {
            let separator = if path.contains('?') { '&' } else { '?' };
            let url = self.api_url(&format!("{path}{separator}per_page={PER_PAGE}&page={page}"));
            let answer = self.send(call, Method::GET, &url, auth, None).await?;
            let list = match field {
                Some(field) => answer.get(field).cloned().unwrap_or(Value::Null),
                None => answer,
            };
            let Value::Array(list) = list else {
                return Err(GithubError::Malformed { call });
            };
            let full = list.len() >= PER_PAGE;
            items.extend(list);
            if !full {
                break;
            }
        }
        Ok(items)
    }

    /// The cached App, if known.
    fn cached_app(&self) -> Option<AppView> {
        self.app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn cache_app(&self, app: &AppView) {
        *self.app.lock().unwrap_or_else(PoisonError::into_inner) = Some(app.clone());
    }
}

/// A transport failure, said without the error itself (it may name the
/// URL).
fn transport(call: &'static str, error: &reqwest::Error) -> GithubError {
    let why = if error.is_timeout() {
        "GitHub did not answer in time"
    } else {
        "GitHub could not be reached"
    };
    GithubError::Transport { call, why }
}

/// `response`'s body, up to [`MAX_BODY`].
async fn read_bounded(
    call: &'static str,
    mut response: reqwest::Response,
) -> Result<Vec<u8>, GithubError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| transport(call, &e))? {
        if chunk.len() > MAX_BODY - body.len() {
            return Err(GithubError::Malformed { call });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// GitHub's `message` in an error answer, cut short; a placeholder when
/// there is none.
fn message_of(json: &Value) -> String {
    let message = json["message"]
        .as_str()
        .or_else(|| json["error_description"].as_str())
        .unwrap_or("no message");
    message.chars().take(MAX_MESSAGE).collect()
}

#[cfg(test)]
mod tests;
