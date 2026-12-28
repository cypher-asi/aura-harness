//! The release CI published, as `POST /v1/cloud/images` leaves it: its
//! head and build receipt in the private Blob store, and its first capture
//! in boxd. Cloud hubs, static-roster runners and VM launches all read it.

use crate::cloud_hub::{build, SHA};
use crate::fake_blob::FakeBlob;
use aura_api::cloud_hubs::boxd::Capture;
use aura_api::cloud_hubs::fake::FakeBoxd;
use serde_json::json;

/// The published release's build id.
pub fn build_id() -> String {
    build()["build"].as_str().unwrap().to_string()
}

/// The capture of the release CI run `run` published.
pub fn capture(run: u64) -> Capture {
    Capture {
        id: format!("snapshot:{run}"),
        name: format!("aura-image-{run}-1"),
        version: 1,
    }
}

/// Publish the release with `sha256` and `build` as CI run `run` does.
pub fn publish(blob: &FakeBlob, boxd: &FakeBoxd, run: u64, sha256: &str, build: &str) {
    let capture = capture(run);
    let receipt = json!({
        "build": build, "commit": "c".repeat(40), "sha256": sha256, "snapshot": capture,
    });
    boxd.state().captures.insert(capture.id.clone(), capture);
    let mut kept = blob.kept.lock().unwrap();
    kept.objects.insert(
        "/cloud-images/v2/main.json".into(),
        json!({"run": run, "attempt": 1, "sha256": sha256})
            .to_string()
            .into_bytes(),
    );
    kept.objects.insert(
        format!("/cloud-images/v2/builds/{sha256}.json"),
        receipt.to_string().into_bytes(),
    );
}

/// Publish the release whose sha256 is [`SHA`], as run 1.
pub fn publish_main(blob: &FakeBlob, boxd: &FakeBoxd) {
    publish(blob, boxd, 1, SHA, &build_id());
}

/// Take every published release back out of the store.
pub fn unpublish(blob: &FakeBlob) {
    blob.kept.lock().unwrap().objects.clear();
}

#[tokio::test]
async fn unsigned_publisher_cannot_discover_staging_configuration() {
    use crate::support::{app, identity_at};
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    // No uploads or cloud configured. A signed publisher could distinguish
    // those states. An unsigned caller cannot even reach that check.
    let router = app(identity_at("https://example.invalid"), Default::default());
    let body = json!({
        "commit": "a".repeat(40), "build": "b".repeat(16),
        "sha256": "c".repeat(64), "run_id": "22", "attempt": "1"
    });
    let request = Request::post("/v1/cloud/images")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(!response.headers().contains_key("x-aura-image-stage"));
    assert!(!response.headers().contains_key("x-aura-image-reason"));
}
