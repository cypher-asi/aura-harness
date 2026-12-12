//! The gateway's router, built from its settings: what the server binary
//! serves and what the Vercel function (`aura-gateway-vercel`) serves, so
//! both answer every route the same way.
//!
//! No setting is required. Sign-in is zauth (zID) and aura-api tokens,
//! checked against their published keys, so the gateway holds no auth
//! secret; zpay is called with each user's own token. A provider whose
//! key isn't set answers "not configured" for its models; the rest of
//! the gateway runs. The only startup error is a malformed value (a
//! `TRUSTED_PROXY_HOPS` that isn't a number), named, never its value.

mod settings;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use axum::Router;
use tower_http::cors::{Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use aura_gateway_auth::{
    PublicRateLimiter, TokenValidator, TrustedProxies, ZauthConfig, AURA_API_ORIGIN_ENV,
    DEFAULT_AURA_API_ORIGIN, TRUSTED_PROXY_HOPS_ENV, ZAUTH_AUDIENCE_ENV, ZAUTH_ISSUER_ENV,
    ZAUTH_URL_ENV,
};
use aura_gateway_proxy::rate_limit::RateLimiter;

pub use settings::Settings;

use crate::router;
use crate::state::AppState;

/// zpay, the billing service, unless `ZPAY_URL` names another deployment.
const ZPAY_DEFAULT_URL: &str = "https://zpay.zero.tech";

/// The watermark used when `WATERMARK_PATH` is unset or unreadable. It is
/// compiled in: a Vercel function has no `assets/` folder beside it.
const DEFAULT_WATERMARK: &[u8] = include_bytes!("../../../../assets/watermark.png");

/// The largest request body: 25 MB, for images. Vercel stops bodies over
/// 4.5 MB before the function runs.
const BODY_LIMIT_BYTES: usize = 25 * 1024 * 1024;

/// Requests served at once by one process (or one Vercel instance).
const CONCURRENCY_LIMIT: usize = 512;

/// The gateway's router with its state and layers, from the process
/// environment.
///
/// # Errors
/// A malformed setting (a `TRUSTED_PROXY_HOPS` that isn't a number).
pub async fn router_from_env() -> anyhow::Result<Router> {
    router_from(&Settings::from_process_env()).await
}

/// The gateway's router with its state and layers, from `settings`.
///
/// # Errors
/// A malformed setting (a `TRUSTED_PROXY_HOPS` that isn't a number).
pub async fn router_from(settings: &Settings) -> anyhow::Result<Router> {
    let state = state_from(settings).await?;
    Ok(router::create_router()
        .with_state(state)
        .layer(cors_from(settings))
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT_BYTES))
        .layer(tower::limit::ConcurrencyLimitLayer::new(CONCURRENCY_LIMIT))
        .layer(TraceLayer::new_for_http()))
}

/// The port the server binary listens on: `PORT`, else 3000.
///
/// # Errors
/// A `PORT` that isn't a port number.
pub fn port_from_env() -> anyhow::Result<u16> {
    match Settings::from_process_env().get("PORT") {
        Some(port) => port
            .parse()
            .map_err(|_| anyhow::anyhow!("PORT must be a port number, not {port:?}")),
        None => Ok(3000),
    }
}

async fn state_from(settings: &Settings) -> anyhow::Result<AppState> {
    let trusted_proxies =
        TrustedProxies::from_value(settings.get(TRUSTED_PROXY_HOPS_ENV).as_deref())
            .map_err(anyhow::Error::msg)?;
    tracing::info!(
        trusted_proxy_hops = trusted_proxies.hops(),
        "Public-guest IP rate limiter ready"
    );
    let s3_config = aura_gateway_proxy::s3::S3Config::from_lookup(|name| settings.get(name)).await;
    if s3_config.is_some() {
        tracing::info!("S3 configured for image generation");
    }
    let provider = |name: &str| provider_key(settings, name);
    Ok(AppState {
        validator: validator_from(settings),
        public_rate_limiter: Arc::new(PublicRateLimiter::new()),
        trusted_proxies,
        http_client: reqwest::Client::new(),
        rate_limiter: Arc::new(RateLimiter::new(rate_limit_rpm(settings), 60)),
        anthropic_api_key: provider("ANTHROPIC_API_KEY"),
        openai_api_key: provider("OPENAI_API_KEY"),
        xai_api_key: provider("XAI_API_KEY"),
        moonshot_api_key: provider("MOONSHOT_API_KEY"),
        fireworks_api_key: provider("FIREWORKS_API_KEY"),
        deepseek_api_key: provider("DEEPSEEK_API_KEY"),
        google_api_key: provider("GOOGLE_API_KEY"),
        tripo_api_key: provider("TRIPO_API_KEY"),
        ark_api_key: provider("ARK_API_KEY"),
        zpay_url: zpay_url_from(settings),
        aura_network_url: settings.get("AURA_NETWORK_URL"),
        aura_network_token: settings.get("AURA_NETWORK_TOKEN"),
        aura_storage_url: settings.get("AURA_STORAGE_URL"),
        aura_storage_token: settings.get("AURA_STORAGE_TOKEN"),
        s3_config,
        watermark_bytes: Some(watermark_from(settings)),
    })
}

/// The provider key `name`, logging (by name only) when it is unset, so
/// a deployment's log says which providers answer "not configured".
fn provider_key(settings: &Settings, name: &str) -> Option<String> {
    let key = settings.get(name);
    if key.is_none() {
        tracing::info!(
            setting = name,
            "Provider key not set; its models answer not configured"
        );
    }
    key
}

/// zpay's origin: `ZPAY_URL`, else [`ZPAY_DEFAULT_URL`]. The gateway
/// calls it with each user's own token, so a left-over `ZPAY_API_KEY` is
/// ignored, with a warning so it gets deleted.
fn zpay_url_from(settings: &Settings) -> String {
    if settings.get("ZPAY_API_KEY").is_some() {
        tracing::warn!(
            "ZPAY_API_KEY is set but unused: zpay is called with each user's own token; delete it"
        );
    }
    settings
        .get("ZPAY_URL")
        .unwrap_or_else(|| ZPAY_DEFAULT_URL.to_string())
}

/// Checks zauth access tokens and aura-api's gateway tokens, each
/// against its issuer's published keys: no secret is needed.
fn validator_from(settings: &Settings) -> TokenValidator {
    let aura_api_origin = settings
        .get(AURA_API_ORIGIN_ENV)
        .unwrap_or_else(|| DEFAULT_AURA_API_ORIGIN.to_string());
    tracing::info!(aura_api_origin = %aura_api_origin, "Taking aura-api gateway tokens");
    let zauth = zauth_from(settings);
    tracing::info!(zauth_url = %zauth.url, zauth_issuer = %zauth.issuer, "Taking zauth access tokens");
    TokenValidator::new()
        .with_aura_api_origin(&aura_api_origin)
        .with_zauth(&zauth)
}

/// zauth's origin, issuer and audience: `ZAUTH_URL`, `ZAUTH_ISSUER` and
/// `ZAUTH_AUDIENCE`, each defaulting to zauth's production value.
fn zauth_from(settings: &Settings) -> ZauthConfig {
    let defaults = ZauthConfig::default();
    ZauthConfig {
        url: settings.get(ZAUTH_URL_ENV).unwrap_or(defaults.url),
        issuer: settings.get(ZAUTH_ISSUER_ENV).unwrap_or(defaults.issuer),
        audience: settings
            .get(ZAUTH_AUDIENCE_ENV)
            .unwrap_or(defaults.audience),
    }
}

/// `CORS_ORIGINS`, comma-separated; unset allows any origin.
fn cors_from(settings: &Settings) -> CorsLayer {
    let cors = CorsLayer::new().allow_methods(Any).allow_headers(Any);
    match settings.get("CORS_ORIGINS") {
        Some(origins) => cors.allow_origin(
            origins
                .split(',')
                .filter_map(|origin| origin.trim().parse().ok())
                .collect::<Vec<_>>(),
        ),
        None => cors.allow_origin(Any),
    }
}

/// `RATE_LIMIT_RPM`, else 60 requests a minute per user.
fn rate_limit_rpm(settings: &Settings) -> u32 {
    settings
        .get("RATE_LIMIT_RPM")
        .and_then(|rpm| rpm.parse().ok())
        .unwrap_or(60)
}

/// The file at `WATERMARK_PATH`, else the compiled-in default.
fn watermark_from(settings: &Settings) -> Vec<u8> {
    settings
        .get("WATERMARK_PATH")
        .and_then(|path| match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                tracing::warn!(%path, %error, "WATERMARK_PATH unreadable; using the built-in watermark");
                None
            }
        })
        .unwrap_or_else(|| DEFAULT_WATERMARK.to_vec())
}
