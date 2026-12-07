//! The subscription actions against a stub z-billing on `127.0.0.1:0`:
//! the caller's token and the body built here forwarded, z-billing's
//! answer passed back, a plan not sold refused before z-billing, a
//! missing token refused and z-billing down a 503.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, HeaderMap, Request, StatusCode, Uri};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

use crate::handlers::proxy::tests::{test_jwt, test_state};
use crate::router;

const SECRET: &str = "billing-actions-secret";

/// What the stub saw: each request's path, authorization and JSON body.
type Seen = Arc<Mutex<Vec<(String, String, Value)>>>;

/// A stub z-billing: checkout and the portal answer a URL, unless the
/// plan is `crusader`, which it refuses as z-billing does a subscriber;
/// cancel answers `{"cancelled": true}`.
async fn start_stub() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let record = |seen: Seen| {
        move |uri: Uri, headers: HeaderMap, body: axum::body::Bytes| {
            let auth = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let path = uri.path().to_string();
            seen.lock()
                .unwrap()
                .push((path.clone(), auth, body.clone()));
            async move {
                match path.as_str() {
                    "/v1/subscriptions/checkout" if body["plan"] == "crusader" => (
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": {"code": "bad_request",
                            "message": "PRIVATE_PROVIDER_DETAIL"}})),
                    ),
                    "/v1/subscriptions/checkout" => (
                        StatusCode::OK,
                        Json(json!({"url": "https://checkout.stripe.com/c/pay/cs_1"})),
                    ),
                    "/v1/subscriptions/portal" => (
                        StatusCode::OK,
                        Json(json!({"url": "https://billing.stripe.com/p/session/1"})),
                    ),
                    _ => (StatusCode::OK, Json(json!({"cancelled": true}))),
                }
            }
        }
    };
    let app = Router::new()
        .route("/v1/subscriptions/checkout", post(record(seen.clone())))
        .route("/v1/subscriptions/portal", post(record(seen.clone())))
        .route("/api/subscriptions/cancel", post(record(seen.clone())));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    (url, seen)
}

fn gateway(billing_url: String) -> Router {
    router::create_router().with_state(test_state(
        SECRET,
        billing_url,
        "unused".to_string(),
        None,
        None,
    ))
}

async fn post_as(
    app: Router,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method("POST").uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(body) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(body.to_string())
        }
        None => Body::empty(),
    };
    let response = app.oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn checkout_forwards_only_the_plan_with_the_callers_token() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = post_as(
        gateway(url),
        "/v1/billing/subscription/checkout",
        Some(&jwt),
        Some(json!({"plan": "pro", "user_id": "someone-else", "price": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["url"], "https://checkout.stripe.com/c/pay/cs_1");
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.as_slice(),
        [(
            "/v1/subscriptions/checkout".to_string(),
            format!("Bearer {jwt}"),
            json!({"plan": "pro"})
        )]
    );
}

#[tokio::test]
async fn z_billings_refusal_of_a_checkout_is_passed_through() {
    let (url, _seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = post_as(
        gateway(url),
        "/v1/billing/subscription/checkout",
        Some(&jwt),
        Some(json!({"plan": "crusader"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        body,
        json!({"error": {"code": "BAD_REQUEST", "message": "Billing request failed"}})
    );
}

#[tokio::test]
async fn a_plan_that_is_not_sold_is_refused_before_z_billing() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let app = gateway(url);
    for plan in ["mortal", "enterprise", "", "PRO"] {
        let (status, body) = post_as(
            app.clone(),
            "/v1/billing/subscription/checkout",
            Some(&jwt),
            Some(json!({ "plan": plan })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{plan}");
        assert_eq!(body["error"]["code"], "BAD_REQUEST", "{plan}");
    }
    // No plan at all is axum's rejection, also before z-billing.
    let (status, _) = post_as(
        app,
        "/v1/billing/subscription/checkout",
        Some(&jwt),
        Some(json!({})),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn portal_and_cancel_forward_to_their_endpoints_without_a_body() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let app = gateway(url);
    let (status, body) = post_as(
        app.clone(),
        "/v1/billing/subscription/portal",
        Some(&jwt),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["url"], "https://billing.stripe.com/p/session/1");
    let (status, body) = post_as(app, "/v1/billing/subscription/cancel", Some(&jwt), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["cancelled"], true);
    let seen = seen.lock().unwrap();
    let forwarded: Vec<(&str, &str, &Value)> = seen
        .iter()
        .map(|(path, auth, body)| (path.as_str(), auth.as_str(), body))
        .collect();
    let bearer = format!("Bearer {jwt}");
    assert_eq!(
        forwarded,
        [
            ("/v1/subscriptions/portal", bearer.as_str(), &Value::Null),
            ("/api/subscriptions/cancel", bearer.as_str(), &Value::Null),
        ]
    );
}

#[tokio::test]
async fn an_action_without_a_token_is_refused_before_z_billing() {
    let (url, seen) = start_stub().await;
    let app = gateway(url);
    for (path, body) in [
        (
            "/v1/billing/subscription/checkout",
            Some(json!({"plan": "pro"})),
        ),
        ("/v1/billing/subscription/portal", None),
        ("/v1/billing/subscription/cancel", None),
    ] {
        let (status, answer) = post_as(app.clone(), path, None, body).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(answer["error"]["code"], "UNAUTHORIZED", "{path}");
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn z_billing_down_is_billing_unavailable_for_an_action() {
    // Bind a port and drop it, so nothing listens there.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = post_as(
        gateway(url),
        "/v1/billing/subscription/cancel",
        Some(&jwt),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "BILLING_UNAVAILABLE");
}
