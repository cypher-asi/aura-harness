//! `GET /health`, `GET /health/ready`, CORS and unknown routes.

use crate::support::{app, call, identity_at, FakeAccounts, StubGateway};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn health_answers_without_any_dependency() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "aura-api");
}

#[tokio::test]
async fn ready_reports_each_dependency() {
    let gateway = StubGateway::start().await;
    let app = app(gateway.identity(), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["database"], "ok");
    assert_eq!(body["gateway"], "ok");

    let down = Arc::new(FakeAccounts {
        down: true,
        ..FakeAccounts::default()
    });
    let app = crate::support::app(gateway.identity(), down);
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "unavailable");
    assert_eq!(body["database"], "unavailable");
    assert_eq!(body["gateway"], "ok");
}

#[tokio::test]
async fn ready_reports_a_gateway_that_is_down() {
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let app = app(identity_at(&origin), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["database"], "ok");
    assert_eq!(body["gateway"], "unavailable");
}

/// A gateway built before `/v1/auth/me` answers `/health` but can't check
/// a sign-in, so it is not ready.
#[tokio::test]
async fn ready_reports_a_gateway_without_the_sign_in_route() {
    let old = axum::Router::new().route(
        "/health",
        axum::routing::get(|| async { axum::Json(serde_json::json!({ "status": "ok" })) }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, old).await.unwrap() });

    let app = app(identity_at(&origin), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["database"], "ok");
    assert_eq!(body["gateway"], "unavailable");
}

#[tokio::test]
async fn only_configured_origins_get_cors_headers() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    for (origin, allowed) in [
        ("https://app.aura.ai", true),
        ("https://evil.example", false),
    ] {
        let request = Request::builder()
            .method("OPTIONS")
            .uri("/v1/me")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let header = response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok());
        assert_eq!(header == Some(origin), allowed, "{origin}: {header:?}");
    }
}

#[tokio::test]
async fn an_unknown_route_is_404() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    let (status, _, _) = call(&app, "GET", "/v1/nothing", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
