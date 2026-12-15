//! The token on the wire, its cache, renewal before expiry and zauth's
//! failures.

use super::*;

#[tokio::test]
async fn a_check_sends_the_service_token_as_bearer_and_the_body_unchanged() {
    let h = harness().await;
    let balance = h.check().await.expect("check succeeds");
    assert!(balance.sufficient);

    let calls = h.stub.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.path, "/v1/usage/check");
    let claims = token_claims(bearer(call)).unwrap();
    assert!(claims.aud.unwrap().contains("zpay"));
    assert!(
        call.other_headers.is_empty(),
        "only the bearer token authenticates: {:?}",
        call.other_headers
    );
    assert_eq!(
        call.body,
        json!({
            "user_id": "user-1",
            "required_cents": 0,
            "provider": "anthropic",
            "model": "aura-claude-opus-5",
        })
    );

    // The sign-in is the machine-key sign-in, asking for zpay.
    let login = h.stub.login_bodies.lock().unwrap()[0].clone();
    assert_eq!(login["machine_id"], MACHINE_ID);
    assert_eq!(login["signature"], "ab".repeat(8));
    assert_eq!(login["audience"], "zpay");
    assert!(login["challenge_id"].is_string());
    assert_eq!(h.stub.challenges.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_usage_report_sends_the_service_token_as_bearer() {
    let h = harness().await;
    let usage = billing::LlmUsage {
        event_id: "evt-1",
        user_id: "user-1",
        provider: "anthropic",
        model: "aura-claude-opus-5",
        input_tokens: 10,
        output_tokens: 20,
        cost_cents: Some(3),
        metadata: None,
    };
    billing::report_usage(&h.zpay, usage)
        .await
        .expect("usage report succeeds");

    let calls = h.stub.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path, "/v1/usage");
    assert_eq!(bearer(&calls[0]), h.token.token().await.unwrap());
    assert!(calls[0].other_headers.is_empty());
    assert_eq!(calls[0].body["event_id"], "evt-1");
    assert_eq!(calls[0].body["user_id"], "user-1");
    assert_eq!(calls[0].body["cost_cents"], 3);
}

#[tokio::test]
async fn the_token_is_cached_across_calls() {
    let h = harness().await;
    for _ in 0..3 {
        h.check().await.unwrap();
    }
    assert_eq!(h.logins(), 1);
    assert_eq!(h.refreshes(), 0);
    let calls = h.stub.calls();
    assert!(calls.iter().all(|c| bearer(c) == bearer(&calls[0])));
}

#[tokio::test]
async fn concurrent_callers_share_one_sign_in() {
    let h = harness().await;
    let results = futures_util::future::join_all((0..8).map(|_| h.token.token())).await;
    assert!(results.iter().all(Result::is_ok));
    assert_eq!(h.logins(), 1);
}

#[tokio::test]
async fn a_token_near_expiry_is_refreshed_before_use() {
    let stub = Stub::default();
    stub.token_lifetime.store(45, Ordering::SeqCst);
    let h = harness_with(stub).await;

    h.check().await.unwrap();
    h.stub.token_lifetime.store(900, Ordering::SeqCst);
    h.check().await.unwrap();

    assert_eq!(h.logins(), 1);
    assert_eq!(h.refreshes(), 1);
    let refresh = h.stub.refresh_bodies.lock().unwrap()[0].clone();
    assert_eq!(
        refresh,
        json!({
            "refresh_token": "refresh-1",
            "session_id": SESSION_ID,
            "machine_id": MACHINE_ID,
        })
    );
    let calls = h.stub.calls();
    assert_ne!(bearer(&calls[0]), bearer(&calls[1]), "the refreshed token");

    // The refreshed 900 s token is cached.
    h.check().await.unwrap();
    assert_eq!(h.refreshes(), 1);
    assert_eq!(h.logins(), 1);
}

#[tokio::test]
async fn a_failed_refresh_falls_back_to_a_new_sign_in() {
    let stub = Stub::default();
    stub.token_lifetime.store(45, Ordering::SeqCst);
    stub.refresh_status.store(401, Ordering::SeqCst);
    let h = harness_with(stub).await;

    h.check().await.unwrap();
    h.check().await.unwrap();

    assert_eq!(h.refreshes(), 1);
    assert_eq!(h.logins(), 2);
    let calls = h.stub.calls();
    assert_ne!(bearer(&calls[0]), bearer(&calls[1]));
}

#[tokio::test]
async fn the_cached_token_is_used_while_zauth_is_down_if_it_has_time_left() {
    let stub = Stub::default();
    stub.token_lifetime.store(45, Ordering::SeqCst);
    let h = harness_with(stub).await;
    h.check().await.unwrap();

    h.stub.refresh_status.store(500, Ordering::SeqCst);
    h.stub.login_status.store(500, Ordering::SeqCst);
    h.check().await.expect("the old token still has 45 s");

    let calls = h.stub.calls();
    assert_eq!(bearer(&calls[0]), bearer(&calls[1]));
}

#[tokio::test]
async fn a_token_with_30_seconds_or_less_is_never_used() {
    let stub = Stub::default();
    stub.token_lifetime.store(20, Ordering::SeqCst);
    let h = harness_with(stub).await;
    let error = h.token.token().await.unwrap_err();
    assert!(error.0.contains("expires in"), "{error}");
    assert_billing_unavailable(h.check().await.unwrap_err());
    assert!(h.stub.calls().is_empty());
}

#[tokio::test]
async fn a_token_for_another_audience_is_refused_before_it_is_sent() {
    let stub = Stub::default();
    *stub.token_aud.lock().unwrap() = Some(json!("zero-vault"));
    let h = harness_with(stub).await;

    let error = h.token.token().await.unwrap_err();
    assert!(error.0.contains("'zero-vault', not 'zpay'"), "{error}");
    assert_billing_unavailable(h.check().await.unwrap_err());
    assert!(h.stub.calls().is_empty());
}

#[tokio::test]
async fn zauth_refusing_the_sign_in_is_billing_unavailable() {
    let stub = Stub::default();
    stub.login_status.store(401, Ordering::SeqCst);
    let h = harness_with(stub).await;

    assert_billing_unavailable(h.check().await.unwrap_err());
    assert!(
        h.stub.calls().is_empty(),
        "zpay isn't called without a token"
    );
}

#[tokio::test]
async fn zauth_unreachable_is_billing_unavailable() {
    let h = harness().await;
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_url = format!("http://{}", closed.local_addr().unwrap());
    drop(closed);
    let http = reqwest::Client::new();
    let token = ServiceToken::zauth(
        http.clone(),
        ZauthSignIn::new(dead_url, machine_id()),
        Arc::new(FakeSigner),
    );
    let zpay = Zpay::new(http, &h.url, token);

    let error = billing::check_credits(&zpay, "user-1", 0, None, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("unreachable"), "{error}");
    assert_billing_unavailable(error);
    assert!(h.stub.calls().is_empty());
}

#[tokio::test]
async fn an_unconfigured_sign_in_is_billing_unavailable_without_calling_zpay() {
    let h = harness().await;
    let token = ServiceToken::unconfigured();
    assert!(!token.is_configured());
    let zpay = Zpay::new(reqwest::Client::new(), &h.url, token);

    let error = billing::check_credits(&zpay, "user-1", 0, None, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("ZAUTH_MACHINE_KEY"), "{error}");
    assert_billing_unavailable(error);
    assert!(h.stub.calls().is_empty());
}

#[tokio::test]
async fn invalidate_leaves_a_token_another_caller_already_replaced() {
    let h = harness().await;
    let first = h.token.token().await.unwrap();
    h.token.invalidate(&first).await;
    let second = h.token.token().await.unwrap();
    assert_ne!(first, second);

    // A late 401 for the first token must not drop the second.
    h.token.invalidate(&first).await;
    assert_eq!(h.token.token().await.unwrap(), second);
    assert_eq!(h.logins(), 2);
}

#[tokio::test]
async fn debug_never_shows_the_token() {
    let h = harness().await;
    let token = h.token.token().await.unwrap();
    for shown in [format!("{:?}", h.token), format!("{:?}", h.zpay)] {
        assert!(!shown.contains(&token), "{shown}");
        assert!(shown.contains(MACHINE_ID), "{shown}");
    }
}
