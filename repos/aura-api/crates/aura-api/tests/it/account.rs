//! `POST /v1/sign-in` and `GET /v1/me`: the sign-in checked against the
//! stub zauth, the tenant from the fake database.

use crate::support::{
    app, call, claims_for, identity_at, sign, FakeAccounts, StubZauth, GOOD_TOKEN, KID, USER,
    ZAUTH_SEED,
};
use axum::http::{header, StatusCode};
use serde_json::json;
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[tokio::test]
async fn sign_in_makes_the_tenant_once_and_me_reads_it() {
    let zauth = StubZauth::start().await;
    let app = app(zauth.identity(), Arc::default());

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

    let asked = |count: &std::sync::atomic::AtomicUsize| count.load(Ordering::SeqCst);
    assert_eq!(asked(&zauth.state.key_fetches), 1, "keys fetched once");
    assert_eq!(
        asked(&zauth.state.introspections),
        1,
        "one introspection for four requests with the same token"
    );
}

#[tokio::test]
async fn a_missing_forged_or_foreign_token_is_401_and_reaches_no_database() {
    let zauth = StubZauth::start().await;
    let accounts = Arc::new(FakeAccounts::default());
    let app = app(zauth.identity(), Arc::clone(&accounts));
    let mut expired = claims_for(USER);
    expired["exp"] = json!(1_700_000_000);
    let mut other_audience = claims_for(USER);
    other_audience["aud"] = json!(["another-service"]);
    let tokens = [
        None,
        Some("not-a-jwt".to_string()),
        Some(sign(9, KID, &claims_for(USER))),
        Some(sign(ZAUTH_SEED, KID, &expired)),
        Some(sign(ZAUTH_SEED, KID, &other_audience)),
    ];
    for token in &tokens {
        for (method, uri) in [("POST", "/v1/sign-in"), ("GET", "/v1/me")] {
            let (status, _, body) = call(&app, method, uri, token.as_deref()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri} {token:?}");
            assert_eq!(body["error"]["code"], "UNAUTHORIZED");
        }
    }
    assert!(accounts.tenants.lock().unwrap().is_empty());
    assert_eq!(
        zauth.state.introspections.load(Ordering::SeqCst),
        0,
        "a token that fails locally is never sent to zauth"
    );
}

#[tokio::test]
async fn a_signed_out_session_is_401() {
    let zauth = StubZauth::start().await;
    zauth
        .state
        .signed_out
        .lock()
        .unwrap()
        .insert(USER.to_string());
    let app = app(zauth.identity(), Arc::default());
    let (status, _, body) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");
}

/// A key id zauth doesn't publish is refused, and made-up key ids don't
/// fetch the keys on every request (the timing is `keys`' unit test).
#[tokio::test]
async fn an_unknown_key_id_is_refused_without_fetching_every_time() {
    let zauth = StubZauth::start().await;
    let app = app(zauth.identity(), Arc::default());
    let (status, _, _) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for _ in 0..3 {
        let unknown = sign(ZAUTH_SEED, "key_epoch_99", &claims_for(USER));
        let (status, _, _) = call(&app, "GET", "/v1/me", Some(&unknown)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(zauth.state.key_fetches.load(Ordering::SeqCst), 1);
}

/// zauth publishes a rotated key before it signs with it: a token under
/// the new key id is checked with it.
#[tokio::test]
async fn a_rotated_key_checks_tokens_once_published() {
    let zauth = StubZauth::start().await;
    zauth
        .state
        .keys
        .lock()
        .unwrap()
        .push(("key_epoch_2".to_string(), 8));
    let app = app(zauth.identity(), Arc::default());
    let rotated = sign(8, "key_epoch_2", &claims_for(USER));
    let (status, _, _) = call(&app, "GET", "/v1/me", Some(&rotated)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "accepted, no account yet");
    let (status, _, _) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the old key still checks");
}

#[tokio::test]
async fn a_zauth_that_cant_answer_is_503_not_401() {
    let zauth = StubZauth::start().await;
    zauth.state.broken.store(true, Ordering::SeqCst);
    let app = app(zauth.identity(), Arc::default());
    let (status, _, body) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "AUTH_UNAVAILABLE");

    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let app = crate::support::app(identity_at(&origin), Arc::default());
    for attempt in 0..2 {
        let (status, _, body) = call(&app, "GET", "/v1/me", Some(GOOD_TOKEN)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "attempt {attempt}");
        assert_eq!(body["error"]["code"], "AUTH_UNAVAILABLE");
    }
}

#[tokio::test]
async fn a_database_that_is_down_is_503_with_no_detail() {
    let zauth = StubZauth::start().await;
    let accounts = Arc::new(FakeAccounts {
        down: true,
        ..FakeAccounts::default()
    });
    let app = app(zauth.identity(), accounts);
    let (status, _, body) = call(&app, "POST", "/v1/sign-in", Some(GOOD_TOKEN)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "DATABASE_UNAVAILABLE");
    assert!(!body.to_string().contains("test database"), "{body}");
}
