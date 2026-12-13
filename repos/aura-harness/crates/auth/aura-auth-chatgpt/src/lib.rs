//! # aura-auth-chatgpt
//!
//! Layer: auth
//!
//! ChatGPT plan access through the OAuth client used by Codex: PKCE
//! authorization on `auth.openai.com`, a `127.0.0.1` callback on the
//! two ports Codex allowlists (1455, then 1457), a device-code flow for
//! machines without that callback, and inference against the Codex
//! Responses API.
//!
//! OpenAI does not publish this flow for third-party clients; its terms
//! may restrict subscription use outside Codex. Every endpoint, header
//! and the client id live in this file so they can be updated in one place.

#![forbid(unsafe_code)]

mod device;
mod identity;
mod provider;

pub use provider::ChatgptProvider;

/// Public OAuth client id used by Codex.
pub const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
/// Production authority.
pub const AUTH_BASE: &str = "https://auth.openai.com";
/// Authorization endpoint.
pub const AUTHORIZE_URL: &str = "https://auth.openai.com/oauth/authorize";
/// Token endpoint (code exchange and refresh).
pub const TOKEN_URL: &str = "https://auth.openai.com/oauth/token";
/// Redirect registered for the device-code exchange.
pub const DEVICE_REDIRECT: &str = "https://auth.openai.com/deviceauth/callback";
/// Scopes requested at sign-in.
pub const SCOPE: &str =
    "openid profile email offline_access api.connectors.read api.connectors.invoke";
/// id_token claim namespace that carries the plan and account id.
pub const AUTH_CLAIM: &str = "https://api.openai.com/auth";
/// `originator` the Codex edge requires. See [`TERMS_NOTICE`].
pub const ORIGINATOR: &str = "codex_cli_rs";
/// `User-Agent` paired with [`ORIGINATOR`]: Codex at
/// [`aura_core_auth::codex_client_version`]. A default client is
/// rejected, and an older version is offered fewer models.
#[must_use]
pub fn user_agent() -> String {
    format!("{ORIGINATOR}/{}", aura_core_auth::codex_client_version())
}
/// Codex Responses API base. Requests are `POST {base}/responses`.
pub const API_BASE: &str = "https://chatgpt.com/backend-api/codex";
/// Where users can check plan usage.
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";
/// Ports Codex allowlists for the loopback redirect, in try order.
pub const REDIRECT_PORTS: &[u16] = &[1455, 1457];
/// Shown before sign-in so users accept the terms risk knowingly.
pub const TERMS_NOTICE: &str = "ChatGPT plan access uses the sign-in flow built for Codex. \
OpenAI's terms may not allow plan use in other apps, and the flow can change without notice.";
