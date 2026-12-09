use std::sync::Arc;

use aura_gateway_auth::{InternalToken, PublicRateLimiter, TokenValidator};
use aura_gateway_proxy::blob::BlobStore;
use aura_gateway_proxy::rate_limit::RateLimiter;

/// Shared application state.
#[derive(Clone)]
pub struct AppState {
    pub validator: TokenValidator,
    pub internal_token: InternalToken,
    pub public_rate_limiter: Arc<PublicRateLimiter>,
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
    pub z_billing_url: String,
    pub z_billing_api_key: String,
    pub aura_network_url: Option<String>,
    pub aura_network_token: Option<String>,
    pub aura_storage_url: Option<String>,
    pub aura_storage_token: Option<String>,

    // Image generation
    pub s3_config: Option<aura_gateway_proxy::s3::S3Config>,
    pub watermark_bytes: Option<Vec<u8>>,

    // Attachments on the private Vercel Blob store
    pub attachments: AttachmentsConfig,
}

/// Attachment storage: the gateway's private Vercel Blob store (`None`
/// without `BLOB_READ_WRITE_TOKEN`, and the attachment endpoints answer
/// 503) and a per-user limiter of its own, so attachments don't use up
/// the model-call quota.
#[derive(Clone)]
pub struct AttachmentsConfig {
    pub blob: Option<Arc<BlobStore>>,
    pub limiter: Arc<RateLimiter>,
}

impl AttachmentsConfig {
    /// Requests per user per window on the attachment endpoints.
    pub const RATE_LIMIT: u32 = 120;
    /// The limiter's window, in seconds.
    pub const RATE_WINDOW_SECS: u64 = 60;

    pub fn new(blob: Option<BlobStore>) -> Self {
        Self {
            blob: blob.map(Arc::new),
            limiter: Arc::new(RateLimiter::new(Self::RATE_LIMIT, Self::RATE_WINDOW_SECS)),
        }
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
