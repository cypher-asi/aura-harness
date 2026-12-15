//! `GET /v1/auth/me`: who the caller's zOS sign-in belongs to.
//!
//! aura-api (`repos/aura-api`) calls this with its caller's bearer token
//! to check a sign-in through the gateway, so it holds no JWT secrets and
//! does not re-implement token validation. The token is checked by
//! [`AuthUser`] like every other signed-in route: missing or invalid is
//! the gateway's usual `401 UNAUTHORIZED`. No upstream service is called.
//!
//! The answer is the user ID alone, never the claims or the token, and is
//! marked `cache-control: no-store` so no cache keeps one user's identity.

#[cfg(test)]
mod tests;

use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;

use aura_gateway_auth::AuthUser;

/// The body of `GET /v1/auth/me`.
#[derive(Debug, Serialize)]
pub struct Me {
    user_id: String,
}

/// `GET /v1/auth/me`: `{"user_id": ...}` for a valid bearer token.
pub async fn me(auth: AuthUser) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(Me {
            user_id: auth.user_id,
        }),
    )
}
