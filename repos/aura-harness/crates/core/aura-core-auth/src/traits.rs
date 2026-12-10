//! Contracts implemented by each auth-method crate.

use crate::{
    AuthError, AuthorizationRequest, CallbackParams, DeviceLogin, InferenceCredential, LinkGrant,
    LinkedAccount, OAuthTokens, PlanAccount, ProviderKind, RedirectStrategy, ZidSession,
};
use async_trait::async_trait;

/// An account system that owns credentials on this machine (zID).
#[async_trait]
pub trait IdentityProvider: Send + Sync {
    /// Which provider this is.
    fn kind(&self) -> ProviderKind;

    /// Sign in with email and password.
    async fn login(&self, email: &str, password: &str) -> Result<ZidSession, AuthError>;

    /// Renew `session`'s tokens, spending its refresh token. Must return
    /// [`AuthError::ReauthRequired`] when the session is gone for good and
    /// [`AuthError::Unavailable`] for passing failures.
    async fn refresh(&self, session: &ZidSession) -> Result<ZidSession, AuthError>;

    /// Best-effort remote sign-out: end `session` at the provider.
    async fn logout(&self, session: &ZidSession);
}

/// A personal plan that supplies inference credentials via OAuth.
///
/// Implementations are stateless protocol adapters; the caller owns the
/// callback listener, attempt state and persistence.
#[async_trait]
pub trait SubscriptionProvider: Send + Sync {
    /// Which provider this is.
    fn kind(&self) -> ProviderKind;

    /// How the provider delivers the authorization code.
    fn redirect(&self) -> RedirectStrategy;

    /// Whether paste mode is a device code this provider polls, rather
    /// than a code the user pastes.
    fn uses_device_code(&self) -> bool {
        false
    }

    /// Start that device-code sign-in.
    async fn start_device(&self, _client_id: &str) -> Result<DeviceLogin, AuthError> {
        Err(AuthError::Invalid(format!(
            "{} has no device-code sign-in",
            self.kind().label()
        )))
    }

    /// Poll `login` until the user approves it or the attempt fails.
    async fn complete_device(&self, _login: &DeviceLogin) -> Result<LinkGrant, AuthError> {
        Err(AuthError::Invalid(format!(
            "{} has no device-code sign-in",
            self.kind().label()
        )))
    }

    /// Client id for a new attempt. `previous` is the id issued to an
    /// earlier attempt or to the link being reconnected.
    fn client_id(&self, previous: Option<&str>) -> String;

    /// Browser URL that starts the attempt.
    fn authorization_url(&self, request: &AuthorizationRequest) -> Result<String, AuthError>;

    /// Exchange the callback's code for tokens.
    async fn exchange(
        &self,
        request: &AuthorizationRequest,
        callback: &CallbackParams,
    ) -> Result<LinkGrant, AuthError>;

    /// Renew `tokens`. Must return [`AuthError::ReauthRequired`] when
    /// the refresh grant is permanently invalid and
    /// [`AuthError::Unavailable`] for transient failures.
    async fn refresh(
        &self,
        account: &LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<LinkGrant, AuthError>;

    /// Best-effort remote revocation on unlink.
    async fn revoke(&self, _account: &LinkedAccount, _tokens: &OAuthTokens) {}

    /// Plan tier the account behind `tokens` is on (e.g. `Max 20x`).
    /// Best-effort: `None` when the provider does not say.
    async fn plan_tier(&self, _tokens: &OAuthTokens) -> Option<String> {
        None
    }

    /// Whether the provider still takes `tokens`' access token:
    /// `Some(false)` when it refuses it (revoked or invalid), `None` when
    /// it can't be asked or didn't say. Best-effort, one cheap request.
    async fn token_works(&self, _tokens: &OAuthTokens) -> Option<bool> {
        None
    }

    /// Request credentials for model calls.
    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential;

    /// Link with an API key the user pasted instead of an authorization
    /// code, for providers that issue long-lived keys (OpenRouter).
    /// The default refuses: OAuth-only providers have no such key.
    async fn accept_api_key(&self, _key: &str) -> Result<LinkGrant, AuthError> {
        Err(AuthError::Invalid(format!(
            "{} does not take an API key; paste the code its sign-in page shows",
            self.kind().label()
        )))
    }

    /// Whether `pasted` looks like an API key this provider would take
    /// through [`Self::accept_api_key`] rather than an authorization code.
    fn is_api_key(&self, _pasted: &str) -> bool {
        false
    }
}

/// Supplies fresh subscription credentials to the model layer.
///
/// A provider may have several linked accounts. [`Self::accounts`] lists
/// them and [`Self::account_credential`] signs for one; a resolver that
/// does not tell accounts apart lists none, and the model layer then uses
/// [`Self::inference_credential`] alone.
#[async_trait]
pub trait CredentialResolver: Send + Sync {
    /// Credentials for the active identity's link to `provider`,
    /// refreshed when close to expiry. With several linked, the first
    /// usable one.
    async fn inference_credential(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, AuthError>;

    /// The active identity's usable accounts of `provider`, in the
    /// user's order; empty when this resolver does not tell them apart.
    async fn accounts(&self, _provider: ProviderKind) -> Vec<PlanAccount> {
        Vec::new()
    }

    /// Credentials for `account`, a [`PlanAccount::id`] of `provider`,
    /// refreshed when close to expiry.
    async fn account_credential(
        &self,
        provider: ProviderKind,
        _account: &str,
    ) -> Result<InferenceCredential, AuthError> {
        self.inference_credential(provider).await
    }

    /// The provider refused `bearer`, the access token a call of
    /// `account` was sent with, as revoked or invalid: refresh it before
    /// it is sent again. A newer token the resolver holds by then is
    /// not the one refused, and is kept.
    fn refused(&self, _account: &str, _bearer: &str) {}

    /// A count that moves whenever the credentials this resolver gives
    /// were replaced from outside (a cloud node sent new routes). The
    /// model layer then opens new connections: whatever sits between it
    /// and the provider may have tied the old ones to the old tokens.
    fn routes_generation(&self) -> u64 {
        0
    }

    /// Whether the bearers are placeholders a proxy swaps for the real
    /// token on the way to the provider (a cloud machine). A refused
    /// call is then worth one more try on a new connection: the proxy
    /// may hold a newer token than the one it sent.
    fn swapped_in_transit(&self) -> bool {
        false
    }
}
