//! OAuth data shared by subscription providers and credential storage.

use crate::{Owner, ProviderKind};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Tokens issued by a subscription provider. Secret: never log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthTokens {
    /// Bearer access token.
    pub access_token: String,
    /// Refresh token, when renewable access was granted.
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// OIDC id token, when issued.
    #[serde(default)]
    pub id_token: Option<String>,
    /// Space-separated granted scopes.
    #[serde(default)]
    pub scope: String,
    /// When the access token expires.
    pub expires_at: DateTime<Utc>,
    /// When the access token was issued; `None` for tokens kept before
    /// it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issued_at: Option<DateTime<Utc>>,
}

impl OAuthTokens {
    /// Whether the access token expires within `seconds` of `now`.
    #[must_use]
    pub fn expires_within(&self, now: DateTime<Utc>, seconds: i64) -> bool {
        self.expires_at <= now + Duration::seconds(seconds)
    }

    /// Whether half the access token's lifetime is over at `now`; `false`
    /// when its issue time is not known.
    #[must_use]
    pub fn half_used(&self, now: DateTime<Utc>) -> bool {
        self.issued_at
            .is_some_and(|issued| now >= issued + (self.expires_at - issued) / 2)
    }

    /// Whether `scope` was granted.
    #[must_use]
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scope.split_whitespace().any(|s| s == scope)
    }
}

impl fmt::Debug for OAuthTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthTokens")
            .field("access_token", &"<redacted>")
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| "<redacted>"),
            )
            .field("id_token", &self.id_token.as_ref().map(|_| "<redacted>"))
            .field("scope", &self.scope)
            .field("expires_at", &self.expires_at)
            .field("issued_at", &self.issued_at)
            .finish()
    }
}

/// Health of a linked subscription.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LinkStatus {
    /// Usable for inference.
    #[default]
    Active,
    /// Credentials were revoked or expired; sign in again.
    ReauthRequired {
        /// Safe, user-facing reason.
        reason: String,
    },
}

/// Non-secret metadata for a subscription linked to an identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedAccount {
    /// Local id of this link.
    pub id: String,
    /// Subscription provider.
    pub provider: ProviderKind,
    /// Identity that owns the link.
    pub owner: Owner,
    /// Provider subject (stable account id).
    pub subject: String,
    /// Email or other display label.
    pub label: String,
    /// OAuth client id the tokens were issued to.
    pub client_id: String,
    /// Whether the plan grants inference usage.
    pub plan_enabled: bool,
    /// Access-token expiry, for status display.
    pub expires_at: DateTime<Utc>,
    /// When the link was created.
    pub created_at: DateTime<Utc>,
    /// Current health.
    #[serde(default)]
    pub status: LinkStatus,
    /// Plan tier reported by the provider (e.g. `Max 20x`, `Plus`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The last characters of the access token ([`token_tail`]), so a
    /// page can show which token is in use without holding it. `None`
    /// for links kept before it was, and for very short tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_tail: Option<String>,
}

/// How many characters of a token [`token_tail`] keeps.
pub const TOKEN_TAIL_CHARS: usize = 4;

/// A token shorter than this keeps no tail: four characters would give
/// away too much of it.
const TOKEN_TAIL_MIN_LEN: usize = 12;

/// The last [`TOKEN_TAIL_CHARS`] characters of `token`, which are not
/// secret on their own; `None` when the token is shorter than twelve
/// characters.
#[must_use]
pub fn token_tail(token: &str) -> Option<String> {
    let count = token.chars().count();
    if count < TOKEN_TAIL_MIN_LEN {
        return None;
    }
    Some(token.chars().skip(count - TOKEN_TAIL_CHARS).collect())
}

impl LinkedAccount {
    /// Whether the link can supply inference credentials.
    #[must_use]
    pub fn usable(&self) -> bool {
        self.plan_enabled && self.status == LinkStatus::Active
    }

    /// Provider and tier, e.g. `Claude Max 20x`, or just `Claude` when
    /// the tier is unknown.
    #[must_use]
    pub fn plan_name(&self) -> String {
        match &self.plan {
            Some(tier) => format!("{} {tier}", self.provider.label()),
            None => self.provider.label().to_string(),
        }
    }
}

/// One linked account of a plan, as the model layer routes between them
/// ([`crate::CredentialResolver::accounts`]). Not secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanAccount {
    /// The link's local id ([`LinkedAccount::id`]), stable while it stays
    /// linked.
    pub id: String,
    /// Subscription provider.
    pub provider: ProviderKind,
    /// Email or other display label.
    pub label: String,
    /// Plan tier reported by the provider (e.g. `Max 20x`, `Plus`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

impl From<&LinkedAccount> for PlanAccount {
    fn from(link: &LinkedAccount) -> Self {
        Self {
            id: link.id.clone(),
            provider: link.provider,
            label: link.label.clone(),
            plan: link.plan.clone(),
        }
    }
}

/// Result of a successful code exchange or refresh.
#[derive(Debug, Clone)]
pub struct LinkGrant {
    /// Issued tokens.
    pub tokens: OAuthTokens,
    /// Provider subject, when the provider identifies the account.
    pub subject: Option<String>,
    /// Email or display label, when known.
    pub label: Option<String>,
    /// Client id the tokens belong to.
    pub client_id: String,
    /// Whether the grant allows plan inference usage.
    pub plan_enabled: bool,
}

/// A loopback redirect served by a local listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopbackRedirect {
    /// Host written into the redirect URI (`127.0.0.1` or `localhost`).
    /// The listener always binds `127.0.0.1`.
    pub host: &'static str,
    /// Callback path, e.g. `/callback`.
    pub path: &'static str,
    /// Ports to try, in order. Empty binds an OS-assigned port.
    pub ports: &'static [u16],
}

/// A device-code sign-in the caller polls until the user approves it.
///
/// `device_auth_id` is a secret: it is redacted in [`Debug`].
#[derive(Clone)]
pub struct DeviceLogin {
    /// Page where the user enters [`Self::user_code`].
    pub verification_url: String,
    /// Code the user types on that page.
    pub user_code: String,
    /// Server id for the poll. Secret.
    pub device_auth_id: String,
    /// OAuth client the code was issued to.
    pub client_id: String,
    /// Seconds between polls.
    pub interval_secs: u64,
}

impl fmt::Debug for DeviceLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceLogin")
            .field("verification_url", &self.verification_url)
            .field("user_code", &self.user_code)
            .field("device_auth_id", &"<redacted>")
            .field("client_id", &self.client_id)
            .field("interval_secs", &self.interval_secs)
            .finish()
    }
}

/// How the provider returns the authorization code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RedirectStrategy {
    /// Automatic browser callback to a local listener.
    pub loopback: Option<LoopbackRedirect>,
    /// Hosted page that displays a code for the user to paste.
    pub manual: Option<&'static str>,
}

/// One authorization attempt. Secret: holds the PKCE verifier.
#[derive(Clone)]
pub struct AuthorizationRequest {
    /// Client id used for this attempt.
    pub client_id: String,
    /// Redirect URI registered for this attempt.
    pub redirect_uri: String,
    /// Anti-CSRF state.
    pub state: String,
    /// OIDC nonce.
    pub nonce: String,
    /// PKCE verifier.
    pub code_verifier: String,
    /// PKCE S256 challenge.
    pub code_challenge: String,
    /// Account hint when reconnecting an existing link.
    pub login_hint: Option<String>,
}

impl fmt::Debug for AuthorizationRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthorizationRequest")
            .field("client_id", &self.client_id)
            .field("redirect_uri", &self.redirect_uri)
            .field("login_hint", &self.login_hint)
            .finish_non_exhaustive()
    }
}

/// Parameters delivered to the redirect URI (or pasted by the user).
#[derive(Clone, Default, Deserialize)]
pub struct CallbackParams {
    /// Authorization code.
    #[serde(default)]
    pub code: Option<String>,
    /// Echoed state.
    #[serde(default)]
    pub state: String,
    /// Issued client id (dynamic registration).
    #[serde(default)]
    pub client_id: Option<String>,
    /// OAuth error code when the user declined.
    #[serde(default)]
    pub error: Option<String>,
}

impl fmt::Debug for CallbackParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackParams")
            .field("code", &self.code.as_ref().map(|_| "<redacted>"))
            .field("client_id", &self.client_id)
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

/// Credentials a model provider attaches to one request. Secret: never log.
#[derive(Clone, PartialEq, Eq)]
pub struct InferenceCredential {
    /// Provider the credential belongs to.
    pub provider: ProviderKind,
    /// Bearer token for the `Authorization` header.
    pub bearer: String,
    /// Additional headers the provider requires.
    pub headers: Vec<(String, String)>,
    /// Text the provider requires at the start of the system prompt.
    pub system_preamble: Option<String>,
}

impl fmt::Debug for InferenceCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InferenceCredential")
            .field("provider", &self.provider)
            .field("bearer", &"<redacted>")
            .field("headers", &self.headers)
            .field("system_preamble", &self.system_preamble)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(expires_in: i64) -> OAuthTokens {
        OAuthTokens {
            access_token: "secret-access".into(),
            refresh_token: Some("secret-refresh".into()),
            id_token: None,
            scope: "openid chatgpt.tokens.use.direct".into(),
            expires_at: Utc::now() + Duration::seconds(expires_in),
            issued_at: None,
        }
    }

    #[test]
    fn debug_never_prints_secrets() {
        let rendered = format!("{:?}", tokens(600));
        assert!(!rendered.contains("secret-"), "{rendered}");
        let credential = InferenceCredential {
            provider: ProviderKind::Claude,
            bearer: "secret-bearer".into(),
            headers: vec![],
            system_preamble: None,
        };
        assert!(!format!("{credential:?}").contains("secret-"));
    }

    #[test]
    fn expiry_and_scope_checks() {
        let now = Utc::now();
        assert!(tokens(30).expires_within(now, 60));
        assert!(!tokens(600).expires_within(now, 60));
        assert!(tokens(600).has_scope("chatgpt.tokens.use.direct"));
        assert!(!tokens(600).has_scope("chatgpt.tokens"));
    }

    #[test]
    fn a_token_is_half_used_halfway_from_its_issue_to_its_expiry() {
        let now = Utc::now();
        let issued = |ago: i64| OAuthTokens {
            issued_at: Some(now - Duration::seconds(ago)),
            ..tokens(3 * 3600)
        };
        assert!(issued(5 * 3600).half_used(now), "5h of 8h used");
        assert!(!issued(3600).half_used(now), "1h of 4h used");
        assert!(
            !tokens(60).half_used(now),
            "without an issue time, only the expiry counts"
        );
    }

    #[test]
    fn tokens_kept_before_their_issue_time_was_still_read() {
        let kept = r#"{"access_token":"a","expires_at":"2030-01-01T00:00:00Z"}"#;
        let tokens: OAuthTokens = serde_json::from_str(kept).unwrap();
        assert_eq!(tokens.issued_at, None);
        let written = serde_json::to_string(&tokens).unwrap();
        assert!(!written.contains("issued_at"), "{written}");
    }

    #[test]
    fn a_token_tail_keeps_only_the_last_four_characters() {
        assert_eq!(
            token_tail("sk-ant-oat01-secret-abcd").as_deref(),
            Some("abcd")
        );
        assert_eq!(token_tail("ééééééééwxyz").as_deref(), Some("wxyz"));
        assert_eq!(token_tail("short-token"), None, "under twelve characters");
        assert_eq!(token_tail(""), None);
    }

    #[test]
    fn links_kept_before_the_token_tail_load_without_one() {
        let kept = r#"{"id":"l1","provider":"claude","owner":{"kind":"local"},"subject":"s",
            "label":"a@x.com","client_id":"c","plan_enabled":true,
            "expires_at":"2030-01-01T00:00:00Z","created_at":"2025-06-15T15:06:40Z"}"#;
        let link: LinkedAccount = serde_json::from_str(kept).unwrap();
        assert_eq!(link.token_tail, None);
        let written = serde_json::to_string(&link).unwrap();
        assert!(!written.contains("token_tail"), "{written}");
    }
}
