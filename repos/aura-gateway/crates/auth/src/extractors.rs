use std::net::{IpAddr, SocketAddr};

use async_trait::async_trait;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

use aura_gateway_core::AppError;

use crate::client_ip::TrustedProxies;
use crate::public_rate_limit::PublicRateLimiter;
use crate::validate::{TokenClaims, TokenValidator};

/// The bearer token a request was signed in with, kept so the gateway
/// can act for the user with the user's own credential (zpay bills with
/// it). Never printed: `Debug` shows only whether there is one.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct UserToken(String);

impl UserToken {
    /// `token`, as the caller sent it after `Bearer `.
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The token itself, to put in an `Authorization` header.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether there is no token (a public guest).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for UserToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let shown = if self.is_empty() { "none" } else { "redacted" };
        f.debug_tuple("UserToken").field(&shown).finish()
    }
}

/// Authenticated user extracted from JWT in Authorization header.
/// Returns 401 if no valid token is present. Used by all endpoints
/// that require a real authenticated user (upload, billing, etc.).
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub user_id: String,
    pub claims: TokenClaims,
    /// The token the request carried, which zpay bills with.
    pub token: UserToken,
}

/// The synthetic user ID assigned to unauthenticated public requests.
pub const PUBLIC_GUEST_USER_ID: &str = "public-guest";

#[async_trait]
impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync + AsRef<TokenValidator>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| AppError::Unauthorized("Missing authorization header".into()))?;

        let validator = state.as_ref();
        let claims = validator
            .validate(token)
            .await
            .map_err(AppError::Unauthorized)?;

        let user_id = claims
            .user_id()
            .ok_or_else(|| AppError::Unauthorized("Token missing user ID".into()))?
            .to_string();

        Ok(AuthUser {
            user_id,
            claims,
            token: UserToken::new(token),
        })
    }
}

/// Authenticated user OR unauthenticated public guest.
///
/// When a valid JWT is present, behaves identically to [`AuthUser`].
/// When no Authorization header is present, returns a public-guest
/// identity subject to IP-based rate limiting.
///
/// **Only use this extractor on endpoints that are intentionally
/// public.** All other endpoints should use [`AuthUser`] which
/// rejects unauthenticated requests with 401.
#[derive(Debug, Clone)]
pub struct AuthUserOrGuest {
    pub user_id: String,
    pub claims: TokenClaims,
    /// The token the request carried; empty for a public guest.
    pub token: UserToken,
}

impl AuthUserOrGuest {
    pub fn is_public_guest(&self) -> bool {
        self.user_id == PUBLIC_GUEST_USER_ID
    }

    /// Convert to `AuthUser` for passing to internal functions that
    /// expect the stricter type. Both types have identical fields.
    pub fn into_auth_user(self) -> AuthUser {
        AuthUser {
            user_id: self.user_id,
            claims: self.claims,
            token: self.token,
        }
    }
}

#[async_trait]
impl<S> FromRequestParts<S> for AuthUserOrGuest
where
    S: Send + Sync + AsRef<TokenValidator> + AsRef<PublicRateLimiter> + AsRef<TrustedProxies>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));

        // No Authorization header → public-guest path with IP rate limiting.
        let Some(token) = token else {
            let ip = extract_client_ip(parts, state).await?;
            let public_limiter: &PublicRateLimiter = state.as_ref();
            if let Err(retry_after) = public_limiter.check(&ip.to_string()) {
                return Err(AppError::RateLimited {
                    retry_after,
                    message: "Public rate limit exceeded".into(),
                });
            }
            return Ok(AuthUserOrGuest {
                user_id: PUBLIC_GUEST_USER_ID.to_string(),
                claims: TokenClaims {
                    id: Some(PUBLIC_GUEST_USER_ID.to_string()),
                    sub: None,
                },
                token: UserToken::default(),
            });
        };

        let validator: &TokenValidator = state.as_ref();
        let claims = validator
            .validate(token)
            .await
            .map_err(AppError::Unauthorized)?;

        let user_id = claims
            .user_id()
            .ok_or_else(|| AppError::Unauthorized("Token missing user ID".into()))?
            .to_string();

        Ok(AuthUserOrGuest {
            user_id,
            claims,
            token: UserToken::new(token),
        })
    }
}

/// The client IP: the socket peer, or the `X-Forwarded-For` entry the
/// trusted proxies point at. Refuses the request when the server was
/// not started with connect info, rather than lumping every guest
/// together.
async fn extract_client_ip<S>(parts: &mut Parts, state: &S) -> Result<IpAddr, AppError>
where
    S: Send + Sync + AsRef<TrustedProxies>,
{
    let ConnectInfo(peer) = ConnectInfo::<SocketAddr>::from_request_parts(parts, state)
        .await
        .map_err(|_| AppError::Internal("Client address unavailable".into()))?;
    let trusted: &TrustedProxies = state.as_ref();
    Ok(trusted.client_ip(&parts.headers, peer))
}

/// Internal service auth extracted from X-Internal-Token header.
#[derive(Debug, Clone)]
pub struct InternalAuth;

/// Wrapper for the internal service token, stored in AppState.
#[derive(Clone)]
pub struct InternalToken(pub String);

#[async_trait]
impl<S> FromRequestParts<S> for InternalAuth
where
    S: Send + Sync + AsRef<InternalToken>,
{
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get("x-internal-token")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::Unauthorized("Missing internal token".into()))?;

        let expected = state.as_ref();
        if token != expected.0 {
            return Err(AppError::Unauthorized("Invalid internal token".into()));
        }

        Ok(InternalAuth)
    }
}

#[cfg(test)]
mod tests {
    use super::UserToken;

    #[test]
    fn a_user_token_is_never_printed() {
        let token = UserToken::new("eyJ.secret.sig");
        let shown = format!("{token:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert_eq!(shown, "UserToken(\"redacted\")");
        assert_eq!(format!("{:?}", UserToken::default()), "UserToken(\"none\")");
    }
}
