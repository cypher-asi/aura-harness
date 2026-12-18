//! The disposable task's replies and run failures.

use super::*;
use axum::{
    routing::{delete, get, post},
    Json, Router,
};
use serde_json::{json, Value};

const PROCESS: &str = "31a21f7c-8970-43da-b711-a68abf635946";
const RUN: &str = "66cd060a-98c7-4966-a989-1b49c74e442a";

/// A node whose disposable task's run never ends.
async fn endless_node() -> NodeClient {
    let run = json!({"run_id": RUN, "process_id": PROCESS, "status": "running"});
    let (triggered, polled) = (run.clone(), run);
    let app = Router::new()
        .route(
            "/v1/processes",
            post(|Json(mut body): Json<Value>| async move {
                body["id"] = json!(PROCESS);
                Json(json!({"ok": true, "process": body}))
            }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/trigger"),
            post(|| async move { Json(json!({"ok": true, "run": triggered})) }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}/runs"),
            get(|| async move { Json(json!({"ok": true, "runs": [polled]})) }),
        )
        .route(
            &format!("/v1/processes/{PROCESS}"),
            delete(|| async { Json(json!({"ok": true})) }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    NodeClient::new("aura-vm-1", base, BoxdToken::new("node-token"))
}

#[tokio::test]
async fn a_run_past_its_limit_is_model_access_timed_out() {
    let node = endless_node().await;
    let error = verify(&node, None, None, Duration::from_millis(1500))
        .await
        .unwrap_err();
    let CloudError::Launch(failure) = &error else {
        panic!("not a launch failure: {error:?}");
    };
    assert_eq!(failure.code, aura_launch::wire::Code::ModelAccess);
    assert_eq!(failure.next, aura_launch::wire::Next::Retry);
    assert!(
        failure.message.contains("did not answer in time"),
        "{error}"
    );
}

#[test]
fn only_the_disabled_task_created_for_this_probe_matches() -> Result<(), serde_json::Error> {
    let mut response: ProcessReply = serde_json::from_value(json!({
        "ok": true, "process": {
            "id": "3768c5de-aa2e-4175-8168-60e801f8c684", "name": "readiness-a",
            "enabled": false, "prompt": PROMPT
        }
    }))?;
    assert!(response.matches("readiness-a", None));
    assert!(!response.matches("readiness-b", None));
    assert!(!response.matches("readiness-a", Some("chatgpt/gpt-5")));
    response.process.config = Some(json!({"model":"chatgpt/gpt-5"}));
    assert!(response.matches("readiness-a", Some("chatgpt/gpt-5")));
    assert!(!response.matches("readiness-a", Some("gpt-5")));
    response.process.enabled = true;
    assert!(!response.matches("readiness-a", None));
    response.process.enabled = false;
    response.ok = false;
    assert!(!response.matches("readiness-a", None));
    Ok(())
}

#[test]
fn only_the_triggered_run_can_supply_status_or_error() -> Result<(), serde_json::Error> {
    use aura_store_db::ProcessRunStatus::Running;
    let process = uuid::Uuid::new_v4();
    let run = uuid::Uuid::new_v4();
    let unrelated = uuid::Uuid::new_v4();
    let mut page: History = serde_json::from_value(json!({
        "ok": true,
        "runs": [
            {"process_id":process, "run_id":unrelated, "status":"success"},
            {"process_id":unrelated, "run_id":run, "status":"success"},
            {"process_id":process, "run_id":unrelated, "status":"failure",
             "error":"unauthorized: PRIVATE"},
            {"process_id":unrelated, "run_id":run, "status":"failure",
             "error":"limit_reached: PRIVATE"}
        ]
    }))?;
    assert!(page.matching_run(process, run).is_none());
    page.runs.push(Run {
        process_id: process,
        run_id: run,
        status: Running,
        error: None,
    });
    let matched = page.matching_run(process, run);
    assert_eq!(matched.map(|record| record.status), Some(Running));
    assert!(matched.is_some_and(|record| record.error.is_none()));
    page.ok = false;
    assert!(page.matching_run(process, run).is_none());
    Ok(())
}

#[test]
fn terminal_codes_report_only_a_model_reason_or_a_fixed_node_message() {
    use ModelAccessReason as Reason;
    use RunFailure::{Model, Node};
    for (code, expected) in [
        ("unauthorized", Model(Reason::Denied)),
        ("insufficient_credits", Model(Reason::NoCredits)),
        ("limit_reached", Model(Reason::UsageLimit)),
        ("rate_limit", Model(Reason::RateLimit)),
        ("missing_model", Model(Reason::NoModel)),
        ("llm_error", Model(Reason::CallFailed)),
        ("output_limit", Model(Reason::OutputLimit)),
        (
            "disk_full",
            Node("disposable task failed: insufficient disk space on the node"),
        ),
        (
            "kernel_error",
            Node("disposable task failed: node kernel error"),
        ),
        (
            "turn_error",
            Node("disposable task failed: node could not process the turn"),
        ),
        (
            "internal_error",
            Node("disposable task failed: internal node error"),
        ),
    ] {
        let raw = format!("{code}: PRIVATE Bearer fleet-token\nunauthorized: other");
        assert_eq!(run_failure(Some(&raw)), expected, "{code}");
    }
}

#[test]
fn absent_unknown_or_malformed_errors_do_not_suggest_a_cause() {
    for error in [
        None,
        Some(""),
        Some("PRIVATE Bearer fleet-token: unauthorized: details"),
        Some("unauthorized_extra: PRIVATE"),
        Some("unauthorized:PRIVATE"),
        Some("unauthorized"),
        Some("401: PRIVATE"),
        Some("run ended before completing a turn"),
    ] {
        assert_eq!(
            run_failure(error),
            RunFailure::Node("disposable task failed")
        );
    }
}

#[test]
fn generic_health_replies_and_non_uuid_resource_paths_are_not_task_receipts() {
    for value in [
        json!({"ok":true}),
        json!({"ok":true,"process":{
            "id":"../another-task", "enabled":false, "prompt":PROMPT, "name":"readiness-a"
        }}),
    ] {
        assert!(serde_json::from_value::<ProcessReply>(value).is_err());
    }
}
