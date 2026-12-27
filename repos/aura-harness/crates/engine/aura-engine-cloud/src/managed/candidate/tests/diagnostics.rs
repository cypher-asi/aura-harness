use super::*;

async fn diagnostic(provider: &ManagedProvider, status: u16, body: &str) -> String {
    let response = axum::http::Response::builder()
        .status(status)
        .body(body.to_owned())
        .unwrap();
    let trace = Uuid::new_v4();
    let error = provider
        .candidate_refusal(response.into(), trace, "probe")
        .await;
    assert!(!format!("{error} {error:?}").contains("PRIVATE"));
    let message = error.to_string();
    assert!(message.contains(&format!("HTTP {status}")));
    assert!(message.ends_with(&trace.simple().to_string()));
    message
}

#[tokio::test]
async fn only_known_status_code_pairs_select_advice() {
    let dir = tempfile::tempdir().unwrap();
    let provider = crate::managed::tests::provider(&dir);
    for (status, code) in [
        (403, "INSUFFICIENT_SCOPE"),
        (401, "HUB_GRANT_NOT_LIVE"),
        (401, "HUB_UNAUTHORIZED"),
        (409, "CLOUD_ORG_SHARED"),
        (409, "COORDINATOR_REFUSED"),
        (403, "FLEET_REFUSED"),
        (401, "UNAUTHORIZED"),
        (401, "FRESH_SIGN_IN_REQUIRED"),
        (503, "AUTH_UNAVAILABLE"),
        (503, "CLOUD_HUBS_UNAVAILABLE"),
        (503, "HUB_RELEASE_UNAVAILABLE"),
        (503, "DATABASE_UNAVAILABLE"),
        (500, "DATABASE_ERROR"),
    ] {
        let body = json!({"error":{"code":code,"message":"Bearer PRIVATE","next":"PRIVATE","details":{"token":"PRIVATE"}}}).to_string();
        assert!(diagnostic(&provider, status, &body).await.contains(code));
        let wrong_status = if status == 403 { 401 } else { 403 };
        assert!(diagnostic(&provider, wrong_status, &body)
            .await
            .contains("support"));
    }
}

#[tokio::test]
async fn malformed_and_unknown_refusals_do_not_select_a_check() {
    let dir = tempfile::tempdir().unwrap();
    let provider = crate::managed::tests::provider(&dir);
    for body in [
        "PRIVATE", r#"{"error":{"code":"FLEET_REFUSED"}"#,
        r#"{"error":{"code":"PRIVATE","reason":"capacity"}}"#,
        r#"{"error":{"code":["FLEET_REFUSED"]}}"#,
        r#"{"error":{"code":"PRIVATE","code":"FLEET_REFUSED"}}"#,
        r#"{"error":{"code":"FLEET_REFUSED","reason":"PRIVATE"}}"#,
        r#"{"error":{"code":"FLEET_REFUSED","reason":"capacity","reason":"session"}}"#,
        &json!({"error":{"code":"FLEET_REFUSED","reason":"capacity","message":"PRIVATE".repeat(600)}}).to_string(),
    ] {
        let message = diagnostic(&provider,403,body).await;
        assert!(message.contains("unrecognized") || message.contains("without a recognized check"));
        assert!(diagnostic(&provider,502,body).await.contains("support"));
    }
}

#[tokio::test]
async fn prepare_failure_uses_the_sent_trace_not_server_text() {
    for (status, body, expected) in [
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"partial_allocation"}}"#,
            "Do not retry",
        ),
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"enrollment"}}"#,
            "runner enrollment",
        ),
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"capacity","message":"PRIVATE","trace":"PRIVATE"}}"#,
            "eligible runner slot",
        ),
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"github_link"}}"#,
            "linked GitHub",
        ),
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"grant_missing","message":"PRIVATE"}}"#,
            "no enabled runner grant",
        ),
        (
            403,
            r#"{"error":{"code":"FLEET_REFUSED","reason":"boxd_permission"}}"#,
            "Boxd denied",
        ),
        (502, "PRIVATE", "support"),
        (200, "PRIVATE", "unverifiable"),
    ] {
        check_prepare_failure(status, body, expected).await;
    }
}

async fn check_prepare_failure(status: u16, body: &'static str, expected: &str) {
    let (send, mut calls) = unbounded_channel();
    let app = Router::new().route(
        "/v1/cloud/fleet/runner/managed",
        post(move |headers: HeaderMap| async move {
            send.send(headers["x-aura-runner-trace"].to_str().unwrap().to_owned())
                .unwrap();
            (axum::http::StatusCode::from_u16(status).unwrap(), body)
        }),
    );
    let origin = crate::managed::fixture::serve(app);
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(runner_fixture(&dir, &origin));
    let error = ManagedCandidate::open(
        &provider,
        &Owner::from_subject("test").unwrap(),
        "o/r",
        12,
        "main",
        None,
    )
    .await
    .err()
    .unwrap();
    let trace = calls.try_recv().unwrap();
    assert!(lower_hex(&trace, 32));
    assert!(error.to_string().ends_with(&trace));
    assert!(error.to_string().contains("prepare"));
    assert!(error.to_string().contains(expected), "{error}");
    assert!(!format!("{error:?}").contains("PRIVATE"));
    assert!(calls.is_empty());
}

#[tokio::test]
async fn probe_rejects_unready_or_foreign_replies_with_a_safe_specific_reason() {
    let mut api = Stub::new();
    let lease = lease();
    for (path, value, why) in [
        ("/process_id", json!("PRIVATE"), "identity"),
        ("/identity_id", json!("PRIVATE"), "account"),
        ("/lease", Value::Null, "no active lease"),
        ("/lease/epoch", json!(0), "epoch"),
        ("/result", json!("PRIVATE"), "queue page"),
        ("/result/repository_id", json!(88), "queue page"),
        ("/result/owner", json!("PRIVATE"), "queue page"),
        ("/repository_id", json!("PRIVATE"), "unreadable"),
        ("/result/drained", json!(true), "drained"),
    ] {
        let mut receipt = reply(Some(&lease), page());
        receipt["result"]["drained"] = json!(false);
        *receipt.pointer_mut(path).unwrap() = value;
        api.replies.send(receipt).unwrap();
        let error = api.open(Some(&lease)).await.err().unwrap().to_string();
        let (_, request, trace) = api.calls.try_recv().unwrap();
        assert_eq!(request["action"], "probe");
        assert!(error.contains(why) && error.ends_with(&trace), "{error}");
        assert!(!error.contains("PRIVATE"));
        assert!(api.calls.is_empty());
    }
}
