//! Refusals of the kept `/vms` actions keep their old code and carry a
//! launch failure beside it where the stage has one (B2).
use super::explain::explain;
use super::*;
use aura_launch::wire::{Code, Next, Phase};

const VM: &str = "aura-vm-0123456789abcdef0123456789abcdef";

/// Each stage a kept action can refuse at with a failure, and the phase,
/// code and next action it names.
const STAGES: [(&str, Phase, Code, Next); 7] = [
    (
        "github_link_missing",
        Phase::Authorize,
        Code::AccessDenied,
        Next::AskAdmin,
    ),
    (
        "writer_denied",
        Phase::Authorize,
        Code::AccessDenied,
        Next::AskAdmin,
    ),
    (
        "writer_lookup",
        Phase::Authorize,
        Code::AccessUnavailable,
        Next::Retry,
    ),
    (
        "github_link_lookup",
        Phase::Authorize,
        Code::AccessUnavailable,
        Next::Retry,
    ),
    (
        "github_configuration",
        Phase::Authorize,
        Code::AccessUnavailable,
        Next::Retry,
    ),
    (
        "reservation_occupied",
        Phase::Reserve,
        Code::SlotConflict,
        Next::ContactSupport,
    ),
    (
        "model_access",
        Phase::FirstTurn,
        Code::ModelAccess,
        Next::Retry,
    ),
];

#[test]
fn kept_stages_map_to_their_failures() {
    for (stage, phase, code, next) in STAGES {
        let failure = explain(stage, Some(VM)).unwrap_or_else(|| panic!("{stage}"));
        assert_eq!(
            (failure.phase, &failure.code, failure.next),
            (phase, &code, next),
            "{stage}"
        );
        assert!(!failure.message.is_empty(), "{stage}");
    }
    let occupied = explain("reservation_occupied", Some(VM)).unwrap();
    assert!(occupied.message.contains(VM), "{}", occupied.message);
}

#[test]
fn other_stages_add_nothing() {
    for stage in [
        "freshness",
        "configuration",
        "account_lookup",
        "reservation_lookup",
        "lifecycle_name",
        "current_instance",
        "instance_missing",
        "lifecycle_operation",
        "plan_cleanup",
        "reservation_release",
    ] {
        assert!(explain(stage, Some(VM)).is_none(), "{stage}");
    }
    // A machine stage with no known machine has nothing safe to name.
    assert!(explain("reservation_occupied", None).is_none());
}

#[tokio::test]
async fn refusal_keeps_the_old_code_and_adds_the_failure() {
    let diagnostic = Diagnostic {
        stage: "writer_denied",
        vm: None,
    };
    let response = diagnostic.refusal(Error::Fleet, Some("r1")).unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::FORBIDDEN);
    let body = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"]["code"], "VM_ACCESS_DENIED");
    assert_eq!(body["error"]["launch_code"], "ACCESS_DENIED");
    assert_eq!(body["error"]["request_id"], "r1");
    let unexplained = Diagnostic {
        stage: "account_lookup",
        ..diagnostic
    };
    assert!(matches!(
        unexplained.refusal(Error::Fleet, None),
        Err(Error::Fleet)
    ));
    assert!(matches!(
        unexplained.refusal(Error::NotFresh, None),
        Err(Error::NotFresh)
    ));
}
