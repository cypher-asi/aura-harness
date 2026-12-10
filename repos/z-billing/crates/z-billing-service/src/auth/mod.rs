//! Authentication extractors.
//!
//! - [`AuthUser`]: an end user, from a ZID/zOS JWT (`Authorization: Bearer`).
//! - [`ServiceAuth`]: another service, from `X-API-Key` (one of
//!   `SERVICE_API_KEYS`, or the shared `SERVICE_API_KEY`).
//! - [`AdminAuth`]: an operator, from `X-Admin-Key` (`ADMIN_API_KEY`).
//!
//! There is no test bypass: tests sign real HS256 tokens with their own
//! `AUTH_COOKIE_SECRET` and [`SELF_SIGNED_KID`], through the same path as
//! production.

use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use z_billing_core::UserId;

use crate::config::{ServiceScope, ServiceScopes};
use crate::crypto::constant_time_eq;
use crate::error::ApiError;
use crate::state::AppState;

mod jwks;
mod jwt;

pub use jwt::{validate_jwt, JwtClaims, SELF_SIGNED_KID};

/// An authenticated user extracted from a ZID JWT token.
#[derive(Debug, Clone)]
pub struct AuthUser {
    /// The user ID.
    pub user_id: UserId,
    /// The raw subject claim from the JWT.
    pub subject: String,
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let token = header(parts, "authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let claims = validate_jwt(token, state).await?;
        let subject = claims.user_id().ok_or(ApiError::Unauthorized)?;
        let user_id = subject
            .parse::<UserId>()
            .map_err(|_| ApiError::Unauthorized)?;
        Ok(Self {
            user_id,
            subject: subject.to_string(),
        })
    }
}

/// Service authentication via API key.
///
/// Used for service-to-service requests (aura-gateway, aura-network).
#[derive(Debug, Clone)]
pub struct ServiceAuth {
    /// The key's service; with the shared key, `X-Service-Name` or
    /// `unknown`.
    pub service_name: String,
    /// The routes the key may call; handlers check with [`Self::require`].
    pub scopes: ServiceScopes,
}

impl ServiceAuth {
    /// 403 unless the key holds `scope`.
    pub fn require(&self, scope: ServiceScope) -> Result<(), ApiError> {
        if self.scopes.allows(scope) {
            return Ok(());
        }
        tracing::warn!(service = %self.service_name, scope = ?scope, "Service key used outside its scopes");
        Err(ApiError::Forbidden)
    }
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for ServiceAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let given = header(parts, "x-api-key").ok_or(ApiError::Unauthorized)?;
        let claimed = header(parts, "x-service-name");
        if let Some(key) = state.config.service_keys.find(given) {
            if claimed.is_some_and(|name| name != key.service) {
                tracing::warn!(service = %key.service, claimed = ?claimed, "X-Service-Name differs from the key's service; using the key's");
            }
            return Ok(Self {
                service_name: key.service.clone(),
                scopes: key.scopes,
            });
        }
        check_key(parts, "x-api-key", state.config.service_api_key.as_deref())?;
        Ok(Self {
            service_name: claimed.unwrap_or("unknown").to_string(),
            scopes: ServiceScopes::ALL,
        })
    }
}

/// Admin authentication via the admin API key.
///
/// Used for admin-only endpoints like adding credits manually.
#[derive(Debug, Clone)]
pub struct AdminAuth {
    /// Admin identifier from `X-Admin-Id` (for audit logging), or `admin`.
    pub admin_id: String,
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for AdminAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        check_key(parts, "x-admin-key", state.config.admin_api_key.as_deref())?;
        let admin_id = header(parts, "x-admin-id").unwrap_or("admin").to_string();
        tracing::info!(admin_id = %admin_id, "Admin authenticated");
        Ok(Self { admin_id })
    }
}

/// A header's value, when present and ASCII.
fn header<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    parts.headers.get(name).and_then(|v| v.to_str().ok())
}

/// Check the key in header `name` against `expected`, in constant time.
/// Without a configured key nobody gets in.
fn check_key(parts: &Parts, name: &str, expected: Option<&str>) -> Result<(), ApiError> {
    let given = header(parts, name).ok_or(ApiError::Unauthorized)?;
    let expected = expected
        .filter(|key| !key.is_empty())
        .ok_or(ApiError::Unauthorized)?;
    if constant_time_eq(given, expected) {
        Ok(())
    } else {
        Err(ApiError::Unauthorized)
    }
}
