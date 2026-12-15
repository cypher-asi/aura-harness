//! `POST /v1/sign-in` and `GET /v1/me`: the signed-in caller's tenant.

use crate::auth::{Caller, ZosUserId};
use crate::error::ApiError;
use crate::state::AppState;
use aura_db::Tenant;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use serde::Serialize;

/// Who the caller is in Aura's database.
#[derive(Debug, Serialize)]
struct Account {
    /// Their ZID identity id, the `sub` of their zauth token.
    zos_user_id: String,
    /// Their user row's id.
    user_id: String,
    /// Their personal org: the tenant their data is under.
    org_id: String,
}

impl Account {
    fn new(user: &ZosUserId, tenant: Tenant) -> Self {
        Self {
            zos_user_id: user.to_string(),
            user_id: tenant.user_id.to_string(),
            org_id: tenant.org_id.to_string(),
        }
    }
}

/// The caller's tenant, made with their personal org the first time
/// (docs/postgres-migration.md, D5). Safe to repeat.
pub(super) async fn sign_in(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<impl IntoResponse, ApiError> {
    let tenant = state.accounts.sign_in(&caller.user).await?;
    Ok(private(Account::new(&caller.user, tenant)))
}

/// The caller's tenant, or 404 if they have never signed in here.
pub(super) async fn me(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<impl IntoResponse, ApiError> {
    let tenant = state
        .accounts
        .find(&caller.user)
        .await?
        .ok_or(ApiError::NotFound("no account yet: POST /v1/sign-in first"))?;
    Ok(private(Account::new(&caller.user, tenant)))
}

/// A per-user answer, which no cache may keep.
fn private(account: Account) -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-store")], Json(account))
}
