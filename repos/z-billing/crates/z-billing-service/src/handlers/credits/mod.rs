//! Credit balance, transaction history and admin credits.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use z_billing_core::CreditTransaction;

use crate::auth::{AdminAuth, AuthUser};
use crate::error::ApiError;
use crate::state::{format_cents, AppState};

mod grants;
mod payments;
mod referral;
pub use grants::{
    apply_lazy_grants, daily_grant, signup_grant, try_daily_grant, try_monthly_allowance,
    DailyGrantRequest, SignupGrantRequest,
};
pub use payments::{
    configure_auto_refill, list_payments, purchase_credits, AutoRefillRequest, ListPaymentsQuery,
    ListPaymentsResponse, PurchaseCreditsRequest, PurchaseCreditsResponse,
};
pub use referral::{
    grant_referral, referral_grant, referral_grant_amount, referral_inviter_cap, ReferralBalances,
    ReferralGrantRequest,
};

/// Longest page of transactions a request may ask for.
const MAX_TRANSACTIONS_PAGE: usize = 100;

/// Balance response.
#[derive(Debug, Serialize)]
pub struct BalanceResponse {
    /// Balance in cents (Z Credits).
    pub balance_cents: i64,
    /// Balance formatted as dollars.
    pub balance_formatted: String,
    /// Current plan.
    pub plan: String,
}

/// Get the current credit balance, after the lazy monthly and daily grants.
pub async fn get_balance(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Result<Json<BalanceResponse>, ApiError> {
    let account = state
        .store
        .get_account(&auth.user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    let account = apply_lazy_grants(&state, account).await?;
    Ok(Json(BalanceResponse {
        balance_cents: account.balance_cents,
        balance_formatted: format_cents(account.balance_cents),
        plan: format!("{:?}", account.current_plan()).to_lowercase(),
    }))
}

/// Transaction list query parameters.
#[derive(Debug, Deserialize)]
pub struct ListTransactionsQuery {
    /// Maximum number of transactions to return (default: 50, max: 100).
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Offset for pagination (default: 0).
    #[serde(default)]
    pub offset: usize,
}

fn default_limit() -> usize {
    50
}

/// Transaction response.
#[derive(Debug, Serialize)]
pub struct TransactionResponse {
    /// Transaction ID.
    pub id: String,
    /// Amount in cents (positive = credit, negative = debit).
    pub amount_cents: i64,
    /// Transaction type: the Rust variant name in lower case, without
    /// separators (`signupgrant`, `dailygrant`, `monthlyallowance`, ...),
    /// as this API has always sent it.
    pub transaction_type: String,
    /// Balance after this transaction.
    pub balance_after_cents: i64,
    /// Description.
    pub description: String,
    /// Timestamp.
    pub created_at: String,
}

impl From<&CreditTransaction> for TransactionResponse {
    fn from(tx: &CreditTransaction) -> Self {
        Self {
            id: tx.id.to_string(),
            amount_cents: tx.amount_cents,
            transaction_type: format!("{:?}", tx.transaction_type).to_lowercase(),
            balance_after_cents: tx.balance_after_cents,
            description: tx.description.clone(),
            created_at: tx.created_at.to_rfc3339(),
        }
    }
}

/// List transactions response.
#[derive(Debug, Serialize)]
pub struct ListTransactionsResponse {
    /// Transactions (newest first).
    pub transactions: Vec<TransactionResponse>,
    /// Whether there are more transactions.
    pub has_more: bool,
}

/// List transaction history.
pub async fn list_transactions(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Query(query): Query<ListTransactionsQuery>,
) -> Result<Json<ListTransactionsResponse>, ApiError> {
    state
        .store
        .get_account(&auth.user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;

    // Fetch one more than requested to determine has_more
    let limit = query.limit.min(MAX_TRANSACTIONS_PAGE);
    let transactions = state
        .store
        .list_transactions_by_user(&auth.user_id, limit + 1, query.offset)
        .await?;
    let has_more = transactions.len() > limit;
    let transactions = transactions
        .iter()
        .take(limit)
        .map(TransactionResponse::from)
        .collect();
    Ok(Json(ListTransactionsResponse {
        transactions,
        has_more,
    }))
}

/// Admin add credits request (for testing/bonus).
#[derive(Debug, Deserialize)]
pub struct AdminAddCreditsRequest {
    /// User ID to add credits to.
    pub user_id: String,
    /// Amount in cents.
    pub amount_cents: i64,
    /// Reason for the credit.
    pub reason: String,
}

/// Admin endpoint to add credits (bonus/promo).
///
/// Requires `X-Admin-Key` header for authentication.
pub async fn admin_add_credits(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(body): Json<AdminAddCreditsRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let user_id = grants::parse_user_id(&body.user_id, "user ID")?;
    if body.amount_cents <= 0 {
        return Err(ApiError::BadRequest("amount_cents must be positive".into()));
    }
    state
        .store
        .get_account(&user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;

    let tx = CreditTransaction::bonus(user_id, body.amount_cents, 0, body.reason.clone());
    let balance = state.store.add_credits(&tx).await?;
    state.broadcast_balance(&user_id, balance);
    tracing::info!(
        admin_id = %admin.admin_id,
        user_id = %user_id,
        amount_cents = %body.amount_cents,
        reason = %body.reason,
        new_balance = %balance,
        "Admin added credits"
    );
    Ok(Json(serde_json::json!({
        "balance_cents": balance,
        "transaction_id": tx.id.to_string()
    })))
}

#[cfg(test)]
mod tests;
