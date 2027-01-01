//! # aura-auth-grok
//!
//! Layer: auth
//!
//! SuperGrok and X Premium plan access through the OAuth client used by
//! Grok Build: PKCE authorization on `auth.x.ai`, a `127.0.0.1` loopback
//! callback, a device-code flow for machines without that callback, and
//! inference against the Grok CLI chat proxy.
//!
//! xAI has published this subscription sign-in for named third-party
//! agents. Aura is not one of those named agents; the flow can change
//! without notice. Every endpoint, header and the client id live in this
//! file so they can be updated in one place.

#![forbid(unsafe_code)]

mod device;
mod provider;

pub use provider::GrokProvider;

/// Public OAuth client id used by Grok Build.
pub const CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
/// Production authority.
pub const AUTH_BASE: &str = "https://auth.x.ai";
/// Authorization endpoint.
pub const AUTHORIZE_URL: &str = "https://auth.x.ai/oauth2/authorize";
/// Token endpoint (code exchange, refresh and device-code poll).
pub const TOKEN_URL: &str = "https://auth.x.ai/oauth2/token";
/// Device authorization endpoint.
pub const DEVICE_URL: &str = "https://auth.x.ai/oauth2/device/code";
/// Token revocation endpoint.
pub const REVOKE_URL: &str = "https://auth.x.ai/oauth2/revoke";
/// Account profile.
pub const USERINFO_URL: &str = "https://auth.x.ai/oauth2/userinfo";
/// Scopes requested at sign-in.
pub const SCOPE: &str = "openid profile email offline_access grok-cli:access api:access";
/// Scope that grants plan inference usage.
pub const PLAN_SCOPE: &str = "grok-cli:access";
/// Both permissions are required for a linked account to call /responses.
#[must_use]
pub fn can_infer(tokens: &aura_core_auth::OAuthTokens) -> bool {
    tokens.has_scope(PLAN_SCOPE) && tokens.has_scope("api:access")
}
/// Referrer Grok records for this sign-in.
pub const REFERRER: &str = "aura";
/// Header the CLI chat proxy requires on subscription calls.
pub const TOKEN_AUTH_HEADER: &str = "X-XAI-Token-Auth";
/// Value of [`TOKEN_AUTH_HEADER`].
pub const TOKEN_AUTH_VALUE: &str = "xai-grok-cli";
/// Grok CLI protocol level for the subscription proxy. Identify Aura separately.
pub const GROK_PROXY_HEADERS: &[(&str, &str)] = &[
    (TOKEN_AUTH_HEADER, TOKEN_AUTH_VALUE),
    ("x-grok-client-version", "1.0.13"),
    ("x-grok-client-identifier", "aura"),
    ("x-grok-client-mode", "cli"),
    ("x-authenticateresponse", "authenticate-response"),
];
/// CLI chat proxy base. Requests are `POST {base}/responses`.
pub const API_BASE: &str = "https://cli-chat-proxy.grok.com/v1";
/// Shown before sign-in so users accept the terms risk knowingly.
pub const TERMS_NOTICE: &str = "Grok plan access uses the sign-in flow built for Grok Build. \
xAI has published that flow for named third-party agents; Aura is not one of them, \
and the flow can change without notice.";
