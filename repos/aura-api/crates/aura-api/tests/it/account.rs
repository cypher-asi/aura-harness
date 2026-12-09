//! `POST /v1/sign-in` and `GET /v1/me`: the sign-in checked through the
//! stub gateway, the tenant from the fake database.

use crate::support::{app, call, identity_at, FakeAccounts, StubGateway, GOOD_TOKEN, USER};
use axum::http::{header, StatusCode};
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[tokio::test]
async fn sign_in_makes_the_tenant_once_and_me_reads_it() {
    let gateway = StubGateway::start().await;
    let app = app(gateway.identity(), Arc::default());

    let (status, _, body) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let (status, headers, first) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(first["zos_user_id"], USER);
    assert!(first["org_id"].as_str().is_some_and(|id| !id.is_empty()));

    let (_, _, again) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(again, first, "signing in again finds the same tenant");
    let (status, _, me) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me, first);

    assert_eq!(
        gateway.checks.load(Ordering::SeqCst),
        1,
        "one gateway check for four requests with the same token"
    );
}

#[tokio::test]
async fn a_missing_or_refused_token_is_401_and_reaches_no_database() {
    let gateway = StubGateway::start().await;
    let accounts = Arc::new(FakeAccounts::default());
    let app = app(gateway.identity(), Arc::clone(&accounts));
    for token in [None, Some("expired-token")] {
        for (method, uri) in [("POST", "/v1/sign-in"), ("GET", "/v1/me")] {
            let (status, _, body) = call(&app, method, uri, token).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri} {token:?}");
            assert_eq!(body["error"]["code"], "UNAUTHORIZED");
        }
    }
    assert!(accounts.tenants.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_gateway_that_cant_answer_is_503_not_401() {
    let gateway = StubGateway::start().await;
    let app = app(gateway.identity(), Arc::default());
    for token in ["broken", "blank"] {
        let (status, _, body) = call(&app, "GET", "/v1/me", Some(token)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{token}");
        assert_eq!(body["error"]["code"], "AUTH_UNAVAILABLE");
    }

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let app = crate::support::app(identity_at(&origin), Arc::default());
    let (status, _, body) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "AUTH_UNAVAILABLE");
}

#[tokio::test]
async fn a_database_that_is_down_is_503_with_no_detail() {
    let gateway = StubGateway::start().await;
    let accounts = Arc::new(FakeAccounts {
        down: true,
        ..FakeAccounts::default()
    });
    let app = app(gateway.identity(), accounts);
    let (status, _, body) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "DATABASE_UNAVAILABLE");
    assert!(!body.to_string().contains("test database"), "{body}");
}
