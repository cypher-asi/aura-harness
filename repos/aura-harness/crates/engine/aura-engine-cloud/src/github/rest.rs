//! Calls to GitHub's REST API shared by every way of getting tokens
//! ([`super::GithubApp`], [`super::ApiRepoTokens`]): the client, one call,
//! GitHub's error `message`, and the repository lookup behind
//! [`super::RepoTokens::identify`].

use aura_core_types::ErrorChain;
use serde::Deserialize;
use serde_json::Value;
use zeroize::Zeroizing;

use super::{
    GithubError, RepoIdentity, RepoRef, RepoToken, API_VERSION, CALL_TIMEOUT, CONNECT_TIMEOUT,
};

/// A call's answer: its status and body.
pub(super) type Answer = (u16, Zeroizing<String>);

/// A repository as GitHub names it in a grant or a lookup.
#[derive(Deserialize)]
pub(super) struct Repository {
    pub(super) id: u64,
    pub(super) full_name: String,
}

/// The HTTP client every call to GitHub goes through, with
/// [`CALL_TIMEOUT`] and [`CONNECT_TIMEOUT`].
pub(super) fn client() -> Result<reqwest::Client, GithubError> {
    reqwest::Client::builder()
        .timeout(CALL_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("aura/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| GithubError::Transport {
            op: "client setup",
            message: ErrorChain(&err).to_string(),
        })
}

/// One call: its status and body. The body may hold a token, so it is
/// zeroized on drop and never logged.
pub(super) async fn call(
    op: &'static str,
    request: reqwest::RequestBuilder,
) -> Result<Answer, GithubError> {
    let transport = |err: reqwest::Error| GithubError::Transport {
        op,
        message: ErrorChain(&err).to_string(),
    };
    let response = request
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", API_VERSION)
        .send()
        .await
        .map_err(transport)?;
    let status = response.status().as_u16();
    let body = response.text().await.map_err(transport)?;
    Ok((status, Zeroizing::new(body)))
}

/// GitHub's error answer to `op`: its `message` field alone, never the
/// body.
pub(super) fn api_error(op: &'static str, status: u16, body: &str) -> GithubError {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("message")?.as_str().map(str::to_string))
        .unwrap_or_else(|| "no message".to_string());
    GithubError::Api {
        op,
        status,
        message: message.chars().take(300).collect(),
    }
}

/// `body` as a `T`.
pub(super) fn parse<T: serde::de::DeserializeOwned>(
    op: &'static str,
    body: &str,
) -> Result<T, GithubError> {
    serde_json::from_str(body).map_err(|err| GithubError::InvalidResponse {
        op,
        message: err.to_string(),
    })
}

/// Whether `slug` can be a GitHub App's slug, which goes into URLs and
/// commit emails.
pub(super) fn is_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The repository GitHub serves at `repo` now, read over the API at
/// `api` with `via` ([`super::RepoTokens::identify`]).
pub(super) async fn identify(
    http: &reqwest::Client,
    api: &str,
    repo: &RepoRef,
    via: &RepoToken,
) -> Result<RepoIdentity, GithubError> {
    const OP: &str = "repository lookup";
    let url = format!("{api}/repos/{}/{}", repo.owner, repo.name);
    // GitHub answers an old name with a redirect to the repository it
    // became, on the same host, which the client follows with the token.
    let (status, body) = call(OP, http.get(url).bearer_auth(via.token.as_str())).await?;
    if status != 200 {
        return Err(api_error(OP, status, &body));
    }
    let found = parse::<Repository>(OP, &body)?;
    let canonical =
        RepoRef::from_full_name(&found.full_name).ok_or(GithubError::InvalidResponse {
            op: OP,
            message: "invalid repository full_name".into(),
        })?;
    if found.id == 0 {
        return Err(GithubError::InvalidResponse {
            op: OP,
            message: "no repository id".into(),
        });
    }
    Ok(RepoIdentity {
        id: found.id,
        canonical,
    })
}
