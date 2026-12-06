//! Account management handlers.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};

use z_billing_core::{Account, UserId};

use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::lago::{BillingConfiguration, CustomerInput};
use crate::state::{format_cents, AppState};

/// Account response.
#[derive(Debug, Serialize)]
pub struct AccountResponse {
    /// User ID.
    pub user_id: String,
    /// Current balance in cents.
    pub balance_cents: i64,
    /// Balance formatted as dollars.
    pub balance_formatted: String,
    /// Lifetime purchased in cents.
    pub lifetime_purchased_cents: i64,
    /// Lifetime granted in cents.
    pub lifetime_granted_cents: i64,
    /// Lifetime used in cents.
    pub lifetime_used_cents: i64,
    /// Current plan.
    pub plan: String,
    /// Whether auto-refill is enabled.
    pub auto_refill_enabled: bool,
    /// Created timestamp.
    pub created_at: String,
}

impl From<&Account> for AccountResponse {
    fn from(account: &Account) -> Self {
        Self {
            user_id: account.user_id.to_string(),
            balance_cents: account.balance_cents,
            balance_formatted: format_cents(account.balance_cents),
            lifetime_purchased_cents: account.lifetime_purchased_cents,
            lifetime_granted_cents: account.lifetime_granted_cents,
            lifetime_used_cents: account.lifetime_used_cents,
            plan: format!("{:?}", account.current_plan()).to_lowercase(),
            auto_refill_enabled: account.auto_refill.as_ref().is_some_and(|a| a.enabled),
            created_at: account.created_at.to_rfc3339(),
        }
    }
}

/// Create account request (optional fields for metadata).
#[derive(Debug, Deserialize)]
pub struct CreateAccountRequest {
    /// Optional email (may be synced from ZID later).
    pub email: Option<String>,
}

/// Create or register a new account, with a Stripe and a Lago customer
/// when those are configured (a failure there is logged, not fatal).
pub async fn create_account(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Json(body): Json<CreateAccountRequest>,
) -> Result<Json<AccountResponse>, ApiError> {
    if state.store.get_account(&auth.user_id).await?.is_some() {
        return Err(ApiError::Conflict("Account already exists".into()));
    }
    let mut account = Account::new(auth.user_id);
    let email = body.email.as_deref();
    account.stripe_customer_id = create_stripe_customer(&state, &auth.user_id, email).await;
    account.lago_customer_id = create_lago_customer(
        &state,
        &auth.user_id,
        email,
        account.stripe_customer_id.clone(),
    )
    .await;
    // Insert-only: a concurrent create (or first access) wins, and this
    // one reports the conflict instead of overwriting it.
    if !state.store.create_account(&account).await? {
        return Err(ApiError::Conflict("Account already exists".into()));
    }
    tracing::info!(user_id = %auth.user_id, "Account created");
    Ok(Json(AccountResponse::from(&account)))
}

/// The customer's display name: the email, else the user ID.
fn customer_name(user_id: &UserId, email: Option<&str>) -> String {
    email.map_or_else(|| format!("User {user_id}"), str::to_string)
}

async fn create_stripe_customer(
    state: &AppState,
    user_id: &UserId,
    email: Option<&str>,
) -> Option<String> {
    let stripe = state.stripe.as_ref()?;
    let name = customer_name(user_id, email);
    match stripe
        .create_customer(&user_id.to_string(), email, Some(&name))
        .await
    {
        Ok(customer) => {
            tracing::info!(user_id = %user_id, stripe_id = %customer.id, "Stripe customer created");
            Some(customer.id)
        }
        Err(e) => {
            tracing::warn!(user_id = %user_id, error = %e, "Failed to create Stripe customer - continuing without");
            None
        }
    }
}

async fn create_lago_customer(
    state: &AppState,
    user_id: &UserId,
    email: Option<&str>,
    stripe_customer_id: Option<String>,
) -> Option<String> {
    let lago = state.lago.as_ref()?;
    let customer_input = CustomerInput {
        external_id: user_id.to_string(),
        name: customer_name(user_id, email),
        email: email.map(str::to_string),
        billing_configuration: Some(BillingConfiguration {
            payment_provider: Some("stripe".to_string()),
            provider_customer_id: stripe_customer_id,
            sync_with_provider: Some(true),
        }),
        metadata: None,
    };
    match lago.create_customer(customer_input).await {
        Ok(customer) => {
            tracing::info!(user_id = %user_id, lago_id = %customer.lago_id, "Lago customer created");
            Some(customer.lago_id)
        }
        Err(e) => {
            tracing::warn!(user_id = %user_id, error = %e, "Failed to create Lago customer - continuing without");
            None
        }
    }
}

/// Get the current user's account, auto-creating with zero balance if it doesn't exist.
pub async fn get_account(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Result<Json<AccountResponse>, ApiError> {
    let account = state.store.get_or_create_account(&auth.user_id).await?;
    Ok(Json(AccountResponse::from(&account)))
}

/// Delete the current user's account. An account with transaction history
/// is kept for the audit trail: that gives 409 `conflict`.
pub async fn delete_account(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Result<Json<serde_json::Value>, ApiError> {
    state.store.delete_account(&auth.user_id).await?;
    tracing::info!(user_id = %auth.user_id, "Account deleted");
    Ok(Json(serde_json::json!({ "deleted": true })))
}
