//! The gateway's router, built from the environment: what the server
//! binary serves and what the Vercel function (`aura-gateway-vercel`)
//! serves, so both answer every route the same way.
//!
//! A required setting that is missing is an error naming it, never its
//! value; the caller logs it and stops.

use std::sync::Arc;

use anyhow::Context;
use axum::Router;
use tower_http::cors::{Any, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use aura_gateway_auth::{
    InternalToken, PublicRateLimiter, TokenValidator, TrustedProxies, ZauthConfig,
    AURA_API_ORIGIN_ENV, DEFAULT_AURA_API_ORIGIN, ZAUTH_AUDIENCE_ENV, ZAUTH_ISSUER_ENV,
    ZAUTH_URL_ENV,
};
use aura_gateway_proxy::rate_limit::RateLimiter;

use crate::router;
use crate::state::AppState;

/// zpay, the billing service, unless `ZPAY_URL` names another deployment.
const ZPAY_DEFAULT_URL: &str = "https://zpay.zero.tech";

/// The watermark used when `WATERMARK_PATH` is unset or unreadable. It is
/// compiled in: a Vercel function has no `assets/` folder beside it.
const DEFAULT_WATERMARK: &[u8] = include_bytes!("../../../assets/watermark.png");

/// The largest request body: 25 MB, for images. Vercel stops bodies over
/// 4.5 MB before the function runs.
const BODY_LIMIT_BYTES: usize = 25 * 1024 * 1024;

/// Requests served at once by one process (or one Vercel instance).
const CONCURRENCY_LIMIT: usize = 512;

/// The gateway's router with its state and layers, from the environment.
///
/// # Errors
/// A required setting that is missing (named, never its value), or a
/// `TRUSTED_PROXY_HOPS` that isn't a number.
pub async fn router_from_env() -> anyhow::Result<Router> {
    let state = state_from_env().await?;
    Ok(router::create_router()
        .with_state(state)
        .layer(cors_from_env())
        .layer(RequestBodyLimitLayer::new(BODY_LIMIT_BYTES))
        .layer(tower::limit::ConcurrencyLimitLayer::new(CONCURRENCY_LIMIT))
        .layer(TraceLayer::new_for_http()))
}

/// The port the server binary listens on: `PORT`, else 3000.
///
/// # Errors
/// A `PORT` that isn't a port number.
pub fn port_from_env() -> anyhow::Result<u16> {
    match optional("PORT") {
        Some(port) => port
            .parse()
            .with_context(|| format!("PORT must be a port number, not {port:?}")),
        None => Ok(3000),
    }
}

async fn state_from_env() -> anyhow::Result<AppState> {
    let trusted_proxies = TrustedProxies::from_env().map_err(anyhow::Error::msg)?;
    tracing::info!(
        trusted_proxy_hops = trusted_proxies.hops(),
        "Public-guest IP rate limiter ready"
    );
    let s3_config = aura_gateway_proxy::s3::S3Config::from_env().await;
    if s3_config.is_some() {
        tracing::info!("S3 configured for image generation");
    }
    Ok(AppState {
        validator: validator_from_env()?,
        internal_token: InternalToken(required("INTERNAL_SERVICE_TOKEN")?),
        public_rate_limiter: Arc::new(PublicRateLimiter::new()),
        trusted_proxies,
        http_client: reqwest::Client::new(),
        rate_limiter: Arc::new(RateLimiter::new(rate_limit_rpm(), 60)),
        anthropic_api_key: required("ANTHROPIC_API_KEY")?,
        openai_api_key: optional("OPENAI_API_KEY"),
        xai_api_key: optional("XAI_API_KEY"),
        moonshot_api_key: optional("MOONSHOT_API_KEY"),
        fireworks_api_key: optional("FIREWORKS_API_KEY"),
        deepseek_api_key: optional("DEEPSEEK_API_KEY"),
        google_api_key: optional("GOOGLE_API_KEY"),
        tripo_api_key: optional("TRIPO_API_KEY"),
        ark_api_key: optional("ARK_API_KEY"),
        zpay_url: zpay_url_from_env(),
        aura_network_url: optional("AURA_NETWORK_URL"),
        aura_network_token: optional("AURA_NETWORK_TOKEN"),
        aura_storage_url: optional("AURA_STORAGE_URL"),
        aura_storage_token: optional("AURA_STORAGE_TOKEN"),
        s3_config,
        watermark_bytes: Some(watermark_from_env()),
    })
}

/// zpay's origin: `ZPAY_URL`, else [`ZPAY_DEFAULT_URL`]. The gateway
/// calls it with each user's own token, so a left-over `ZPAY_API_KEY` is
/// ignored, with a warning so it gets deleted.
fn zpay_url_from_env() -> String {
    if optional("ZPAY_API_KEY").is_some() {
        tracing::warn!(
            "ZPAY_API_KEY is set but unused: zpay is called with each user's own token; delete it"
        );
    }
    optional("ZPAY_URL").unwrap_or_else(|| ZPAY_DEFAULT_URL.to_string())
}

/// Checks zauth access tokens, zID tokens (Auth0's keys, or the shared
/// HS256 secret) and aura-api's gateway tokens.
fn validator_from_env() -> anyhow::Result<TokenValidator> {
    let aura_api_origin =
        optional(AURA_API_ORIGIN_ENV).unwrap_or_else(|| DEFAULT_AURA_API_ORIGIN.to_string());
    tracing::info!(aura_api_origin = %aura_api_origin, "Taking aura-api gateway tokens");
    let zauth = zauth_from_env();
    tracing::info!(zauth_url = %zauth.url, zauth_issuer = %zauth.issuer, "Taking zauth access tokens");
    Ok(TokenValidator::new(
        required("AUTH0_DOMAIN")?,
        required("AUTH0_AUDIENCE")?,
        required("AUTH_COOKIE_SECRET")?,
    )
    .with_aura_api_origin(&aura_api_origin)
    .with_zauth(&zauth))
}

/// zauth's origin, issuer and audience: `ZAUTH_URL`, `ZAUTH_ISSUER` and
/// `ZAUTH_AUDIENCE`, each defaulting to zauth's production value.
fn zauth_from_env() -> ZauthConfig {
    let defaults = ZauthConfig::default();
    ZauthConfig {
        url: optional(ZAUTH_URL_ENV).unwrap_or(defaults.url),
        issuer: optional(ZAUTH_ISSUER_ENV).unwrap_or(defaults.issuer),
        audience: optional(ZAUTH_AUDIENCE_ENV).unwrap_or(defaults.audience),
    }
}

/// `CORS_ORIGINS`, comma-separated; unset allows any origin.
fn cors_from_env() -> CorsLayer {
    let cors = CorsLayer::new().allow_methods(Any).allow_headers(Any);
    match std::env::var("CORS_ORIGINS") {
        Ok(origins) => cors.allow_origin(
            origins
                .split(',')
                .filter_map(|origin| origin.trim().parse().ok())
                .collect::<Vec<_>>(),
        ),
        Err(_) => cors.allow_origin(Any),
    }
}

/// `RATE_LIMIT_RPM`, else 60 requests a minute per user.
fn rate_limit_rpm() -> u32 {
    optional("RATE_LIMIT_RPM")
        .and_then(|rpm| rpm.parse().ok())
        .unwrap_or(60)
}

/// The file at `WATERMARK_PATH`, else the compiled-in default.
fn watermark_from_env() -> Vec<u8> {
    optional("WATERMARK_PATH")
        .and_then(|path| match std::fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                tracing::warn!(%path, %error, "WATERMARK_PATH unreadable; using the built-in watermark");
                None
            }
        })
        .unwrap_or_else(|| DEFAULT_WATERMARK.to_vec())
}

fn required(name: &str) -> anyhow::Result<String> {
    optional(name).with_context(|| format!("{name} must be set"))
}

/// A setting's value, with an empty one counted as unset.
fn optional(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_watermark_is_a_png() {
        assert!(DEFAULT_WATERMARK.starts_with(b"\x89PNG"));
    }

    #[test]
    fn a_missing_setting_is_named_in_the_error() {
        let error = required("AURA_GATEWAY_TEST_SURELY_UNSET").unwrap_err();
        assert_eq!(
            error.to_string(),
            "AURA_GATEWAY_TEST_SURELY_UNSET must be set"
        );
    }
}
