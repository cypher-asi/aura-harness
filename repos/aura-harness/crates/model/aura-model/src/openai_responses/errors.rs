//! What a failed `/responses` call says: its status, the provider's
//! words and, for a 429, whether the plan's limit ran out.

use super::ResponsesPlan;
use std::time::Duration;

use serde_json::Value;

use crate::{LimitReached, Plan, PlanUsage, ReasonerError};

const ERROR_PREVIEW_CHARS: usize = 500;

/// How Codex refuses a model the ChatGPT plan does not offer.
const UNSUPPORTED_MODEL: &str = "is not supported when using Codex with a ChatGPT account";

pub(super) async fn http_error(
    response: reqwest::Response,
    provider: ResponsesPlan,
) -> ReasonerError {
    let status = response.status().as_u16();
    let headers = response.headers();
    let retry_after = headers
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let request_id = headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let now = crate::limit::now_unix();
    let mut windows = crate::plan_usage::from_headers(headers, now);
    windows.retain(|usage| usage.plan == provider.plan());
    let body = tokio::time::timeout(Duration::from_secs(30), response.text())
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let json = serde_json::from_str::<Value>(&body).ok();
    let detail = json
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("detail"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(ERROR_PREVIEW_CHARS).collect());
    let refused = Refused {
        plan: provider.plan(),
        error: json.as_ref().and_then(|v| v.get("error")),
        retry_after,
        windows: &windows,
        now,
    };
    let message = format!("{}: {detail}", provider.name());
    let message = match provider {
        ResponsesPlan::Chatgpt => explained(status, message),
        ResponsesPlan::Grok => message,
    };
    classify(status, message, &refused, request_id)
}

/// `message`, telling what to do when it refuses a model the plan does
/// not offer.
fn explained(status: u16, message: String) -> String {
    if status == 400 && message.contains(UNSUPPORTED_MODEL) {
        format!(
            "{message} Your plan doesn't offer that model; /model chatgpt (or --model chatgpt) \
             picks the best one it does."
        )
    } else {
        message
    }
}

/// The error of a refusal with `status` and `message`.
fn classify(
    status: u16,
    message: String,
    refused: &Refused<'_>,
    request_id: Option<String>,
) -> ReasonerError {
    let retry_after = refused.retry_after;
    match status {
        429 => match usage_limit(refused, aura_config::reasoner().llm_retry.max_retry_wait) {
            Some(limit) => ReasonerError::LimitReached(Box::new(LimitReached {
                message,
                request_id,
                ..limit
            })),
            None => ReasonerError::RateLimited {
                message,
                retry_after,
            },
        },
        500..=599 => ReasonerError::Transient {
            status,
            message,
            retry_after,
        },
        _ => ReasonerError::Api { status, message },
    }
}

/// What a 429 said of the refusal.
struct Refused<'a> {
    plan: Plan,
    /// The body's `error` object
    error: Option<&'a Value>,
    /// The `Retry-After` header
    retry_after: Option<Duration>,
    /// The plan windows the headers reported
    windows: &'a [PlanUsage],
    /// Unix seconds when it came
    now: u64,
}

/// The plan limit a 429 says ran out: an error of type
/// `usage_limit_reached` (as the Codex CLI reads it), or a wait longer
/// than `max_wait`, until `resets_at`, after `resets_in_seconds`, when
/// the spent window resets or as long as `Retry-After` says. The
/// returned limit's message and request id are left for the caller.
fn usage_limit(refused: &Refused<'_>, max_wait: Duration) -> Option<LimitReached> {
    let field = |name: &str| refused.error.and_then(|error| error.get(name));
    let reached = field("type").and_then(Value::as_str) == Some("usage_limit_reached");
    let spent = refused
        .windows
        .iter()
        .filter(|window| window.used >= 1.0)
        .max_by(|a, b| a.used.total_cmp(&b.used));
    let now = refused.now;
    let resets_at = field("resets_at")
        .and_then(Value::as_u64)
        .or_else(|| {
            let after = field("resets_in_seconds").and_then(Value::as_u64)?;
            Some(now.saturating_add(after))
        })
        .or_else(|| spent.and_then(|window| window.resets_at));
    let wait = resets_at
        .filter(|at| *at > now)
        .map(|at| Duration::from_secs(at - now))
        .or(refused.retry_after);
    let long = wait.is_some_and(|wait| wait > max_wait);
    (reached || long).then(|| LimitReached {
        plan: Some(refused.plan),
        status: 429,
        window: spent.map(|window| window.window.clone()),
        resets_at,
        wait,
        message: String::new(),
        request_id: None,
        extra_usage: None,
        account: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIVE_MINUTES: Duration = Duration::from_secs(300);

    fn refused<'a>(
        error: &'a Value,
        retry_after: Option<u64>,
        windows: &'a [PlanUsage],
    ) -> Refused<'a> {
        Refused {
            plan: Plan::Chatgpt,
            error: Some(error),
            retry_after: retry_after.map(Duration::from_secs),
            windows,
            now: 1_000,
        }
    }

    #[test]
    fn a_reached_usage_limit_says_when_it_resets() {
        let error = json!({"type": "usage_limit_reached", "resets_in_seconds": 7200});
        let limit = usage_limit(&refused(&error, None, &[]), FIVE_MINUTES).unwrap();
        assert_eq!(limit.plan, Some(Plan::Chatgpt));
        assert_eq!(limit.resets_at, Some(8_200));
        assert_eq!(limit.wait, Some(Duration::from_secs(7200)));

        let soon = json!({"type": "usage_limit_reached", "resets_at": 1_060});
        let limit = usage_limit(&refused(&soon, None, &[]), FIVE_MINUTES).unwrap();
        assert_eq!(
            limit.wait,
            Some(Duration::from_secs(60)),
            "the type alone decides"
        );
    }

    #[test]
    fn a_long_wait_is_a_limit_and_a_short_one_a_rate_limit() {
        let error = json!({"type": "rate_limit_exceeded"});
        let weekly = [PlanUsage {
            plan: Plan::Chatgpt,
            account: None,
            window: "7d".to_string(),
            used: 1.0,
            resets_at: Some(90_000),
        }];
        let limit = usage_limit(&refused(&error, None, &weekly), FIVE_MINUTES).unwrap();
        assert_eq!(limit.window.as_deref(), Some("7d"), "the spent window");
        assert_eq!(limit.resets_at, Some(90_000));

        let long_hint = usage_limit(&refused(&error, Some(3600), &[]), FIVE_MINUTES);
        assert_eq!(
            long_hint.and_then(|limit| limit.wait),
            Some(Duration::from_secs(3600))
        );
        assert!(usage_limit(&refused(&error, Some(20), &[]), FIVE_MINUTES).is_none());
        assert!(usage_limit(&refused(&error, None, &[]), FIVE_MINUTES).is_none());
    }

    #[test]
    fn a_model_the_plan_does_not_offer_says_how_to_pick_one_it_does() {
        let refusal = "ChatGPT: The 'gpt-5.4' model is not supported when using Codex with a \
                       ChatGPT account.";
        let message = explained(400, refusal.to_string());
        assert!(message.starts_with(refusal), "{message}");
        assert!(message.contains("/model chatgpt"), "{message}");
        let other = "ChatGPT: Invalid input";
        assert_eq!(explained(400, other.to_string()), other);
        assert_eq!(explained(500, refusal.to_string()), refusal);
    }
}
