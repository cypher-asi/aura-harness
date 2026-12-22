//! The error contract of the managed path: an error says who stopped the
//! request, and never names a party that did not.
//!
//! One bad node build once read as "boxd sign-in failed: Managed model
//! access paused: Cloud VM model refused (403)". These tests hold what
//! replaced it: the Aura API's refusal reaches the user as the API wrote
//! it, and this crate's own managed errors name the API or this app.

use super::*;
use crate::error::ApiFault;
use aura_launch::wire::{LaunchFailure, Party};

/// What only boxd may be said to do.
const BLAMES_BOXD: [&str; 5] = [
    "boxd refused",
    "boxd did not",
    "boxd could not",
    "boxd sign-in",
    "boxd model",
];

/// `error` names a party, leads with the stage and where it stopped, and
/// blames boxd only when boxd stopped it.
fn assert_names_its_party(error: &CloudError) -> Party {
    let party = error
        .party()
        .unwrap_or_else(|| panic!("{error:?} names no party"));
    assert!(Party::NAMED.contains(&party), "{error:?}");
    let text = error.to_string();
    let place = party.place().unwrap();
    assert!(
        text.starts_with("Cloud ") && text.contains(&format!(" failed {place}: ")),
        "{text}"
    );
    if BLAMES_BOXD.iter().any(|blame| text.contains(blame)) {
        assert_eq!(party, Party::Boxd, "{text}");
    }
    for stale in ["sign-in failed", "access paused", "Refresh and retry", ".."] {
        assert!(!text.contains(stale), "{stale:?} in {text}");
    }
    party
}

#[test]
fn every_managed_error_names_who_stopped_the_request() {
    let faults = [
        ApiFault::Status(500),
        ApiFault::Status(503),
        ApiFault::TimedOut(TIMEOUT),
        ApiFault::Unreachable,
        ApiFault::Unreadable,
    ];
    for fault in faults {
        let error = CloudError::Api { op: "model", fault };
        assert_eq!(assert_names_its_party(&error), Party::Api);
    }
    for error in [unsupported("exec"), signed_out("No ZID session.")] {
        assert_eq!(assert_names_its_party(&error), Party::App);
    }
    // Whatever the API can answer a launch with is shown as it wrote it.
    for failure in aura_launch::fixtures::failures() {
        let party = failure.party();
        let error = CloudError::Launch(Box::new(failure));
        assert_eq!(assert_names_its_party(&error), party);
    }
}

/// The body aura-api answers a refused model selection with.
fn model_refusal(party: &str, message: &str) -> reqwest::Response {
    let body = json!({"error": {"code": "VM_MODEL_DENIED", "launch_code": "MODEL_ACCESS",
        "phase": "first_turn", "next": "none", "party": party, "message": message,
        "cleanup": {"state": "nothing"}, "launch": null, "retry_after": null,
        "request_id": "532a0a1ac4da94ffc85703cab6546f5b"}});
    axum::http::Response::builder()
        .status(403)
        .body(body.to_string())
        .unwrap()
        .into()
}

#[tokio::test]
async fn a_refused_model_selection_is_shown_as_the_api_wrote_it() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    let said = "The node on VM `aura-vm-0123456789abcdef0123456789abcdef-21` is a build from \
                before model selection: its `aura node claim` has no `--model-only`. Nothing \
                changed on the VM. This machine needs replacing: start this member on a new VM.";
    let error = provider
        .decode::<Value>("model", model_refusal("node", said), 4096)
        .await
        .unwrap_err();
    let CloudError::Launch(failure) = &error else {
        panic!("{error:?}")
    };
    assert_eq!(failure.code, aura_launch::wire::Code::ModelAccess);
    assert_eq!(assert_names_its_party(&error), Party::Node);
    assert_eq!(
        error.to_string(),
        format!(
            "Cloud model selection failed on the node: {said} (request \
             532a0a1ac4da94ffc85703cab6546f5b)"
        )
    );
}

#[tokio::test]
async fn a_refusal_from_an_older_api_names_no_party_it_was_not_told() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    // Before parties: the body has none, and none is guessed for a model
    // request, which any of them can stop.
    let body = json!({"error": {"code": "VM_MODEL_DENIED", "launch_code": "MODEL_ACCESS",
        "phase": "first_turn", "next": "retry", "message": "Could not verify the plan."}});
    let response: reqwest::Response = axum::http::Response::builder()
        .status(403)
        .body(body.to_string())
        .unwrap()
        .into();
    let error = provider
        .decode::<Value>("model", response, 4096)
        .await
        .unwrap_err();
    let failure: &LaunchFailure = match &error {
        CloudError::Launch(failure) => failure,
        other => panic!("{other:?}"),
    };
    assert_eq!(failure.party(), Party::Unknown);
    assert_eq!(error.party(), None);
    assert_eq!(
        error.to_string(),
        "Cloud model selection failed: Could not verify the plan. Try again."
    );
    // A body that is no launch failure keeps the fixed text and its kind.
    let bare = json!({"error": {"code": "VM_MODEL_DENIED", "message": "PRIVATE"}});
    let response: reqwest::Response = axum::http::Response::builder()
        .status(403)
        .body(bare.to_string())
        .unwrap()
        .into();
    let error = provider
        .decode::<Value>("model", response, 4096)
        .await
        .unwrap_err();
    assert!(matches!(error, CloudError::VmRefused { .. }), "{error:?}");
    assert!(!error.to_string().contains("PRIVATE"));
}
