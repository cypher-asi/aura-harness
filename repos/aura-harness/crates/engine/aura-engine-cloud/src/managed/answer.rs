//! Reading the Aura API's answers: a body within its size limit, or the
//! error that says who stopped the request.
//!
//! ## Invariants
//!
//! - Response text is shown only when it is a launch failure the API
//!   wrote for the user ([`model::launch_failure`], [`model::explanation`]).
//!   Any other body is reduced to its status.
//! - No failure here is reported as boxd's: boxd is behind the API.

use aura_launch::wire::{Code, LaunchFailure, Next, Phase};
use reqwest::StatusCode;
use serde::de::DeserializeOwned;

use super::{model, ManagedProvider, TIMEOUT};
use crate::error::{ApiFault, CloudError, CloudResult};

impl ManagedProvider {
    pub(super) async fn decode<T: DeserializeOwned>(
        &self,
        action: &'static str,
        response: reqwest::Response,
        max_bytes: usize,
    ) -> CloudResult<T> {
        let status = response.status();
        if !status.is_success() {
            let other = CloudError::Api {
                op: action,
                fault: ApiFault::Status(status.as_u16()),
            };
            return Err(self.refusal(action, response, other).await);
        }
        self.read_json(action, response, max_bytes).await
    }

    // Only trust known status/code pairs. Response text is shown only as
    // the message of a launch failure (`model::explanation`).
    pub(super) async fn refusal(
        &self,
        action: &'static str,
        response: reqwest::Response,
        other: CloudError,
    ) -> CloudError {
        match response.status() {
            StatusCode::FORBIDDEN
                if matches!(action, "select" | "bootstrap" | "model" | "wake" | "list") =>
            {
                let body = self
                    .read_json::<serde_json::Value>("refusal", response, 4096)
                    .await
                    .ok();
                // A model refusal is shown as the API wrote it: who
                // stopped the selection, why, and what to do.
                if let Some(failure) = body.as_ref().and_then(model::launch_failure) {
                    if action == "model" {
                        return CloudError::Launch(Box::new(failure));
                    }
                }
                let code = body.as_ref().and_then(|v| v["error"]["code"].as_str());
                let explained = body.as_ref().and_then(model::explanation);
                model::refusal(action, code, explained)
            }
            StatusCode::FORBIDDEN => CloudError::FleetDenied(action),
            StatusCode::UNAUTHORIZED => {
                let body = self
                    .read_json::<serde_json::Value>("refusal", response, 4096)
                    .await
                    .ok();
                let code = body.as_ref().and_then(|v| v["error"]["code"].as_str());
                match code {
                    Some("FRESH_SIGN_IN_REQUIRED") => CloudError::FreshSignInRequired(action),
                    _ => CloudError::Launch(Box::new(LaunchFailure::new(
                        Phase::Authorize,
                        Code::SignInRequired,
                        Next::SignIn,
                        format!(
                            "The Aura API did not accept this app's ZID session for `{action}`."
                        ),
                    ))),
                }
            }
            _ => other,
        }
    }

    pub(super) async fn read_json<T: DeserializeOwned>(
        &self,
        action: &'static str,
        mut response: reqwest::Response,
        max_bytes: usize,
    ) -> CloudResult<T> {
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| self.request_error(action, &err))?
        {
            if chunk.len() > max_bytes - bytes.len() {
                return Err(invalid(action));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid(action))
    }

    pub(super) fn request_error(&self, op: &'static str, err: &reqwest::Error) -> CloudError {
        let fault = if err.is_timeout() {
            ApiFault::TimedOut(TIMEOUT)
        } else if err.is_decode() {
            ApiFault::Unreadable
        } else {
            ApiFault::Unreachable
        };
        CloudError::Api { op, fault }
    }
}

/// This app has no ZID session to ask the Aura API with.
pub(super) fn signed_out(message: &str) -> CloudError {
    CloudError::declined(
        Phase::Authorize,
        Code::SignInRequired,
        Next::SignIn,
        message,
    )
}

/// The Aura API answered `op` with something unreadable or mismatched.
pub(super) fn invalid(op: &'static str) -> CloudError {
    CloudError::Api {
        op,
        fault: ApiFault::Unreadable,
    }
}

pub(super) fn unsupported(op: &'static str) -> CloudError {
    CloudError::NotOnManaged(op)
}
