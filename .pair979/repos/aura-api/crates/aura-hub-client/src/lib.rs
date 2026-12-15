//! # aura-hub-client
//!
//! A hub's side of aura-api's hub tokens
//! (`repos/aura-harness/docs/cloud-isolation.md`, section 5.1, option B),
//! and the device calls that set them up. aura-api's own tests use it, so
//! the two sides are checked against each other; the harness uses it by
//! path, as it does `aura-zauth`.
//!
//! - [`HubKey`]: the Ed25519 key pair a hub makes for itself. Only its
//!   public half ([`HubKey::jwk`]) ever leaves the hub.
//! - [`HubApi`]: the hub calling aura-api. It exchanges a signed
//!   assertion for a 15-minute hub token, keeps it until shortly before
//!   it expires, and sends it with a fresh DPoP proof on every request.
//! - [`DeviceApi`]: a device of the user, with their ZID token,
//!   registering the hub and granting, extending or revoking its key.
//!
//! # Invariants
//!
//! - Nothing here holds a bearer secret for aura-api: a hub token is
//!   useless without the key, and the key never leaves [`HubKey`].
//! - Tokens and keys are never logged or put in an error.
//! - Every call is bounded by the client's timeout and follows no
//!   redirect, so a token only goes to the configured origin.

mod client;
mod device;
pub mod github;
mod jose;
mod key;
pub mod records;

pub use client::{HubApi, HubIdentity, INSUFFICIENT_SCOPE};
pub use device::{is_machine_name, CloudBuildSource, CloudHubView, DeviceApi, GrantView, HubView};
pub use jose::{sha256_b64, thumbprint, Jwk};
pub use key::HubKey;

use std::time::Duration;

/// How long one call to aura-api may take.
pub const TIMEOUT: Duration = Duration::from_secs(20);

/// A call to aura-api that failed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum HubApiError {
    /// aura-api couldn't be reached or didn't answer in time.
    #[error("aura-api could not be reached: {0}")]
    Transport(String),
    /// aura-api answered with an error.
    #[error("aura-api refused ({status} {code}): {message}")]
    Refused {
        status: u16,
        /// The stable code, like `HUB_GRANT_NOT_LIVE`.
        code: String,
        message: String,
        /// The whole error object, with what else the refusal names (a
        /// record op's seq and head).
        detail: serde_json::Value,
    },
    /// aura-api's answer wasn't what was expected.
    #[error("aura-api's answer was malformed: {0}")]
    Malformed(String),
    /// The hub's key couldn't be read, made or used.
    #[error("the hub key: {0}")]
    Key(String),
}

impl HubApiError {
    /// Whether aura-api said the grant is revoked or expired, or the hub
    /// was retired: asking again won't help until a device grants anew.
    #[must_use]
    pub fn is_not_live(&self) -> bool {
        matches!(self, Self::Refused { code, .. } if code == "HUB_GRANT_NOT_LIVE")
    }
}

/// The HTTP client every call goes through: bounded, no redirects.
///
/// # Errors
/// [`HubApiError::Transport`] when it can't be built (no TLS roots).
fn http(timeout: Duration) -> Result<reqwest::Client, HubApiError> {
    reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("aura-hub/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| HubApiError::Transport("the HTTP client could not be built".to_string()))
}

/// What a response says: its JSON on success, else the refusal it
/// carries.
async fn answer(response: reqwest::Response) -> Result<serde_json::Value, HubApiError> {
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| transport("reading the answer", &e))?;
    let body: serde_json::Value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    if status.is_success() {
        return Ok(body);
    }
    let field = |name: &str| body["error"][name].as_str().unwrap_or_default().to_string();
    Err(HubApiError::Refused {
        status: status.as_u16(),
        code: field("code"),
        message: field("message"),
        detail: body["error"].clone(),
    })
}

/// A transport failure while `doing` something, without the request.
fn transport(doing: &str, error: &reqwest::Error) -> HubApiError {
    let why = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "the request failed"
    };
    HubApiError::Transport(format!("{doing}: {why}"))
}

/// `origin` without blanks or a trailing `/`.
fn trimmed(origin: &str) -> String {
    origin.trim().trim_end_matches('/').to_string()
}
