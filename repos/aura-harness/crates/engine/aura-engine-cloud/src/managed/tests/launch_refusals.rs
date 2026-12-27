//! Legacy VM refusals can carry a more specific launch code.
use super::*;

#[tokio::test]
async fn only_known_codes_and_server_shaped_ids_reach_callers() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    let id = "0123456789abcdef0123456789abcdef";
    for (code, cause, request, expected) in [
        (
            "VM_CAPACITY_EXHAUSTED",
            "CAPACITY_EXHAUSTED",
            id,
            "VM_CAPACITY_EXHAUSTED / CAPACITY_EXHAUSTED",
        ),
        (
            "VM_SLOT_OCCUPIED",
            "SLOT_CONFLICT",
            id,
            "VM_SLOT_OCCUPIED / SLOT_CONFLICT",
        ),
        (
            "VM_CLAIM_FAILED",
            "PRIVATE",
            "PRIVATE",
            "Node claim failed. VM removed.",
        ),
        (
            "FLEET_REFUSED",
            "SERVICE_NOT_READY",
            id,
            "FLEET_REFUSED / SERVICE_NOT_READY",
        ),
        (
            "PRIVATE",
            "PRIVATE",
            "PRIVATE",
            "The service did not specify why",
        ),
    ] {
        let err = provider
            .decode::<Value>("bootstrap", refusal(code, cause, request), 4096)
            .await
            .unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
        assert_eq!(err.to_string().contains(id), request == id);
        assert!(!format!("{err:?} {err}").contains("PRIVATE"));
        assert_eq!(
            matches!(err, CloudError::SlotOccupied(_)),
            code == "VM_SLOT_OCCUPIED"
        );
    }
}

fn refusal(code: &str, cause: &str, request: &str) -> reqwest::Response {
    let body = json!({"error":{"code":code,"launch_code":cause,"request_id":request,
             "phase":"reserve","next":"contact_support","message":"PRIVATE Bearer fleet-token"}});
    axum::http::Response::builder()
        .status(403)
        .body(body.to_string())
        .unwrap()
        .into()
}
