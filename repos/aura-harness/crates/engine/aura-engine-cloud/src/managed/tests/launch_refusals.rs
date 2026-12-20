//! Refusals that carry a launch failure (`docs/cloud-boot/`, B2).
use super::*;

/// aura-api's refusals carry a launch failure beside the old code
/// (`docs/cloud-boot/`, B2): its message is shown, under the old code's
/// error kind, so retry rules stay as they were.
#[tokio::test]
async fn launch_failure_messages_replace_fixed_refusal_text() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    let refusal = |code: &str, message: &str| -> reqwest::Response {
        let body = json!({"error": {"code": code, "phase": "reserve", "next": "contact_support",
            "launch_code": "CAPACITY_EXHAUSTED", "message": message, "cleanup": {"state": "nothing"}}});
        axum::http::Response::builder()
            .status(403)
            .body(body.to_string())
            .unwrap()
            .into()
    };
    let said =
        "No cloud VM can be placed for this agent. Every cloud VM name of this account is in use.";
    let capacity = provider
        .decode::<Value>("bootstrap", refusal("VM_CAPACITY_EXHAUSTED", said), 4096)
        .await
        .unwrap_err();
    assert!(matches!(&capacity, CloudError::VmRefused { reason, .. } if reason == said));
    let newer = provider
        .decode::<Value>(
            "bootstrap",
            refusal("VM_SOMETHING_NEW", "A newer cause."),
            4096,
        )
        .await
        .unwrap_err();
    assert_eq!(
        newer.to_string(),
        "Cloud VM bootstrap refused (403). A newer cause."
    );
    let occupied = provider
        .decode::<Value>(
            "select",
            refusal("VM_SLOT_OCCUPIED", "VM `a` is not this launch's."),
            4096,
        )
        .await
        .unwrap_err();
    assert!(matches!(&occupied, CloudError::SlotOccupied(text) if text.contains("VM `a`")));
}

#[test]
fn only_launch_failures_are_explained() {
    let table = [
        (json!({"error": {"code": "X", "message": "PRIVATE"}}), None),
        (
            json!({"error": {"phase": "boot", "message": "PRIVATE"}}),
            None,
        ),
        (
            json!({"error": {"phase": "boot", "next": "retry", "message": "  "}}),
            None,
        ),
        (
            json!({"error": {"phase": "boot", "next": "retry", "message": "Line one\u{1b}[31m\nline two"}}),
            Some("Line one[31m\nline two".to_owned()),
        ),
    ];
    for (body, shown) in table {
        assert_eq!(model::explanation(&body), shown, "{body}");
    }
    let long = json!({"error": {"phase": "boot", "next": "retry", "message": "x".repeat(5000)}});
    assert_eq!(model::explanation(&long).unwrap().len(), 600);
}

#[test]
fn a_refusal_without_a_message_keeps_its_fixed_text() {
    let fixed = model::refusal("bootstrap", Some("VM_CLAIM_FAILED"), None);
    assert_eq!(
        fixed.to_string(),
        "Cloud VM bootstrap refused (403). Node claim failed. VM removed."
    );
    assert!(matches!(
        model::refusal("bootstrap", Some("VM_NEW"), None),
        CloudError::FleetDenied("bootstrap")
    ));
}
