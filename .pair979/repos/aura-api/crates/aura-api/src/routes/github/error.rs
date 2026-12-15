//! [`GithubRouteError`]: how the JSON GitHub routes refuse. A refusal
//! may carry fields besides `code` and `message` (`install_url`, `url`),
//! in the same `error` object.

use crate::error::ApiError;
use crate::github::{GithubError, Refusal};
use crate::hub_auth::HubAuthError;
use aura_hub_client::github::codes;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

/// A JSON GitHub request that could not be served.
#[derive(Debug, thiserror::Error)]
pub enum GithubRouteError {
    /// Sign-in, hub tokens or the database: as everywhere else.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// No GitHub App is configured.
    #[error("GitHub isn't set up on this server (no AURA_API_GITHUB_* variables)")]
    Unavailable,
    /// The token or protection was refused.
    #[error(transparent)]
    Refused(#[from] Refusal),
}

impl From<aura_db::DbError> for GithubRouteError {
    fn from(error: aura_db::DbError) -> Self {
        Self::Api(error.into())
    }
}

impl From<HubAuthError> for GithubRouteError {
    fn from(error: HubAuthError) -> Self {
        Self::Api(error.into())
    }
}

impl From<GithubError> for GithubRouteError {
    fn from(error: GithubError) -> Self {
        Self::Refused(error.into())
    }
}

/// The status, code and extra fields of a refusal.
fn refusal_parts(refusal: &Refusal) -> (StatusCode, &'static str, Map<String, Value>) {
    let mut extra = Map::new();
    let (status, code) = match refusal {
        Refusal::Invalid(_) => (StatusCode::BAD_REQUEST, codes::INVALID),
        Refusal::NotConnected => (StatusCode::NOT_FOUND, codes::NOT_CONNECTED),
        Refusal::NotInstalled { install_url, .. } => {
            extra.insert("install_url".into(), json!(install_url));
            (StatusCode::NOT_FOUND, codes::NOT_INSTALLED)
        }
        Refusal::NoAccess(_) => (StatusCode::FORBIDDEN, codes::NO_ACCESS),
        Refusal::ManualStep { url, .. } => {
            extra.insert("url".into(), json!(url));
            (StatusCode::CONFLICT, codes::MANUAL_STEP)
        }
        Refusal::Github(error) => {
            tracing::warn!(%error, "GitHub refused or failed");
            (StatusCode::BAD_GATEWAY, codes::GITHUB_ERROR)
        }
    };
    (status, code, extra)
}

impl IntoResponse for GithubRouteError {
    fn into_response(self) -> Response {
        let message = self.to_string();
        let (status, code, extra) = match self {
            Self::Api(error) => return error.into_response(),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                codes::UNAVAILABLE,
                Map::new(),
            ),
            Self::Refused(refusal) => refusal_parts(&refusal),
        };
        let mut error = Map::new();
        error.insert("code".into(), json!(code));
        error.insert("message".into(), json!(message));
        error.extend(extra);
        let body = json!({ "error": error });
        (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
    }
}
