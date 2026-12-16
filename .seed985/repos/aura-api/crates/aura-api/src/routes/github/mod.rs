//! Aura's GitHub App (see [`crate::github`]).
//!
//! | Route | Auth | What |
//! |---|---|---|
//! | `GET /v1/github/app` | none | The App: `{slug, bot_id, app_id}`. |
//! | `POST /v1/github/connect` | bearer | The install and authorize links, with a signed `state` (15 min). |
//! | `GET /v1/github/callback` | the browser, signed `state` | The confirm page ([`browser`]). |
//! | `POST /v1/github/confirm` | the browser, signed `pending` | Keeps the link; the done page. |
//! | `GET /v1/github/connections` | bearer or hub (`hub:github`) | The link and the repositories it reached. |
//! | `DELETE /v1/github/connections` | bearer | Forget the link (204). |
//! | `POST /v1/github/token` | bearer or hub (`hub:github`) | A one-repository installation token, checked live. |
//! | `POST /v1/github/protect` | bearer | The merge queue's ruleset on a branch, or 409 with the one manual step. |
//!
//! The wire is `aura_hub_client::github`. Every route answers 503
//! `GITHUB_UNAVAILABLE` without the App; JSON answers are
//! `Cache-Control: no-store`.

pub(super) mod browser;
mod error;

pub use error::GithubRouteError;

use crate::auth::Caller;
use crate::github::{GithubLink, GithubService, Refusal};
use crate::hub_auth::{scopes, Principal};
use crate::state::AppState;
use aura_db::Tenant;
use aura_hub_client::github::{Connections, ProtectAsk, TokenAsk};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::sync::Arc;

/// The App, as its bot shows.
pub(super) async fn app(State(state): State<AppState>) -> Result<Response, GithubRouteError> {
    let github = configured(&state)?;
    Ok(private(&github.app().await?))
}

/// Start connecting the caller's GitHub account.
pub(super) async fn connect(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Response, GithubRouteError> {
    let github = configured(&state)?;
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let start = github
        .start(tenant, caller.user.as_str(), aura_zauth::unix_now())
        .await?;
    Ok(private(&start))
}

/// The caller's link and what it reached; no link is no account.
pub(super) async fn connections(
    State(state): State<AppState>,
    principal: Principal,
) -> Result<Response, GithubRouteError> {
    let github = configured(&state)?;
    let link = match principal_tenant(&state, &principal).await? {
        Some(tenant) => state.github_links.get(tenant).await?,
        None => None,
    };
    let app = github.app().await?;
    let connections = match link {
        Some(link) => Connections {
            app,
            account: Some(aura_hub_client::github::GithubAccount {
                id: link.github_user_id,
                login: link.login,
                linked_at_ms: link.linked_at_ms,
            }),
            repos: link.repos,
        },
        None => Connections {
            app,
            account: None,
            repos: Vec::new(),
        },
    };
    Ok(private(&connections))
}

/// Forget the caller's link; none is fine.
pub(super) async fn disconnect(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<StatusCode, GithubRouteError> {
    configured(&state)?;
    if let Some(tenant) = state.accounts.find(&caller.user).await? {
        state.github_links.delete(tenant).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// A one-repository token as the caller's linked GitHub user.
pub(super) async fn token(
    State(state): State<AppState>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, GithubRouteError> {
    let github = configured(&state)?;
    let ask: TokenAsk = parse(&body)?;
    let tenant = principal_tenant(&state, &principal).await?;
    let link = linked(&state, tenant).await?;
    let minted = github.token(&link, &ask).await?;
    Ok(private(&minted))
}

/// Protect a branch so only the merge queue lands on it.
pub(super) async fn protect(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, GithubRouteError> {
    let github = configured(&state)?;
    let ask: ProtectAsk = parse(&body)?;
    let tenant = state.accounts.find(&caller.user).await?;
    let link = linked(&state, tenant).await?;
    let protection = github.protect(&link, &ask).await?;
    Ok(private(&protection))
}

fn configured(state: &AppState) -> Result<&Arc<GithubService>, GithubRouteError> {
    state.github.as_ref().ok_or(GithubRouteError::Unavailable)
}

/// The caller's tenant: a hub's own (with `hub:github`), or a signed-in
/// user's if they have signed in before.
async fn principal_tenant(
    state: &AppState,
    principal: &Principal,
) -> Result<Option<Tenant>, GithubRouteError> {
    match principal {
        Principal::Hub(hub) => {
            hub.require(scopes::GITHUB)?;
            Ok(Some(hub.tenant))
        }
        Principal::User(caller) => Ok(state.accounts.find(&caller.user).await?),
    }
}

/// The tenant's link, or [`Refusal::NotConnected`].
async fn linked(state: &AppState, tenant: Option<Tenant>) -> Result<GithubLink, GithubRouteError> {
    let Some(tenant) = tenant else {
        return Err(Refusal::NotConnected.into());
    };
    state
        .github_links
        .get(tenant)
        .await?
        .ok_or_else(|| Refusal::NotConnected.into())
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, GithubRouteError> {
    serde_json::from_slice(body).map_err(|e| Refusal::Invalid(format!("the body: {e}")).into())
}

fn private<T: Serialize>(body: &T) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}
