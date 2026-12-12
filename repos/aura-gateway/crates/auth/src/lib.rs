mod aura_api;
pub mod client_ip;
mod jwks;
pub mod public_rate_limit;
mod validate;

pub mod extractors;

pub use aura_api::{AURA_API_ORIGIN_ENV, DEFAULT_AURA_API_ORIGIN, GATEWAY_AUDIENCE};
pub use client_ip::{TrustedProxies, TRUSTED_PROXY_HOPS_ENV};
pub use extractors::{
    AuthUser, AuthUserOrGuest, InternalAuth, InternalToken, PUBLIC_GUEST_USER_ID,
};
pub use public_rate_limit::PublicRateLimiter;
pub use validate::TokenValidator;

#[cfg(test)]
mod test_support;
