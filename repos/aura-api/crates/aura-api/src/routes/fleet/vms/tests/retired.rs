//! The retired one-request launch actions: whatever an old client sends
//! with them, they parse, and answer 410 `UPDATE_APP`.
use super::*;
use axum::http::{header, StatusCode};

/// What old clients sent for each retired action, and some they never did.
fn old_requests() -> Vec<Value> {
    let name = owner().name;
    let plan = json!({"provider":"chatgpt","access_token":"synthetic","account_id":"a"});
    vec![
        json!({"action":"select"}),
        json!({"action":"select","agent":"a".repeat(64)}),
        json!({"action":"diagnose"}),
        json!({"action":"diagnose","name":name}),
        json!({"action":"bootstrap","name":name,"agent":"a".repeat(64),"owner":"0123abcd",
            "install":"desktop","sha256":"c".repeat(64),"plan":plan}),
        json!({"action":"bootstrap","name":name,"agent":"a".repeat(64),"owner":"0123abcd",
            "install":"desktop","sha256":"c".repeat(64),"plan":null}),
        json!({"action":"bootstrap","name":7,"plan":"unexpected","later":[1,2]}),
        json!({"action":"cancel","name":name,"generation":generation()}),
        json!({"action":"cancel"}),
    ]
}

#[test]
fn retired_actions_parse_whatever_they_carry() {
    for body in old_requests() {
        let request: Request =
            serde_json::from_value(body.clone()).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert!(request.is_retired(), "{body}");
    }
}

#[test]
fn kept_actions_still_refuse_unknown_fields() {
    for body in [
        json!({"action":"get","name":"x","agent":"a"}),
        json!({"action":"destroy","name":"x","generation":"g"}),
        json!({"action":"list"}),
        json!({"action":"launch"}),
        json!({"name":"x"}),
    ] {
        assert!(
            serde_json::from_value::<Request>(body.clone()).is_err(),
            "{body}"
        );
    }
    let kept: Request = serde_json::from_value(json!({"action":"wake","name":"x"})).unwrap();
    assert!(!kept.is_retired());
}

#[tokio::test]
async fn retired_answer_is_gone_with_update_app() {
    let request: Request = serde_json::from_value(json!({"action":"select"})).unwrap();
    let log = diagnostics::RequestLog::start(&request);
    let id = log.id().unwrap().to_owned();
    let response = log.retired();
    assert_eq!(response.status(), StatusCode::GONE);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    let body = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    let error = &body["error"];
    assert_eq!(error["code"], "UPDATE_APP");
    assert_eq!(error["next"], "update_app");
    assert_eq!(error["phase"], "reserve");
    assert_eq!(error["request_id"], id);
    assert!(error["message"].as_str().is_some_and(|m| !m.is_empty()));
}
