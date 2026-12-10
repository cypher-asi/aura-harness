//! [`GatewayIdentity`]: asks aura-gateway who a bearer token belongs to.

use super::{AuthError, Identity, ZosUserId};
use crate::config::GatewayConfig;
use async_trait::async_trait;
use reqwest::StatusCode;
use serde::Deserialize;

/// The gateway route that validates a token and names its user.
const ME_PATH: &str = "/v1/auth/me";

/// What `GET /v1/auth/me` answers.
#[derive(Deserialize)]
struct Me {
    user_id: String,
}

/// aura-gateway, as the judge of sign-ins.
pub struct GatewayIdentity {
    http: reqwest::Client,
    origin: String,
}

impl GatewayIdentity {
    /// A client for the gateway in `config`, every call bounded by its
    /// timeout. Redirects are not followed, so a token is only ever sent
    /// to the configured origin.
    ///
    /// # Errors
    /// When the HTTP client can't be built (no TLS roots).
    pub fn new(config: &GatewayConfig) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("aura-api/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            http,
            origin: config.url.clone(),
        })
    }
}

#[async_trait]
impl Identity for GatewayIdentity {
    async fn user(&self, token: &str) -> Result<ZosUserId, AuthError> {
        let response = self
            .http
            .get(format!("{}{ME_PATH}", self.origin))
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| unavailable(&e))?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(AuthError::Refused),
            status => {
                return Err(AuthError::Unavailable(format!(
                    "{ME_PATH} answered {status}"
                )))
            }
        }
        let me: Me = response
            .json()
            .await
            .map_err(|_| AuthError::Unavailable(format!("{ME_PATH} sent no user id")))?;
        ZosUserId::new(me.user_id)
            .ok_or_else(|| AuthError::Unavailable(format!("{ME_PATH} sent a blank user id")))
    }

    /// The gateway's `GET /v1/auth/me` without a token, which a gateway
    /// that can check sign-ins refuses with 401 (or 403). Its `/health`
    /// alone is not enough: a gateway built before that route answers
    /// `/health` while every sign-in fails.
    async fn ping(&self) -> Result<(), AuthError> {
        let response = self
            .http
            .get(format!("{}{ME_PATH}", self.origin))
            .send()
            .await
            .map_err(|e| unavailable(&e))?;
        match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Ok(()),
            StatusCode::NOT_FOUND => Err(AuthError::Unavailable(format!(
                "the gateway has no {ME_PATH}"
            ))),
            status => Err(AuthError::Unavailable(format!(
                "{ME_PATH} without a token answered {status}"
            ))),
        }
    }
}

/// A transport failure, described without the request (which would carry
/// nothing secret, but the reason is all a caller needs).
fn unavailable(error: &reqwest::Error) -> AuthError {
    let why = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "request failed"
    };
    AuthError::Unavailable(why.to_string())
}
