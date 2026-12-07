//! Never forward raw provider diagnostics. Match only known, nonsecret reasons;
//! a missing route is not proof of an empty customer history.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

pub(super) async fn response(mut upstream: reqwest::Response) -> Response {
    let status = upstream.status();
    let mut body = Vec::new();
    while let Ok(Some(chunk)) = upstream.chunk().await {
        if chunk.len() > 4096 - body.len() {
            body.clear();
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let parsed = serde_json::from_slice::<Value>(&body).unwrap_or_default();
    let code = parsed.pointer("/error/code").and_then(Value::as_str);
    let msg = parsed.pointer("/error/message").and_then(Value::as_str);
    let (status, code, message) = classify(status, code, msg);
    (
        status,
        axum::Json(json!({"error": {"code":code,"message":message}})),
    )
        .into_response()
}

fn classify(
    status: StatusCode,
    code: Option<&str>,
    message: Option<&str>,
) -> (StatusCode, &'static str, &'static str) {
    match (status, code, message) {
        (
            StatusCode::NOT_FOUND,
            Some("not_found"),
            Some("No Stripe customer linked to account"),
        ) => (
            status,
            "NO_CUSTOMER",
            "No Stripe customer linked to account",
        ),
        (StatusCode::NOT_FOUND, Some("not_found" | "NOT_FOUND"), _) => {
            (status, "NOT_FOUND", "Billing resource not found")
        }
        (
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED,
            _,
            _,
        ) => (
            StatusCode::NOT_IMPLEMENTED,
            "CAPABILITY_UNAVAILABLE",
            "The billing provider does not offer this operation.",
        ),
        (
            StatusCode::BAD_GATEWAY,
            Some("external_service_error"),
            Some("Stripe not configured"),
        ) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "PAYMENTS_NOT_CONFIGURED",
            "Hosted payments are not configured.",
        ),
        (StatusCode::BAD_REQUEST, _, _) => (status, "BAD_REQUEST", "Billing request failed"),
        _ => (status, "BILLING_ERROR", "Billing request failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_customer_and_configuration_are_distinct() {
        assert_eq!(
            classify(StatusCode::NOT_FOUND, None, None).1,
            "CAPABILITY_UNAVAILABLE"
        );
        assert_eq!(
            classify(
                StatusCode::NOT_FOUND,
                Some("not_found"),
                Some("No Stripe customer linked to account")
            )
            .1,
            "NO_CUSTOMER"
        );
        assert_eq!(
            classify(
                StatusCode::BAD_GATEWAY,
                Some("external_service_error"),
                Some("Stripe not configured")
            )
            .1,
            "PAYMENTS_NOT_CONFIGURED"
        );
    }
}
