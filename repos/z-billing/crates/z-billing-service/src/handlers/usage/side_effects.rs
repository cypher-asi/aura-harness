//! What a charge sets off besides auto-refill (`auto_refill`): forwarding
//! to Lago, in the background; its failures are logged and never fail the
//! charge.

use std::time::Duration;

use z_billing_core::UserId;

use super::{UsageMetricRequest, LAGO_INITIAL_BACKOFF_MS, LAGO_MAX_BACKOFF_MS, LAGO_MAX_RETRIES};
use crate::state::AppState;

/// Forward usage to Lago if configured (with retries).
pub(super) fn maybe_forward_to_lago(
    state: &AppState,
    event_id: &str,
    user_id: UserId,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) {
    let Some(lago) = state.lago.clone() else {
        return;
    };
    let event_id = event_id.to_string();
    let user_id = user_id.to_string();
    let agent_id = agent_id.map(String::from);
    let metric = metric.clone();
    tokio::spawn(async move {
        let sent =
            forward_to_lago_with_retry(&lago, &event_id, &user_id, agent_id.as_deref(), &metric)
                .await;
        if let Err(e) = sent {
            tracing::error!(event_id = %event_id, error = %e, "Failed to forward usage to Lago after all retries");
        }
    });
}

/// Forward usage event to Lago for analytics with exponential backoff retry.
pub(super) async fn forward_to_lago_with_retry(
    lago: &crate::lago::LagoClient,
    event_id: &str,
    user_id: &str,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) -> Result<(), crate::lago::client::LagoError> {
    let mut attempt = 0;
    let mut backoff_ms = LAGO_INITIAL_BACKOFF_MS;

    loop {
        match forward_to_lago(lago, event_id, user_id, agent_id, metric).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                attempt += 1;

                if attempt >= LAGO_MAX_RETRIES {
                    tracing::warn!(
                        event_id = %event_id,
                        attempt = %attempt,
                        error = %e,
                        "Lago forwarding failed after max retries"
                    );
                    return Err(e);
                }

                tracing::debug!(
                    event_id = %event_id,
                    attempt = %attempt,
                    backoff_ms = %backoff_ms,
                    error = %e,
                    "Lago forwarding failed, retrying"
                );

                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;

                // Exponential backoff with cap
                backoff_ms = (backoff_ms * 2).min(LAGO_MAX_BACKOFF_MS);
            }
        }
    }
}

/// Forward usage event to Lago for analytics.
pub(super) async fn forward_to_lago(
    lago: &crate::lago::LagoClient,
    event_id: &str,
    user_id: &str,
    agent_id: Option<&str>,
    metric: &UsageMetricRequest,
) -> Result<(), crate::lago::client::LagoError> {
    match metric {
        UsageMetricRequest::LlmTokens {
            provider,
            model,
            input_tokens,
            output_tokens,
        } => {
            let usage = crate::lago::LlmTokenUsage {
                provider,
                model,
                agent_id,
                input_tokens: *input_tokens,
                output_tokens: *output_tokens,
            };
            lago.send_llm_usage(event_id, user_id, &usage).await
        }
        UsageMetricRequest::Compute {
            cpu_hours,
            memory_gb_hours,
        } => {
            lago.send_compute_usage(event_id, user_id, agent_id, *cpu_hours, *memory_gb_hours)
                .await
        }
        UsageMetricRequest::ApiCalls { endpoint, count } => {
            // For API calls, we don't currently have a Lago metric defined
            // Could add one if needed
            tracing::debug!(
                event_id = %event_id,
                endpoint = %endpoint,
                count = %count,
                "Skipping Lago forwarding for API calls metric"
            );
            Ok(())
        }
    }
}
