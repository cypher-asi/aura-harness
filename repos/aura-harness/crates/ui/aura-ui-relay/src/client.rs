//! [`Client`]: aura-api's device relay over HTTPS, signed in with the
//! user's zID (zauth) access token.

use crate::{Command, DeviceState};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use std::time::Duration;
use uuid::Uuid;

/// Longest one relay call may take.
const TIMEOUT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a relay call failed.
#[derive(Debug, thiserror::Error)]
pub enum RelayError {
    /// The origin isn't one a token may be sent to.
    #[error("{0} is not an aura-api origin: use https://host, or http on localhost")]
    Origin(String),
    /// The token was refused: sign in again.
    #[error("aura-api refused the sign-in")]
    Unauthorized,
    /// aura-api answered with an error.
    #[error("aura-api answered {status} {code}")]
    Status { status: u16, code: String },
    /// No answer, or one that couldn't be read.
    #[error("aura-api could not be reached: {0}")]
    Http(#[from] reqwest::Error),
}

impl RelayError {
    /// Whether this is aura-api's 404 for a caller who never signed in
    /// there, which [`Client::sign_in`] fixes.
    #[must_use]
    pub fn needs_sign_in(&self) -> bool {
        matches!(self, Self::Status { status: 404, code } if code == "NOT_FOUND")
    }
}

/// A desktop's published state.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Device {
    pub device_id: Uuid,
    pub state: DeviceState,
}

/// A command waiting for a desktop: its id, and the command when this
/// reader knows its kind (`None` for a newer one, which is taken unread).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub command_id: Uuid,
    pub command: Option<Command>,
}

/// The relay of one aura-api origin.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base: Url,
}

impl Client {
    /// A client of the aura-api at `origin`: `https://host[:port]`, or
    /// `http://` on localhost for development.
    ///
    /// # Errors
    /// [`RelayError::Origin`] for anything else; [`RelayError::Http`] when
    /// the HTTP client can't be built.
    pub fn new(origin: &str) -> Result<Self, RelayError> {
        let base = origin_url(origin).ok_or_else(|| RelayError::Origin(origin.to_string()))?;
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self { http, base })
    }

    /// The origin it calls.
    #[must_use]
    pub fn origin(&self) -> &str {
        self.base.as_str()
    }

    /// Make the caller's account on first use (`POST /v1/sign-in`).
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn sign_in(&self, token: &str) -> Result<(), RelayError> {
        let request = self.http.post(self.url("v1/sign-in")?);
        self.call(request, token).await.map(drop)
    }

    /// Every published desktop state; one this reader can't read is left
    /// out.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn devices(&self, token: &str) -> Result<Vec<Device>, RelayError> {
        #[derive(Deserialize)]
        struct Listed {
            devices: Vec<serde_json::Value>,
        }
        let request = self.http.get(self.url("v1/devices")?);
        let listed: Listed = self.call(request, token).await?.json().await?;
        Ok(listed
            .devices
            .into_iter()
            .filter_map(|device| serde_json::from_value(device).ok())
            .collect())
    }

    /// Publish `device`'s state.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn publish(
        &self,
        token: &str,
        device: Uuid,
        state: &DeviceState,
    ) -> Result<(), RelayError> {
        let request = self.http.put(self.device_url(device, "")?).json(state);
        self.call(request, token).await.map(drop)
    }

    /// Forget `device` and the commands waiting for it.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn forget(&self, token: &str, device: Uuid) -> Result<(), RelayError> {
        let request = self.http.delete(self.device_url(device, "")?);
        self.call(request, token).await.map(drop)
    }

    /// Leave `command` for `device` under a new id, which is returned;
    /// [`Self::resend`] repeats it after a lost answer.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn send(
        &self,
        token: &str,
        device: Uuid,
        command: &Command,
    ) -> Result<Uuid, RelayError> {
        let id = Uuid::now_v7();
        self.resend(token, device, id, command).await?;
        Ok(id)
    }

    /// Leave `command` for `device` under `id`; the same id again
    /// replaces it, so it is never applied twice.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn resend(
        &self,
        token: &str,
        device: Uuid,
        id: Uuid,
        command: &Command,
    ) -> Result<(), RelayError> {
        let url = self.device_url(device, &format!("/commands/{id}"))?;
        let request = self.http.put(url).json(command);
        self.call(request, token).await.map(drop)
    }

    /// The commands waiting for `device`, oldest first.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn commands(&self, token: &str, device: Uuid) -> Result<Vec<Waiting>, RelayError> {
        #[derive(Deserialize)]
        struct Row {
            command_id: Uuid,
            command: serde_json::Value,
        }
        #[derive(Deserialize)]
        struct Listed {
            commands: Vec<Row>,
        }
        let request = self.http.get(self.device_url(device, "/commands")?);
        let listed: Listed = self.call(request, token).await?.json().await?;
        Ok(listed
            .commands
            .into_iter()
            .map(|row| Waiting {
                command_id: row.command_id,
                command: serde_json::from_value(row.command).ok(),
            })
            .collect())
    }

    /// Delete a command `device` applied.
    ///
    /// # Errors
    /// [`RelayError`] when aura-api refuses or can't be reached.
    pub async fn take(&self, token: &str, device: Uuid, command: Uuid) -> Result<(), RelayError> {
        let url = self.device_url(device, &format!("/commands/{command}"))?;
        self.call(self.http.delete(url), token).await.map(drop)
    }

    fn url(&self, path: &str) -> Result<Url, RelayError> {
        self.base
            .join(path)
            .map_err(|_| RelayError::Origin(self.base.to_string()))
    }

    fn device_url(&self, device: Uuid, rest: &str) -> Result<Url, RelayError> {
        self.url(&format!("v1/devices/{device}{rest}"))
    }

    /// Send `request` with `token`; the answer when it is a success.
    async fn call(
        &self,
        request: reqwest::RequestBuilder,
        token: &str,
    ) -> Result<reqwest::Response, RelayError> {
        let response = request.bearer_auth(token).send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(RelayError::Unauthorized);
        }
        Err(RelayError::Status {
            status: status.as_u16(),
            code: error_code(response).await,
        })
    }
}

/// The stable code of an aura-api error body, `{"error":{"code"}}`.
async fn error_code(response: reqwest::Response) -> String {
    #[derive(Deserialize)]
    struct Body {
        error: Inner,
    }
    #[derive(Deserialize)]
    struct Inner {
        code: String,
    }
    response
        .json::<Body>()
        .await
        .map_or_else(|_| "UNKNOWN".to_string(), |body| body.error.code)
}

/// `origin` as a base URL when a token may go there: HTTPS, or HTTP on
/// loopback; no user, query, fragment or path.
pub(crate) fn origin_url(origin: &str) -> Option<Url> {
    let url = Url::parse(origin.trim()).ok()?;
    let loopback = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (loopback && url.scheme() == "http");
    let plain = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/";
    (scheme_ok && url.host().is_some() && plain).then_some(url)
}
