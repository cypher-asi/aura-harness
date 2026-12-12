use std::sync::Arc;

use aura_gateway_auth::{
    InternalToken, PublicRateLimiter, TokenValidator, TrustedProxies, UserToken,
};
use aura_gateway_proxy::billing::Zpay;
use aura_gateway_proxy::rate_limit::RateLimiter;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub validator: TokenValidator,
    pub internal_token: InternalToken,
    pub public_rate_limiter: Arc<PublicRateLimiter>,
    pub trusted_proxies: TrustedProxies,
    pub http_client: reqwest::Client,
    pub rate_limiter: Arc<RateLimiter>,

    // Provider API keys
    pub anthropic_api_key: String,
    pub openai_api_key: Option<String>,
    pub xai_api_key: Option<String>,
    pub moonshot_api_key: Option<String>,
    pub fireworks_api_key: Option<String>,
    pub deepseek_api_key: Option<String>,
    pub google_api_key: Option<String>,
    pub tripo_api_key: Option<String>,
    pub ark_api_key: Option<String>,

    // Service URLs
    /// zpay, which the gateway calls with each user's own token: it holds
    /// no zpay key.
    pub zpay_url: String,
    pub aura_network_url: Option<String>,
    pub aura_network_token: Option<String>,
    pub aura_storage_url: Option<String>,
    pub aura_storage_token: Option<String>,

    // Image generation
    pub s3_config: Option<aura_gateway_proxy::s3::S3Config>,
    pub watermark_bytes: Option<Vec<u8>>,
}

impl AppState {
    /// zpay as the user signed in with `token` reaches it.
    pub fn zpay_for(&self, token: &UserToken) -> Zpay {
        Zpay::new(self.http_client.clone(), &self.zpay_url, token.as_str())
    }
}

impl AsRef<TokenValidator> for AppState {
    fn as_ref(&self) -> &TokenValidator {
        &self.validator
    }
}

impl AsRef<InternalToken> for AppState {
    fn as_ref(&self) -> &InternalToken {
        &self.internal_token
    }
}

impl AsRef<PublicRateLimiter> for AppState {
    fn as_ref(&self) -> &PublicRateLimiter {
        &self.public_rate_limiter
    }
}

impl AsRef<TrustedProxies> for AppState {
    fn as_ref(&self) -> &TrustedProxies {
        &self.trusted_proxies
    }
}
