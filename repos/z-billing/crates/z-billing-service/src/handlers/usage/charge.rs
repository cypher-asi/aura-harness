//! Turning a usage request into a charge: validation, cost, the usage
//! event and its ledger row, and the analytics event after it.

use z_billing_core::{AgentId, CreditTransaction, UsageEvent, UsageSource, UserId};

use super::processing::{
    append_cost_observability_properties, calculate_cost, convert_metric, format_usage_description,
    usage_zero_pro_user,
};
use super::{UsageMetricRequest, UsageRequest, MAX_EVENT_ID_LEN};
use crate::error::ApiError;
use crate::state::AppState;

/// A usage event ready to debit, and its ledger row.
pub(super) struct Charge {
    pub event: UsageEvent,
    pub tx: CreditTransaction,
}

pub(super) fn parse_user_id(raw: &str) -> Result<UserId, ApiError> {
    raw.parse()
        .map_err(|_| ApiError::BadRequest("Invalid user ID".into()))
}

/// Refuse a cost below 0 or above `max_cents`, wherever it came from.
pub(super) fn check_cost(cost_cents: i64, max_cents: i64) -> Result<(), ApiError> {
    if cost_cents < 0 {
        return Err(ApiError::BadRequest(
            "cost_cents must not be negative".into(),
        ));
    }
    if cost_cents > max_cents {
        return Err(ApiError::BadRequest(format!(
            "cost_cents {cost_cents} is over the per-event maximum of {max_cents}"
        )));
    }
    Ok(())
}

/// Validate the request and price it. The cost is the caller's
/// `cost_cents` when given, else z-billing's own pricing.
pub(super) fn prepare_charge(
    state: &AppState,
    service_name: &str,
    body: &UsageRequest,
    user_id: UserId,
) -> Result<Charge, ApiError> {
    if body.event_id.is_empty() || body.event_id.len() > MAX_EVENT_ID_LEN {
        return Err(ApiError::BadRequest(format!(
            "event_id must be 1 to {MAX_EVENT_ID_LEN} bytes"
        )));
    }
    let agent_id = body
        .agent_id
        .as_deref()
        .map(str::parse::<AgentId>)
        .transpose()
        .map_err(|_| ApiError::BadRequest("Invalid agent ID".into()))?;
    let zero_pro_user = usage_zero_pro_user(body);
    let cost_cents = body
        .cost_cents
        .unwrap_or_else(|| calculate_cost(&state.config.pricing, zero_pro_user, &body.metric));
    if let Err(e) = check_cost(cost_cents, state.config.max_usage_cost_cents) {
        tracing::warn!(service = %service_name, event_id = %body.event_id, user_id = %user_id, cost_cents = %cost_cents, "Usage cost refused");
        return Err(e);
    }
    let (metric, quantity) = convert_metric(&body.metric);
    let event = UsageEvent {
        event_id: body.event_id.clone(),
        user_id,
        agent_id,
        source: UsageSource::Custom(service_name.to_string()),
        metric,
        quantity,
        cost_cents,
        timestamp: chrono::Utc::now(),
        metadata: body.metadata.clone(),
    };
    let description = format_usage_description(&body.metric, service_name);
    let tx = CreditTransaction::usage(user_id, cost_cents, 0, description, body.metadata.clone());
    Ok(Charge { event, tx })
}

/// Debit one event of a batch. Returns its cost.
pub(super) async fn process_single_usage(
    state: &AppState,
    service_name: &str,
    body: &UsageRequest,
) -> Result<i64, ApiError> {
    let user_id = parse_user_id(&body.user_id)?;
    state
        .store
        .get_account(&user_id)
        .await?
        .ok_or_else(|| ApiError::NotFound("Account not found".into()))?;
    let charge = prepare_charge(state, service_name, body, user_id)?;
    state.store.process_usage(&charge.event, &charge.tx).await?;
    Ok(charge.event.cost_cents)
}

/// Send the `tokens_consumed` analytics event for a processed charge.
pub(super) fn track_usage(
    state: &AppState,
    service_name: &str,
    body: &UsageRequest,
    user_id: UserId,
    cost_cents: i64,
    balance: i64,
) {
    let mut props = serde_json::json!({
        "cost_cents": cost_cents,
        "billed_cost_cents": cost_cents,
        "balance_after": balance,
        "service": service_name,
    });
    if let UsageMetricRequest::LlmTokens {
        provider,
        model,
        input_tokens,
        output_tokens,
    } = &body.metric
    {
        props["provider"] = serde_json::json!(provider);
        props["model"] = serde_json::json!(model);
        props["input_tokens"] = serde_json::json!(input_tokens);
        props["output_tokens"] = serde_json::json!(output_tokens);
    }
    append_cost_observability_properties(&mut props, &body.metadata, cost_cents, service_name);
    crate::mixpanel::track(
        state.config.mixpanel_token.as_deref(),
        "tokens_consumed",
        &user_id.to_string(),
        props,
    );
}
