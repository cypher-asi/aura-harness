//! Usage event handlers: the gateway's balance checks and debits.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::auth::ServiceAuth;
use crate::config::ServiceScope;
use crate::error::ApiError;
use crate::handlers::credits::apply_lazy_grants;
use crate::state::AppState;

mod auto_refill;
mod charge;
mod processing;
mod side_effects;
use auto_refill::maybe_trigger_auto_refill;
use charge::{parse_user_id, prepare_charge, process_single_usage, track_usage};
#[cfg(test)]
use processing::append_cost_observability_properties;
use processing::calculate_cost;
use side_effects::maybe_forward_to_lago;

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

/// Longest event ID accepted, in bytes.
const MAX_EVENT_ID_LEN: usize = 256;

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
    /// Pre-calculated cost in cents (optional, will be calculated if not
    /// provided). Either way it must be 0 to `MAX_USAGE_COST_CENTS`.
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
    auth.require(ServiceScope::Usage)?;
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

/// Report a single usage event: debit its cost from the user's balance.
///
/// The account is created with a zero balance if it doesn't exist. An event
/// ID seen before gives 409 `duplicate_event`; too few credits give 402; a
/// cost above `MAX_USAGE_COST_CENTS` gives 400.
pub async fn report_usage(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<UsageRequest>,
) -> Result<Json<UsageResponse>, ApiError> {
    auth.require(ServiceScope::Usage)?;
    tracing::debug!(service = %auth.service_name, event_id = %body.event_id, user_id = %body.user_id, "Processing usage event");
    let user_id = parse_user_id(&body.user_id)?;
    let account = state.store.get_or_create_account(&user_id).await?;
    let charge = prepare_charge(&state, &auth.service_name, &body, user_id)?;
    let balance = state.store.process_usage(&charge.event, &charge.tx).await?;
    let cost_cents = charge.event.cost_cents;
    tracing::info!(service = %auth.service_name, event_id = %body.event_id, user_id = %user_id, cost_cents = %cost_cents, new_balance = %balance, "Usage processed");

    track_usage(
        &state,
        &auth.service_name,
        &body,
        user_id,
        cost_cents,
        balance,
    );
    state.broadcast_balance(&user_id, balance);
    maybe_trigger_auto_refill(&state, &account, user_id, balance);
    maybe_forward_to_lago(
        &state,
        &body.event_id,
        user_id,
        body.agent_id.as_deref(),
        &body.metric,
    );

    Ok(Json(UsageResponse {
        success: true,
        balance_cents: balance,
        cost_cents,
        transaction_id: charge.tx.id.to_string(),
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

/// Report multiple usage events. Each is processed on its own: one that
/// fails is reported in `results` and the rest go on. Unlike the single
/// endpoint, an account must exist.
pub async fn report_usage_batch(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<BatchUsageRequest>,
) -> Result<Json<BatchUsageResponse>, ApiError> {
    auth.require(ServiceScope::Usage)?;
    let mut results = Vec::with_capacity(body.events.len());
    for event_req in body.events {
        let event_id = event_req.event_id.clone();
        let result = match process_single_usage(&state, &auth.service_name, &event_req).await {
            Ok(cost_cents) => BatchUsageResult {
                event_id,
                success: true,
                error: None,
                cost_cents: Some(cost_cents),
            },
            Err(e) => BatchUsageResult {
                event_id,
                success: false,
                error: Some(e.to_string()),
                cost_cents: None,
            },
        };
        results.push(result);
    }
    let processed = results.iter().filter(|r| r.success).count();
    let failed = results.len() - processed;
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
/// Creates the account if needed, and runs the lazy monthly and daily
/// grants first, so credits appear on first use of the day.
pub async fn check_balance(
    State(state): State<Arc<AppState>>,
    auth: ServiceAuth,
    Json(body): Json<CheckBalanceRequest>,
) -> Result<Json<CheckBalanceResponse>, ApiError> {
    auth.require(ServiceScope::Usage)?;
    let user_id = parse_user_id(&body.user_id)?;
    let account = state.store.get_or_create_account(&user_id).await?;
    let account = apply_lazy_grants(&state, account).await?;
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
