mod aura_api;
pub mod client_ip;
mod eddsa;
mod jwks;
pub mod public_rate_limit;
mod validate;
mod zauth;

pub mod extractors;

pub use aura_api::{AURA_API_ORIGIN_ENV, DEFAULT_AURA_API_ORIGIN, GATEWAY_AUDIENCE};
pub use client_ip::{TrustedProxies, TRUSTED_PROXY_HOPS_ENV};
pub use extractors::{
    AuthUser, AuthUserOrGuest, InternalAuth, InternalToken, UserToken, PUBLIC_GUEST_USER_ID,
};
pub use public_rate_limit::PublicRateLimiter;
pub use validate::TokenValidator;
pub use zauth::{
    ZauthConfig, DEFAULT_ZAUTH_AUDIENCE, DEFAULT_ZAUTH_ISSUER, DEFAULT_ZAUTH_URL,
    ZAUTH_AUDIENCE_ENV, ZAUTH_ISSUER_ENV, ZAUTH_URL_ENV,
};

#[cfg(test)]
mod test_support;
