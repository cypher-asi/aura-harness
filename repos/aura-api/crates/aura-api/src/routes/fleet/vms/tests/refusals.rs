//! Old `/vms` refusals carry a launch failure beside their old code (B2).
use super::explain::explain;
use super::*;
use aura_launch::wire::{CleanupState, Code, Next, Phase};

const VM: &str = "aura-vm-0123456789abcdef0123456789abcdef";

/// Each launch stage, and the phase, code and next action it now names.
const STAGES: [(&str, Phase, Code, Next); 22] = [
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
        "owner_mismatch",
        Phase::Reserve,
        Code::RequestInvalid,
        Next::UpdateApp,
    ),
    (
        "slot_validation",
        Phase::Reserve,
        Code::RequestInvalid,
        Next::UpdateApp,
    ),
    (
        "digest_mismatch",
        Phase::Preflight,
        Code::ServiceNotReady,
        Next::Retry,
    ),
    (
        "capacity",
        Phase::Reserve,
        Code::CapacityExhausted,
        Next::ContactSupport,
    ),
    (
        "member_placed",
        Phase::Reserve,
        Code::MemberAlreadyPlaced,
        Next::None,
    ),
    (
        "namesake_exists",
        Phase::Reserve,
        Code::SlotConflict,
        Next::ContactSupport,
    ),
    (
        "reservation_occupied",
        Phase::Reserve,
        Code::SlotConflict,
        Next::ContactSupport,
    ),
    (
        "namesake_lookup",
        Phase::Reserve,
        Code::ProviderUnavailable,
        Next::Retry,
    ),
    (
        "plan_validation",
        Phase::Plans,
        Code::PlanSetupFailed,
        Next::SignIn,
    ),
    (
        "plan_attachment",
        Phase::Plans,
        Code::PlanSetupFailed,
        Next::Retry,
    ),
    (
        "restore",
        Phase::Create,
        Code::ProviderRefused,
        Next::ContactSupport,
    ),
    (
        "running_timeout",
        Phase::Boot,
        Code::BootTimeout,
        Next::Retry,
    ),
    (
        "domain",
        Phase::Boot,
        Code::SlotConflict,
        Next::ContactSupport,
    ),
    (
        "node_start",
        Phase::Node,
        Code::NodeStartFailed,
        Next::Retry,
    ),
    (
        "claim",
        Phase::Claim,
        Code::ClaimRejected,
        Next::ContactSupport,
    ),
    (
        "plan_claim",
        Phase::Claim,
        Code::ClaimRejected,
        Next::ContactSupport,
    ),
    ("proxy_port", Phase::Secure, Code::SecureFailed, Next::Retry),
    ("retain", Phase::Secure, Code::SecureFailed, Next::Retry),
    (
        "model_access",
        Phase::FirstTurn,
        Code::ModelAccess,
        Next::Retry,
    ),
];

#[test]
fn launch_stages_map_to_the_new_codes() {
    for (stage, phase, code, next) in STAGES {
        let failure = explain(stage, "none", Some(VM)).unwrap_or_else(|| panic!("{stage}"));
        assert_eq!(
            (failure.phase, &failure.code, failure.next),
            (phase, &code, next),
            "{stage}"
        );
        assert_eq!(failure.cleanup, CleanupState::Nothing, "{stage}");
        assert!(!failure.message.is_empty(), "{stage}");
    }
}

#[test]
fn machine_stages_name_the_machine() {
    for stage in ["namesake_exists", "running_timeout", "claim", "retain"] {
        let failure = explain(stage, "none", Some(VM)).unwrap();
        assert!(failure.message.contains(VM), "{stage}: {}", failure.message);
    }
}

#[test]
fn stages_outside_launch_add_nothing() {
    for stage in [
        "account_lookup",
        "lifecycle_name",
        "configuration",
        "generation",
    ] {
        assert!(explain(stage, "none", Some(VM)).is_none(), "{stage}");
    }
    // A machine stage with no known machine has nothing safe to name.
    assert!(explain("claim", "none", None).is_none());
}

#[test]
fn rollback_outcomes_become_cleanup_states() {
    let done = explain("claim", "destroy_confirmed", Some(VM)).unwrap();
    assert_eq!(done.cleanup, CleanupState::Done);
    assert_eq!(done.next, Next::ContactSupport);
    let table = [
        ("create_uncertain", format!("VM `{VM}` still exists")),
        ("destroy_uncertain", format!("VM `{VM}` still exists")),
        (
            "plan_cleanup_uncertain",
            "plan secret not yet removed".to_owned(),
        ),
        (
            "release_uncertain",
            "reservation not yet released".to_owned(),
        ),
    ];
    for (cleanup, remaining) in table {
        let failure = explain("retain", cleanup, Some(VM)).unwrap();
        assert_eq!(
            failure.code,
            Code::SecureFailed,
            "the cause stays the headline"
        );
        assert_eq!(
            failure.cleanup,
            CleanupState::Pending {
                remaining: vec![remaining]
            },
            "{cleanup}"
        );
        assert_eq!(failure.next, Next::ContactSupport, "{cleanup}");
    }
}

#[tokio::test]
async fn refusal_keeps_the_originating_code_and_log_id() {
    use axum::http::StatusCode;
    for (stage, error, status, code) in [
        (
            "capacity",
            Error::Fleet,
            StatusCode::FORBIDDEN,
            "VM_CAPACITY_EXHAUSTED",
        ),
        (
            "account_lookup",
            Error::Fleet,
            StatusCode::FORBIDDEN,
            "FLEET_REFUSED",
        ),
        (
            "freshness",
            Error::NotFresh,
            StatusCode::UNAUTHORIZED,
            "FRESH_SIGN_IN_REQUIRED",
        ),
        (
            "image_selection",
            Error::NoRelease,
            StatusCode::SERVICE_UNAVAILABLE,
            "HUB_RELEASE_UNAVAILABLE",
        ),
    ] {
        let diagnostic = Diagnostic {
            stage,
            ..Diagnostic::default()
        };
        let log = diagnostics::RequestLog::start(&Request::Select { agent: None });
        let response = diagnostic.refusal(error, log.id());
        assert_eq!(response.status(), status);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["request_id"], log.id().unwrap());
        if stage == "capacity" {
            assert_eq!(body["error"]["launch_code"], "CAPACITY_EXHAUSTED");
        }
    }
}
