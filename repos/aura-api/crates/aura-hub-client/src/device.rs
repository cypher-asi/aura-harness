//! [`DeviceApi`]: a device of the user setting up and ending a hub's
//! access, with the user's own zID token.

use crate::{answer, http, transport, trimmed, HubApiError, Jwk};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// A hub as aura-api keeps it: what a device needs of the `hubs` row.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HubView {
    pub hub_id: String,
    pub state: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub machine: Option<String>,
}

/// A grant as aura-api keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GrantView {
    pub hub_id: String,
    /// Its user, a zID identity id.
    pub user: String,
    pub jkt: String,
    pub scopes: Vec<String>,
    pub expires_at_ms: i64,
    #[serde(default)]
    pub revoked_at_ms: Option<i64>,
}

/// A device's client for the hub routes.
#[derive(Debug, Clone)]
pub struct DeviceApi {
    http: reqwest::Client,
    origin: String,
}

impl DeviceApi {
    /// A client for aura-api at `origin`.
    ///
    /// # Errors
    /// [`HubApiError::Transport`] when the HTTP client can't be built.
    pub fn new(origin: &str, timeout: Duration) -> Result<Self, HubApiError> {
        Ok(Self {
            http: http(timeout)?,
            origin: trimmed(origin),
        })
    }

    /// The user's hub, if they have a live one.
    ///
    /// # Errors
    /// [`HubApiError`] for anything but 404.
    pub async fn hub(&self, zid: &str) -> Result<Option<HubView>, HubApiError> {
        match self.call(zid, Method::GET, "/v1/hub", None).await {
            Ok(body) => hub_of(&body).map(Some),
            Err(HubApiError::Refused { status: 404, .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Register (or, from the session that registered it, update) the
    /// user's hub with `registration`, aura-api's `POST /v1/hub` body.
    ///
    /// # Errors
    /// [`HubApiError::Refused`] with `HUB_TAKEN` while another live hub
    /// holds the account, or `FRESH_SIGN_IN_REQUIRED`.
    pub async fn register(&self, zid: &str, registration: &Value) -> Result<HubView, HubApiError> {
        let body = self
            .call(zid, Method::POST, "/v1/hub", Some(registration))
            .await?;
        hub_of(&body)
    }

    /// Grant `key` to the user's hub `hub_id`. Needs a sign-in under 10
    /// minutes old.
    ///
    /// # Errors
    /// [`HubApiError::Refused`]: `FRESH_SIGN_IN_REQUIRED`, or 404 when
    /// `hub_id` isn't the user's hub.
    pub async fn grant(
        &self,
        zid: &str,
        hub_id: &str,
        key: &Jwk,
    ) -> Result<GrantView, HubApiError> {
        let body = json!({ "hub_id": hub_id, "public_key": key });
        let answer = self
            .call(zid, Method::POST, "/v1/hub/grants", Some(&body))
            .await?;
        grant_of(&answer)
    }

    /// Extend the grant of `hub_id` when it is within 30 days of its end.
    ///
    /// # Errors
    /// [`HubApiError::Refused`] when it is revoked or expired.
    pub async fn extend(&self, zid: &str, hub_id: &str) -> Result<GrantView, HubApiError> {
        let path = format!("/v1/hub/grants/{hub_id}/extend");
        let answer = self.call(zid, Method::POST, &path, None).await?;
        grant_of(&answer)
    }

    /// Revoke the grant of `hub_id`: aura-api refuses the hub within a
    /// minute. Revoking a grant that isn't there succeeds.
    ///
    /// # Errors
    /// [`HubApiError`] when aura-api can't be reached or refuses.
    pub async fn revoke(&self, zid: &str, hub_id: &str) -> Result<(), HubApiError> {
        let path = format!("/v1/hub/grants/{hub_id}");
        self.call(zid, Method::DELETE, &path, None)
            .await
            .map(|_| ())
    }

    async fn call(
        &self,
        zid: &str,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, HubApiError> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.origin))
            .bearer_auth(zid);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request.send().await.map_err(|e| transport(path, &e))?;
        answer(response).await
    }
}

fn hub_of(body: &Value) -> Result<HubView, HubApiError> {
    serde_json::from_value(body["hub"].clone())
        .map_err(|e| HubApiError::Malformed(format!("the hub: {e}")))
}

fn grant_of(body: &Value) -> Result<GrantView, HubApiError> {
    serde_json::from_value(body["grant"].clone())
        .map_err(|e| HubApiError::Malformed(format!("the grant: {e}")))
}
