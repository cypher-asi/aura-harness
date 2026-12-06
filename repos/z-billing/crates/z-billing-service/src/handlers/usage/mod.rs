//! Usage event handlers.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};

use z_billing_core::{Account, AgentId, CreditTransaction, UsageEvent, UsageSource, UserId};
use z_billing_store::Store;

use crate::auth::ServiceAuth;
use crate::error::ApiError;
use crate::state::AppState;

mod processing;
mod side_effects;
use processing::{
    append_cost_observability_properties, calculate_cost, convert_metric, format_usage_description,
    maybe_forward_to_lago, maybe_trigger_auto_refill, process_single_usage, usage_zero_pro_user,
};
use side_effects::{forward_to_lago_with_retry, trigger_auto_refill};

/// Get an account by user ID, creating it with zero balance if it doesn't exist.
fn get_or_create_account(store: &dyn Store, user_id: &UserId) -> Result<Account, ApiError> {
    if let Some(account) = store.get_account(user_id)? {
        return Ok(account);
    }

    // Auto-create account with zero balance
    let account = Account::new(*user_id);
    store.put_account(&account)?;
    tracing::info!(user_id = %user_id, "Auto-created billing account");
    Ok(account)
}

// ============================================================================
// Constants
// ============================================================================

/// Maximum number of retry attempts for Lago forwarding.
const LAGO_MAX_RETRIES: u32 = 3;

/// Initial backoff duration for retries (doubles with each attempt).
const LAGO_INITIAL_BACKOFF_MS: u64 = 100;

/// Maximum backoff duration for retries.
const LAGO_MAX_BACKOFF_MS: u64 = 5000;

/// Number of API calls that consume 1 credit.
///
/// This defines the conversion rate for API call billing:
/// - 1000 API calls = 1 credit
/// - Minimum charge is always 1 credit
const API_CALLS_PER_CREDIT: u64 = 1000;

/// Usage event request from services.
#[derive(Debug, Deserialize)]
pub struct UsageRequest {
    /// Unique event ID for idempotency.
    pub event_id: String,
    /// User ID being charged.
    pub user_id: String,
    /// Agent ID that generated the usage (optional).
    pub agent_id: Option<String>,
    /// Usage metric details.
    pub metric: UsageMetricRequest,
    /// Pre-calculated cost in cents (optional, will be calculated if not provided).
    pub cost_cents: Option<i64>,
    /// Whether the user has a ZERO Pro entitlement. This is separate from
    /// z-billing subscription plans and controls LLM markup.
    #[serde(
        default,
        alias = "zeroProUser",
        alias = "is_zero_pro",
        alias = "isZeroPro"
    )]
    pub zero_pro_user: Option<bool>,
    /// Additional metadata.
    #[serde(default)]
    pub metadata: serde_json::Value,
}

/// Usage metric in request format.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UsageMetricRequest {
    /// LLM token usage.
    LlmTokens {
        /// Provider name.
        provider: String,
        /// Model name.
        model: String,
        /// Input tokens.
        input_tokens: u64,
        /// Output tokens.
        output_tokens: u64,
    },
    /// Compute usage.
    Compute {
        /// CPU hours.
        cpu_hours: f64,
        /// Memory GB-hours.
        memory_gb_hours: f64,
    },
    /// API calls.
    ApiCalls {
        /// Endpoint name.
        endpoint: String,
        /// Number of calls.
        count: u64,
    },
}

/// Usage response.
#[derive(Debug, Serialize)]
pub struct UsageResponse {
    /// Whether the usage was processed successfully.
    pub success: bool,
    /// New balance after deduction.
    pub balance_cents: i64,
    /// Cost deducted.
    pub cost_cents: i64,
    /// Transaction ID.
    pub transaction_id: String,
}

/// Usage quote request from services.
#[derive(Debug, Deserialize)]
pub struct UsageQuoteRequest {
    /// Usage metric details.
    pub metric: UsageMetricRequest,
    /// Whether the user has a ZERO Pro entitlement. This is separate from
    /// z-billing subscription plans and controls LLM markup.
    #[serde(
        default,
        alias = "zeroProUser",
        alias = "is_zero_pro",
        alias = "isZeroPro"
    )]
    pub zero_pro_user: Option<bool>,
}

/// Usage quote response.
#[derive(Debug, Serialize)]
pub struct UsageQuoteResponse {
    /// Calculated cost in cents/credits.
    pub cost_cents: i64,
    /// ISO-style currency marker for the integer cost.
    pub currency: &'static str,
}

/// Calculate the cost for a usage event without mutating account state.
pub async fn quote_usage(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<UsageQuoteRequest>,
) -> Result<Json<UsageQuoteResponse>, ApiError> {
    tracing::debug!(
        service = %auth.service_name,
        "Quoting usage event"
    );

    let cost_cents = calculate_cost(
        &state.config.pricing,
        body.zero_pro_user.unwrap_or(false),
        &body.metric,
    );

    Ok(Json(UsageQuoteResponse {
        cost_cents,
        currency: "USD_CENTS",
    }))
}

/// Report a single usage event.
#[allow(
    clippy::too_many_lines,
    reason = "one usage event's checks, charge and side effects, in order"
)]
pub async fn report_usage(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<UsageRequest>,
) -> Result<Json<UsageResponse>, ApiError> {
    tracing::debug!(
        service = %auth.service_name,
        event_id = %body.event_id,
        user_id = %body.user_id,
        "Processing usage event"
    );

    let user_id = body
        .user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))?;

    // Clone agent_id string before consuming it for parsing
    let agent_id_str = body.agent_id.clone();
    let agent_id = agent_id_str
        .as_ref()
        .map(|id| id.parse::<AgentId>())
        .transpose()
        .map_err(|_| ApiError::BadRequest("Invalid agent ID".into()))?;

    // Get or create account before processing usage so balance/account state exists.
    let account = get_or_create_account(state.store.as_ref(), &user_id)?;
    let zero_pro_user = usage_zero_pro_user(&body);

    // Calculate cost if not provided
    let cost_cents = body
        .cost_cents
        .unwrap_or_else(|| calculate_cost(&state.config.pricing, zero_pro_user, &body.metric));

    if cost_cents < 0 {
        return Err(ApiError::BadRequest(
            "cost_cents must not be negative".into(),
        ));
    }

    // Build usage event
    let (metric, quantity) = convert_metric(&body.metric);
    let event = UsageEvent {
        event_id: body.event_id.clone(),
        user_id,
        agent_id,
        source: UsageSource::Custom(auth.service_name.clone()),
        metric,
        quantity,
        cost_cents,
        timestamp: chrono::Utc::now(),
        metadata: body.metadata.clone(),
    };

    let new_balance = account.balance_cents - cost_cents;

    // Create transaction
    let description = format_usage_description(&body.metric, &auth.service_name);
    let tx = CreditTransaction::usage(
        user_id,
        cost_cents,
        new_balance,
        description,
        body.metadata.clone(),
    );

    // Process usage atomically
    let balance = state.store.process_usage(&event, &tx)?;

    tracing::info!(
        service = %auth.service_name,
        event_id = %body.event_id,
        user_id = %user_id,
        cost_cents = %cost_cents,
        new_balance = %balance,
        "Usage processed"
    );

    {
        let mut props = serde_json::json!({
            "cost_cents": cost_cents,
            "billed_cost_cents": cost_cents,
            "balance_after": balance,
            "service": auth.service_name.clone(),
        });
        if let UsageMetricRequest::LlmTokens {
            ref provider,
            ref model,
            input_tokens,
            output_tokens,
        } = body.metric
        {
            props["provider"] = serde_json::json!(provider);
            props["model"] = serde_json::json!(model);
            props["input_tokens"] = serde_json::json!(input_tokens);
            props["output_tokens"] = serde_json::json!(output_tokens);
        }
        append_cost_observability_properties(
            &mut props,
            &body.metadata,
            cost_cents,
            &auth.service_name,
        );
        crate::mixpanel::track(
            state.config.mixpanel_token.as_deref(),
            "tokens_consumed",
            &user_id.to_string(),
            props,
        );
    }

    // Broadcast balance update to WebSocket clients
    #[allow(clippy::cast_precision_loss)]
    let _ = state.balance_tx.send(
        serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance,
            "balanceFormatted": format!("${:.2}", balance as f64 / 100.0),
        })
        .to_string(),
    );

    // Check for auto-refill trigger (async, non-blocking)
    maybe_trigger_auto_refill(&state, &account, user_id, balance);

    // Forward to Lago for analytics (async, non-blocking, with retries)
    maybe_forward_to_lago(
        &state,
        &body.event_id,
        user_id,
        agent_id_str.as_deref(),
        &body.metric,
    );

    Ok(Json(UsageResponse {
        success: true,
        balance_cents: balance,
        cost_cents,
        transaction_id: tx.id.to_string(),
    }))
}

/// Batch usage request.
#[derive(Debug, Deserialize)]
pub struct BatchUsageRequest {
    /// List of usage events.
    pub events: Vec<UsageRequest>,
}

/// Batch usage response.
#[derive(Debug, Serialize)]
pub struct BatchUsageResponse {
    /// Results for each event.
    pub results: Vec<BatchUsageResult>,
    /// Total events processed.
    pub processed: usize,
    /// Total events failed.
    pub failed: usize,
}

/// Result for a single event in batch.
#[derive(Debug, Serialize)]
pub struct BatchUsageResult {
    /// Event ID.
    pub event_id: String,
    /// Whether successful.
    pub success: bool,
    /// Error message if failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Cost deducted (if successful).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_cents: Option<i64>,
}

/// Report multiple usage events.
pub async fn report_usage_batch(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<BatchUsageRequest>,
) -> Result<Json<BatchUsageResponse>, ApiError> {
    let mut results = Vec::with_capacity(body.events.len());
    let mut processed = 0;
    let mut failed = 0;

    for event_req in body.events {
        let event_id = event_req.event_id.clone();

        // Process each event
        match process_single_usage(&state, &auth.service_name, event_req).await {
            Ok(cost_cents) => {
                results.push(BatchUsageResult {
                    event_id,
                    success: true,
                    error: None,
                    cost_cents: Some(cost_cents),
                });
                processed += 1;
            }
            Err(e) => {
                results.push(BatchUsageResult {
                    event_id,
                    success: false,
                    error: Some(e.to_string()),
                    cost_cents: None,
                });
                failed += 1;
            }
        }
    }

    Ok(Json(BatchUsageResponse {
        results,
        processed,
        failed,
    }))
}

/// Check balance request.
#[derive(Debug, Deserialize)]
pub struct CheckBalanceRequest {
    /// User ID to check.
    pub user_id: String,
    /// Required amount in cents.
    pub required_cents: i64,
    /// Whether the user has a ZERO Pro entitlement for model-aware reserve calculation.
    #[serde(
        default,
        alias = "zeroProUser",
        alias = "is_zero_pro",
        alias = "isZeroPro"
    )]
    pub zero_pro_user: Option<bool>,
    /// Optional provider name for model-aware reserve calculation.
    pub provider: Option<String>,
    /// Optional model name for model-aware reserve calculation.
    pub model: Option<String>,
}

/// Check balance response.
#[derive(Debug, Serialize)]
pub struct CheckBalanceResponse {
    /// Whether the user has sufficient balance.
    pub sufficient: bool,
    /// Current balance.
    pub balance_cents: i64,
    /// Required amount.
    pub required_cents: i64,
}

fn effective_required_cents(
    pricing: &z_billing_core::PricingConfig,
    zero_pro_user: bool,
    request: &CheckBalanceRequest,
) -> i64 {
    match (request.provider.as_deref(), request.model.as_deref()) {
        (Some(provider), Some(model)) if request.required_cents <= 0 => {
            pricing.minimum_llm_reserve_cents_for_zero_pro_user(provider, model, zero_pro_user)
        }
        _ => request.required_cents,
    }
}

/// Check if a user has sufficient balance.
///
/// Also triggers a lazy daily credit grant if the user hasn't received
/// one today — credits appear on first use of the day.
pub async fn check_balance(
    State(state): State<Arc<AppState>>,
    _auth: ServiceAuth,
    Json(body): Json<CheckBalanceRequest>,
) -> Result<Json<CheckBalanceResponse>, ApiError> {
    let user_id = body
        .user_id
        .parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))?;

    let mut account = get_or_create_account(state.store.as_ref(), &user_id)?;

    // Lazy monthly allowance: if not granted in the last 30 days, issue monthly credits
    if let Some(new_balance) =
        super::credits::try_monthly_allowance(state.store.as_ref(), &state.balance_tx, &account)?
    {
        account.balance_cents = new_balance;
        if let Some(refreshed) = state.store.get_account(&user_id)? {
            account = refreshed;
        }
    }

    // Lazy daily grant: if not yet granted today, issue daily credits
    if let Some(new_balance) =
        super::credits::try_daily_grant(state.store.as_ref(), &state.balance_tx, &account)?
    {
        account.balance_cents = new_balance;
    }

    let required_cents = effective_required_cents(
        &state.config.pricing,
        body.zero_pro_user.unwrap_or(false),
        &body,
    );

    Ok(Json(CheckBalanceResponse {
        sufficient: account.balance_cents >= required_cents,
        balance_cents: account.balance_cents,
        required_cents,
    }))
}

#[cfg(test)]
mod tests;
