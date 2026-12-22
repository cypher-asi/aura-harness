//! Runner failures are not VM launch explanations. Never echo a message,
//! identifier or unrecognized code, even when the status is familiar.
use super::{refused, CloudError, ManagedProvider, OP};
use crate::managed::MAX_REFUSAL_BYTES;
use reqwest::{Response, StatusCode};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Envelope {
    Error(Code),
}

#[derive(Deserialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
enum Code {
    FleetRefused,
    FreshSignInRequired,
    Unauthorized,
    AuthUnavailable,
    CloudHubsUnavailable,
    HubReleaseUnavailable,
    DatabaseUnavailable,
    DatabaseError,
}

impl ManagedProvider {
    pub(super) async fn candidate_refusal(&self, response: Response) -> CloudError {
        let status = response.status();
        if !matches!(status.as_u16(), 401 | 403 | 500 | 503) {
            return refused();
        }
        // Missing, oversized and invalid bodies retain the status-only fallback.
        let code = self
            .read_json::<Envelope>("refusal", response, MAX_REFUSAL_BYTES)
            .await
            .ok()
            .map(|Envelope::Error(code)| code);
        match (status, code) {
            (StatusCode::FORBIDDEN, Some(Code::FleetRefused)) => CloudError::VmRefused {
                action: "candidate",
                reason: "FLEET_REFUSED: the fleet declined the managed runner request without specifying which check failed.".into(),
            },
            (StatusCode::FORBIDDEN, _) => CloudError::FleetDenied("candidate"),
            (StatusCode::UNAUTHORIZED, Some(Code::FreshSignInRequired)) => CloudError::FreshSignInRequired("candidate"),
            (StatusCode::UNAUTHORIZED, Some(Code::Unauthorized)) => CloudError::Auth("managed fleet candidate rejected the session (401 UNAUTHORIZED); sign in to ZID again".into()),
            (StatusCode::UNAUTHORIZED, _) => CloudError::Auth("managed fleet candidate rejected the session; sign in to ZID again".into()),
            (StatusCode::SERVICE_UNAVAILABLE, Some(Code::AuthUnavailable)) => unavailable("503 AUTH_UNAVAILABLE"),
            (StatusCode::SERVICE_UNAVAILABLE, Some(Code::CloudHubsUnavailable)) => unavailable("503 CLOUD_HUBS_UNAVAILABLE"),
            (StatusCode::SERVICE_UNAVAILABLE, Some(Code::HubReleaseUnavailable)) => unavailable("503 HUB_RELEASE_UNAVAILABLE"),
            (StatusCode::SERVICE_UNAVAILABLE, Some(Code::DatabaseUnavailable)) => unavailable("503 DATABASE_UNAVAILABLE"),
            (StatusCode::INTERNAL_SERVER_ERROR, Some(Code::DatabaseError)) => unavailable("500 DATABASE_ERROR"),
            _ => refused(),
        }
    }
}

fn unavailable(detail: &'static str) -> CloudError {
    CloudError::InvalidResponse {
        op: OP,
        message: format!("managed runner request failed: HTTP {detail}"),
    }
}
