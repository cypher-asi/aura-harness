//! The billing pass-through against a stub z-billing on `127.0.0.1:0`:
//! the caller's token forwarded, z-billing's status and body passed back,
//! the query capped, a missing token refused and z-billing down a 503.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::RawQuery;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

use crate::handlers::proxy::tests::{test_jwt, test_state};
use crate::router;

const SECRET: &str = "billing-test-secret";

/// What the stub saw: each request's path and query, and its
/// authorization header.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// A stub z-billing: the account and transactions answer, the
/// subscription is not found, and every request is recorded.
async fn start_stub() -> (String, Seen) {
    let seen: Seen = Arc::default();
    let record = |path: &'static str, seen: Seen| {
        move |headers: HeaderMap, RawQuery(query): RawQuery| {
            assert!(!headers.contains_key("x-api-key"));
            assert!(!headers.contains_key("x-internal-token"));
            let auth = headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let target = match query {
                Some(query) => format!("{path}?{query}"),
                None => path.to_string(),
            };
            seen.lock().unwrap().push((target, auth));
            async move {
                match path {
                    "/v1/accounts/me" => (StatusCode::OK, Json(json!({"balance_cents": 1234}))),
                    "/v1/credits/transactions" => (
                        StatusCode::OK,
                        Json(json!({"transactions": [], "has_more": false})),
                    ),
                    _ => (
                        StatusCode::NOT_FOUND,
                        Json(json!({"error": {"code": "NOT_FOUND"}})),
                    ),
                }
            }
        }
    };
    let app = Router::new()
        .route(
            "/v1/accounts/me",
            get(record("/v1/accounts/me", seen.clone())),
        )
        .route(
            "/v1/subscriptions/me",
            get(record("/v1/subscriptions/me", seen.clone())),
        )
        .route(
            "/v1/credits/transactions",
            get(record("/v1/credits/transactions", seen.clone())),
        )
        .route("/v1/payments", get(record("/v1/payments", seen.clone())));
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

async fn get_as(app: Router, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
    // A service credential is neither a user's identity nor a header to forward.
    let mut request = Request::builder()
        .method("GET")
        .uri(uri)
        .header("x-api-key", "billing-test-key")
        .header("x-internal-token", "internal-test-token");
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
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
async fn the_account_is_passed_through_with_the_callers_token() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = get_as(gateway(url), "/v1/billing/account", Some(&jwt)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["balance_cents"], 1234);
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.as_slice(),
        [("/v1/accounts/me".to_string(), format!("Bearer {jwt}"))]
    );
}

#[tokio::test]
async fn a_request_without_a_token_is_refused_before_z_billing() {
    let (url, seen) = start_stub().await;
    let (status, body) = get_as(gateway(url), "/v1/billing/account", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_wrongly_signed_user_token_is_refused_before_billing() {
    let (url, seen) = start_stub().await;
    let token = test_jwt("not-the-signing-key", "user-billing");
    let (status, _) = get_as(gateway(url), "/v1/billing/account", Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_billing_redirect_is_not_followed() {
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = hits.clone();
    let app = Router::new()
        .route(
            "/v1/accounts/me",
            get(|| async { axum::response::Redirect::temporary("/other") }),
        )
        .route(
            "/other",
            get(move || async move {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                "redirect target"
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = get_as(gateway(url), "/v1/billing/account", Some(&jwt)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "BILLING_UNAVAILABLE");
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn z_billings_not_found_is_passed_through() {
    let (url, _seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = get_as(gateway(url), "/v1/billing/subscription", Some(&jwt)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn paging_is_capped_and_nothing_else_is_forwarded() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let app = gateway(url);
    let (status, _) = get_as(
        app.clone(),
        "/v1/billing/transactions?limit=500&offset=7&user_id=someone-else",
        Some(&jwt),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_as(app, "/v1/billing/payments?limit=3&offset=9", Some(&jwt)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let targets: Vec<String> = seen.lock().unwrap().iter().map(|s| s.0.clone()).collect();
    assert_eq!(
        targets,
        [
            "/v1/credits/transactions?limit=100&offset=7",
            "/v1/payments?limit=3"
        ]
    );
}

#[tokio::test]
async fn a_page_that_is_not_a_number_is_a_bad_request() {
    let (url, seen) = start_stub().await;
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, _) = get_as(
        gateway(url),
        "/v1/billing/transactions?limit=lots",
        Some(&jwt),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn z_billing_down_is_billing_unavailable() {
    // Bind a port and drop it, so nothing listens there.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let jwt = test_jwt(SECRET, "user-billing");
    let (status, body) = get_as(gateway(url), "/v1/billing/account", Some(&jwt)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "BILLING_UNAVAILABLE");
}

#[path = "profile_fixture.rs"]
mod profile_fixture;
