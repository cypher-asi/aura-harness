//! CORS: a missing `CORS_ORIGINS` keeps the old open behaviour; a set
//! list allows its origins only (written with or without a trailing `/`).

use z_billing_service::config::CorsOrigins;
use z_billing_service::ServiceConfig;

use crate::common::{test_config, TestHarness};

/// The `Access-Control-Allow-Origin` `/health` answers `origin` with.
async fn allowed_origin(harness: &TestHarness, origin: &str) -> Option<String> {
    let response = harness
        .server
        .get("/health")
        .add_header("origin", origin.to_string())
        .await;
    response.assert_status_ok();
    response
        .headers()
        .get("access-control-allow-origin")
        .map(|v| v.to_str().unwrap().to_string())
}

#[tokio::test]
async fn an_unset_setting_allows_any_origin() {
    let harness = TestHarness::new();
    let origin = "https://anywhere.example";
    assert_eq!(
        allowed_origin(&harness, origin).await.as_deref(),
        Some(origin)
    );
}

#[tokio::test]
async fn a_list_allows_its_origins_only() {
    let raw = "https://app.example/, http://localhost:3000";
    let harness = TestHarness::with_config(ServiceConfig {
        cors_origins: CorsOrigins::parse(Some(raw)),
        ..test_config()
    });
    for origin in ["https://app.example", "http://localhost:3000"] {
        assert_eq!(
            allowed_origin(&harness, origin).await.as_deref(),
            Some(origin)
        );
    }
    assert_eq!(allowed_origin(&harness, "https://evil.example").await, None);
}
