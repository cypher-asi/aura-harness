//! Device-code sign-in for machines that cannot receive the loopback redirect.

use crate::DEVICE_REDIRECT;
use aura_auth_kit::{http, CALLBACK_TIMEOUT};
use aura_core_auth::{AuthError, DeviceLogin, LinkGrant};
use serde_json::Value;
use std::time::{Duration, Instant};

use super::provider::{ChatgptProvider, NAME};

const PATH: &str = "/api/accounts/deviceauth";

pub(crate) struct DeviceCode {
    code: String,
    verifier: String,
}

impl ChatgptProvider {
    pub(super) async fn request_device(&self, client_id: &str) -> Result<DeviceLogin, AuthError> {
        let response = self
            .post_json(
                &format!("{PATH}/usercode"),
                &serde_json::json!({"client_id": client_id}),
            )
            .await?;
        if !response.status().is_success() {
            return Err(AuthError::Unavailable(
                "ChatGPT device sign-in is unavailable".into(),
            ));
        }
        let body: Value = http::json(NAME, response).await?;
        Ok(DeviceLogin {
            verification_url: format!("{}/codex/device", self.auth_base()),
            user_code: text(&body, "user_code")?,
            device_auth_id: text(&body, "device_auth_id")?,
            client_id: client_id.to_string(),
            interval_secs: interval_secs(&body),
        })
    }

    pub(super) async fn finish_device(&self, login: &DeviceLogin) -> Result<LinkGrant, AuthError> {
        let deadline = Instant::now() + CALLBACK_TIMEOUT;
        loop {
            if Instant::now() >= deadline {
                return Err(AuthError::Declined(
                    "Sign-in expired before the code was approved; start again".into(),
                ));
            }
            if let Some(code) = self.poll_device(login).await? {
                return self
                    .grant_from_code(
                        &login.client_id,
                        &code.code,
                        DEVICE_REDIRECT,
                        &code.verifier,
                        None,
                    )
                    .await;
            }
            tokio::time::sleep(Duration::from_secs(login.interval_secs.max(1))).await;
        }
    }

    pub(crate) async fn poll_device(
        &self,
        login: &DeviceLogin,
    ) -> Result<Option<DeviceCode>, AuthError> {
        let response = self
            .post_json(
                &format!("{PATH}/token"),
                &serde_json::json!({
                    "device_auth_id": login.device_auth_id,
                    "user_code": login.user_code,
                }),
            )
            .await?;
        let status = response.status();
        if status.as_u16() == 403 || status.as_u16() == 404 {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(AuthError::Rejected {
                status: status.as_u16(),
                code: "device_code_failed".into(),
                message: "ChatGPT device sign-in failed; start again".into(),
            });
        }
        let body: Value = http::json(NAME, response).await?;
        Ok(Some(DeviceCode {
            code: text(&body, "authorization_code")?,
            verifier: text(&body, "code_verifier")?,
        }))
    }
}

fn text(body: &Value, key: &str) -> Result<String, AuthError> {
    body[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| AuthError::Malformed("ChatGPT returned an incomplete device code".into()))
}

fn interval_secs(body: &Value) -> u64 {
    let secs = match &body["interval"] {
        Value::Number(n) => n.as_u64().unwrap_or(5),
        Value::String(s) => s.parse().unwrap_or(5),
        _ => 5,
    };
    secs.clamp(1, 60)
}
