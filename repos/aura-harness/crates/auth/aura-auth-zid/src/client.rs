//! HTTP client for zauth's sign-in, refresh and revocation.
//!
//! # Endpoints used
//!
//! | Purpose        | Method | Path                            |
//! |----------------|--------|---------------------------------|
//! | Login, step 1  | `POST` | `/v1/auth/login/email/init`     |
//! | Login, step 2  | `POST` | `/v1/auth/login/email/finish`   |
//! | Refresh        | `POST` | `/v1/auth/refresh`              |
//! | Sign-out       | `POST` | `/v1/session/revoke` (bearer)   |

use crate::opaque;
use crate::token;
use crate::wire::{self, Call};
use aura_core_auth::{AuthError, ZidSession};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tracing::debug;
use zeroize::Zeroizing;

/// zauth's production origin.
pub const ZAUTH_URL: &str = "https://zauth.zero.tech";

/// What a provider is called in transport errors.
const PROVIDER: &str = "zID";

/// Client for zauth's session endpoints.
#[derive(Clone)]
pub struct ZidClient {
    http: reqwest::Client,
    origin: String,
}

impl std::fmt::Debug for ZidClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZidClient")
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl ZidClient {
    /// The client for zauth at [`ZAUTH_URL`].
    ///
    /// # Errors
    ///
    /// [`AuthError::Unavailable`] when the HTTP client can't be built.
    pub fn new() -> Result<Self, AuthError> {
        Self::with_origin(ZAUTH_URL)
    }

    /// The client for zauth at `origin` (tests, another deployment).
    ///
    /// # Errors
    ///
    /// [`AuthError::Unavailable`] when the HTTP client can't be built.
    pub fn with_origin(origin: &str) -> Result<Self, AuthError> {
        Ok(Self {
            http: aura_auth_kit::http::client()?,
            origin: origin.trim().trim_end_matches('/').to_string(),
        })
    }

    /// zauth's origin.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Sign in as `email` with `password` through OPAQUE.
    ///
    /// # Errors
    ///
    /// [`AuthError::Rejected`] (401) for a wrong email or password, else
    /// as the module's failure modes say.
    pub async fn login(&self, email: &str, password: &str) -> Result<ZidSession, AuthError> {
        debug!("Signing in to zID");
        let password = Zeroizing::new(password.as_bytes().to_vec());
        let started = opaque::start(&password)?;
        let (init, request_id): (wire::LoginInitAnswer, _) = self
            .post_traced(
                "/v1/auth/login/email/init",
                &wire::LoginInit {
                    email: email.trim(),
                    credential_request: STANDARD.encode(&started.request),
                },
                Call::Login,
            )
            .await?;
        let response = STANDARD
            .decode(init.credential_response.as_bytes())
            .map_err(|_| {
                AuthError::Malformed("zID returned an unexpected sign-in answer".into())
            })?;
        let finalization =
            opaque::finish(started.state, &password, &response, request_id.as_deref())?;
        let answer: wire::LoginAnswer = self
            .post(
                "/v1/auth/login/email/finish",
                &wire::LoginFinish {
                    login_state_id: &init.login_state_id,
                    credential_finalization: STANDARD.encode(finalization),
                },
                Call::Login,
            )
            .await?;
        session_from_login(answer, email.trim())
    }

    /// `session` with new tokens, spending its refresh token.
    ///
    /// # Errors
    ///
    /// [`AuthError::ReauthRequired`] when zauth no longer has the session
    /// (revoked, expired, or its refresh token spent already).
    pub async fn refresh(&self, session: &ZidSession) -> Result<ZidSession, AuthError> {
        debug!(session = %session.session_id, "Renewing the zID session");
        let answer: wire::RefreshAnswer = self
            .post(
                "/v1/auth/refresh",
                &wire::Refresh {
                    refresh_token: &session.refresh_token,
                    session_id: &session.session_id,
                    machine_id: &session.machine_id,
                },
                Call::Refresh,
            )
            .await?;
        let claims = token::claims(&answer.access_token)?;
        Ok(ZidSession {
            expires_at: expiry(&answer.expires_at, claims.expires_at)?,
            access_token: answer.access_token,
            refresh_token: answer.refresh_token,
            identity_id: claims.subject,
            ..session.clone()
        })
    }

    /// End `session` at zauth, with its access token as the bearer.
    ///
    /// # Errors
    ///
    /// As the module's failure modes say; a refused token is
    /// [`AuthError::Rejected`].
    pub async fn revoke(&self, session: &ZidSession) -> Result<(), AuthError> {
        debug!(session = %session.session_id, "Revoking the zID session");
        let response = self
            .http
            .post(format!("{}/v1/session/revoke", self.origin))
            .bearer_auth(&session.access_token)
            .json(&wire::Revoke {
                session_id: &session.session_id,
            })
            .send()
            .await
            .map_err(|e| aura_auth_kit::http::unavailable(PROVIDER, &e))?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(refusal(Call::Revoke, response).await)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        call: Call,
    ) -> Result<T, AuthError> {
        Ok(self.post_traced(path, body, call).await?.0)
    }

    /// [`Self::post`], with zauth's id of the request that answered.
    async fn post_traced<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        call: Call,
    ) -> Result<(T, Option<String>), AuthError> {
        let response = self
            .http
            .post(format!("{}{path}", self.origin))
            .json(body)
            .send()
            .await
            .map_err(|e| aura_auth_kit::http::unavailable(PROVIDER, &e))?;
        if !response.status().is_success() {
            return Err(refusal(call, response).await);
        }
        let request_id = request_id(&response);
        let answer = aura_auth_kit::http::json(PROVIDER, response).await?;
        Ok((answer, request_id))
    }
}

async fn refusal(call: Call, response: reqwest::Response) -> AuthError {
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok());
    let request_id = request_id(&response);
    let body = response.bytes().await.unwrap_or_default();
    wire::failure(
        call,
        wire::Refusal {
            status,
            retry_after,
            request_id: request_id.as_deref(),
        },
        &body,
    )
}

/// zauth's `x-request-id` of `response`.
fn request_id(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .filter(|id| valid_request_id(id))
        .map(str::to_string)
}

// Only display a bounded identifier, never arbitrary response header text.
fn valid_request_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[test]
fn request_ids_are_bounded_tokens() {
    assert!(valid_request_id("req_4dcd-372f"));
    for invalid in ["", "Bearer secret", "a@b", &"x".repeat(129)] {
        assert!(!valid_request_id(invalid));
    }
}

fn session_from_login(answer: wire::LoginAnswer, email: &str) -> Result<ZidSession, AuthError> {
    let claims = token::claims(&answer.access_token)?;
    Ok(ZidSession {
        expires_at: expiry(&answer.expires_at, claims.expires_at)?,
        access_token: answer.access_token,
        refresh_token: answer.refresh_token,
        session_id: answer.session_id,
        machine_id: answer.machine_id,
        identity_id: claims.subject,
        email: email.to_string(),
        created_at: Utc::now(),
    })
}

/// The access token's expiry: zauth's `expires_at`, else the token's own.
fn expiry(stated: &str, in_token: Option<DateTime<Utc>>) -> Result<DateTime<Utc>, AuthError> {
    DateTime::parse_from_rfc3339(stated)
        .map(|at| at.with_timezone(&Utc))
        .ok()
        .or(in_token)
        .ok_or_else(|| AuthError::Malformed("zID returned a session without an expiry".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_expiry_is_zauths_else_the_tokens() {
        let from_token = DateTime::from_timestamp(1_700_000_000, 0);
        let stated = expiry("2030-01-02T03:04:05Z", from_token).unwrap();
        assert_eq!(stated.to_rfc3339(), "2030-01-02T03:04:05+00:00");
        assert_eq!(expiry("soon", from_token).ok(), from_token);
        assert!(matches!(expiry("soon", None), Err(AuthError::Malformed(_))));
    }

    #[test]
    fn the_origin_loses_its_trailing_slash() {
        let client = ZidClient::with_origin(" https://zauth.example/ ").unwrap();
        assert_eq!(client.origin(), "https://zauth.example");
        assert!(!format!("{client:?}").contains("http::"));
    }
}
