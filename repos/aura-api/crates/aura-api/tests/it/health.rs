//! `GET /health`, `GET /health/ready`, CORS and unknown routes.

use crate::fake_blob::{FakeBlob, Mode};
use crate::support::{app, app_with_uploads, call, identity_at, FakeAccounts};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

#[tokio::test]
async fn health_answers_without_any_dependency() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "aura-api");
}

/// Readiness is the database: sign-ins are checked without a service to
/// wait on, so an unreachable sign-in host doesn't make it 503.
#[tokio::test]
async fn ready_is_the_database() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["database"], "ok");
    assert_eq!(body["accounts"], "ok");
    assert_eq!(body["uploads"], "not configured");
    assert!(body.get("gateway").is_none(), "{body}");
    assert_eq!(body["role"], "unknown", "the fake has no role");

    let down = Arc::new(FakeAccounts {
        down: true,
        ..FakeAccounts::default()
    });
    let app = crate::support::app(identity_at("http://127.0.0.1:9"), down);
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "unavailable");
    assert_eq!(body["database"], "unavailable");
    assert_eq!(body["accounts"], "not checked");
}

/// Launch prerequisites are reported but never change readiness.
#[tokio::test]
async fn ready_reports_launch_prerequisites_without_changing_its_status() {
    let app = app(identity_at("http://127.0.0.1:9"), Arc::default());
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(
        body["launch"],
        serde_json::json!({"status":"not ready","cloud":"not configured","releases":"not configured"})
    );
}

/// A database without aura-db's schema answers `SELECT version()` but
/// fails every sign-in: readiness says which step, not the database's
/// message.
#[tokio::test]
async fn ready_reports_a_database_without_the_schema() {
    let no_schema = Arc::new(FakeAccounts {
        no_schema: true,
        ..FakeAccounts::default()
    });
    let app = app(identity_at("http://127.0.0.1:9"), no_schema);
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["database"], "ok");
    assert_eq!(body["accounts"], "find the user");
    assert!(!body.to_string().contains("users"), "{body}");
}

/// The role's attitude to row-level security is reported, so production
/// can be checked before aura-api refuses a role that bypasses it.
#[tokio::test]
async fn ready_reports_whether_the_role_obeys_rls() {
    for (bypasses, word) in [(false, "obeys_rls"), (true, "bypasses_rls")] {
        let accounts = Arc::new(FakeAccounts {
            bypasses_rls: Some(bypasses),
            ..FakeAccounts::default()
        });
        let app = app(identity_at("http://127.0.0.1:9"), accounts);
        let (_, _, body) = call(&app, "GET", "/health/ready", None).await;
        assert_eq!(body["role"], word);
    }
}

#[tokio::test]
async fn ready_says_whether_uploads_are_configured_without_calling_blob() {
    let blob = FakeBlob::start(Mode::Hangs).await;
    let uploads = Some(blob.store(Duration::from_secs(30)));
    let app = app_with_uploads(identity_at("http://127.0.0.1:9"), Arc::default(), uploads);
    let (status, _, body) = call(&app, "GET", "/health/ready", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["uploads"], "configured");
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
