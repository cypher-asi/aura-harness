//! RFC 8628 device-code sign-in for machines that cannot receive the loopback redirect.

use crate::SCOPE;
use aura_auth_kit::{http, CALLBACK_TIMEOUT};
use aura_core_auth::{AuthError, DeviceLogin, LinkGrant};
use serde_json::Value;
use std::time::{Duration, Instant};

use super::provider::{GrokProvider, NAME};

const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

impl GrokProvider {
    pub(super) async fn request_device(&self, client_id: &str) -> Result<DeviceLogin, AuthError> {
        let response = http::client()?
            .post(&self.device_url)
            .form(&[("client_id", client_id), ("scope", SCOPE)])
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))?;
        if !response.status().is_success() {
            return Err(AuthError::Unavailable(
                "Grok device sign-in is unavailable".into(),
            ));
        }
        let body: Value = http::json(NAME, response).await?;
        Ok(DeviceLogin {
            verification_url: text(&body, "verification_uri_complete")
                .or_else(|_| text(&body, "verification_uri"))?,
            user_code: text(&body, "user_code")?,
            device_auth_id: text(&body, "device_code")?,
            client_id: client_id.to_string(),
            interval_secs: interval_secs(&body),
        })
    }

    pub(super) async fn finish_device(&self, login: &DeviceLogin) -> Result<LinkGrant, AuthError> {
        let deadline = Instant::now() + CALLBACK_TIMEOUT;
        let mut wait = login.interval_secs.max(1);
        loop {
            if Instant::now() >= deadline {
                return Err(AuthError::Declined(
                    "Sign-in expired before the code was approved; start again".into(),
                ));
            }
            match self.poll_device(login).await? {
                Poll::Ready(tokens) => return self.grant(&login.client_id, tokens).await,
                Poll::Wait => {}
                Poll::SlowDown => wait = wait.saturating_add(5).min(60),
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    }

    async fn poll_device(&self, login: &DeviceLogin) -> Result<Poll, AuthError> {
        let response = http::client()?
            .post(&self.token_url)
            .form(&[
                ("grant_type", GRANT),
                ("device_code", login.device_auth_id.as_str()),
                ("client_id", login.client_id.as_str()),
            ])
            .send()
            .await
            .map_err(|e| http::unavailable(NAME, &e))?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(Poll::Ready(super::provider::into_tokens(
                serde_json::from_value(body).map_err(|_| {
                    AuthError::Malformed("Grok returned incomplete credentials".into())
                })?,
                SCOPE,
            )?));
        }
        match body["error"].as_str() {
            Some("authorization_pending") => Ok(Poll::Wait),
            Some("slow_down") => Ok(Poll::SlowDown),
            Some("access_denied") => Err(AuthError::Declined("Grok sign-in was declined".into())),
            Some("expired_token") => Err(AuthError::Declined(
                "Sign-in expired before the code was approved; start again".into(),
            )),
            _ => Err(AuthError::Rejected {
                status: status.as_u16(),
                code: "device_code_failed".into(),
                message: "Grok device sign-in failed; start again".into(),
            }),
        }
    }
}

enum Poll {
    Ready(aura_core_auth::OAuthTokens),
    Wait,
    SlowDown,
}

fn text(body: &Value, key: &str) -> Result<String, AuthError> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AuthError::Malformed("Grok returned an incomplete device code".into()))
}

fn interval_secs(body: &Value) -> u64 {
    let secs = match &body["interval"] {
        Value::Number(n) => n.as_u64().unwrap_or(5),
        Value::String(s) => s.parse().unwrap_or(5),
        _ => 5,
    };
    secs.clamp(1, 60)
}
