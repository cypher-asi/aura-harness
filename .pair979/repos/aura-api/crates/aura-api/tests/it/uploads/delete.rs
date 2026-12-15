//! `DELETE /v1/uploads/{upload_id}/{name}`: only the caller's own upload,
//! and safe to repeat.

use super::{app, code, path, send, working, ID, PNG};
use crate::fake_blob::{FakeBlob, Mode, TOKEN};
use crate::support::{GOOD_TOKEN, OTHER_TOKEN, USER};
use axum::http::{header, StatusCode};
use sha2::{Digest, Sha256};
use std::time::Duration;

fn png() -> (&'static str, Vec<u8>) {
    ("image/png", PNG.to_vec())
}

#[tokio::test]
async fn an_upload_is_deleted_and_then_gone() {
    let (app, blob) = working().await;
    let put = send(&app, "PUT", &path("a.png"), Some(GOOD_TOKEN), Some(png())).await;
    assert_eq!(put.0, StatusCode::CREATED);

    let (status, headers, body) =
        send(&app, "DELETE", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(body.is_empty());
    let owner = &hex::encode(Sha256::digest(USER.as_bytes()))[..32];
    assert_eq!(
        blob.kept.lock().unwrap().deleted,
        [format!("/uploads/{owner}/{ID}/a.png")]
    );

    let (status, _, body) = send(&app, "GET", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code(&body), "NOT_FOUND");

    // Again, after it is gone: still 204, so a retry is safe.
    let again = send(&app, "DELETE", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(again.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn another_user_s_delete_leaves_the_upload() {
    let (app, blob) = working().await;
    let put = send(&app, "PUT", &path("a.png"), Some(GOOD_TOKEN), Some(png())).await;
    assert_eq!(put.0, StatusCode::CREATED);

    let other = send(&app, "DELETE", &path("a.png"), Some(OTHER_TOKEN), None).await;
    assert_eq!(other.0, StatusCode::NO_CONTENT);
    let owner = &hex::encode(Sha256::digest(USER.as_bytes()))[..32];
    assert!(blob
        .kept
        .lock()
        .unwrap()
        .deleted
        .iter()
        .all(|deleted| !deleted.contains(owner)));

    let (status, _, body) = send(&app, "GET", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, PNG);
}

#[tokio::test]
async fn a_delete_without_a_sign_in_reaches_nothing() {
    let (app, blob) = working().await;
    for token in [None, Some("wrong-token")] {
        let (status, _, body) = send(&app, "DELETE", &path("a.png"), token, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&body), "UNAUTHORIZED");
    }
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
}

#[tokio::test]
async fn a_bad_path_or_no_store_is_refused_before_blob() {
    let (app, blob) = working().await;
    let bad = send(
        &app,
        "DELETE",
        "/v1/uploads/NOT-HEX/a.png",
        Some(GOOD_TOKEN),
        None,
    )
    .await;
    assert_eq!(bad.0, StatusCode::BAD_REQUEST);
    assert_eq!(code(&bad.2), "INVALID_UPLOAD");
    assert_eq!(blob.kept.lock().unwrap().requests, 0);

    let unconfigured = super::app_without_blob().await;
    let (status, _, body) = send(
        &unconfigured,
        "DELETE",
        &path("a.png"),
        Some(GOOD_TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "UPLOADS_UNAVAILABLE");
}

#[tokio::test]
async fn a_failing_delete_is_a_bad_gateway_that_names_no_token() {
    let blob = FakeBlob::start(Mode::Works).await;
    let app = app(Some(blob.store(Duration::from_secs(5)))).await;
    blob.kept.lock().unwrap().fail_deletes = true;

    let (status, _, body) = send(&app, "DELETE", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(code(&body), "BLOB_ERROR");
    assert!(!String::from_utf8_lossy(&body).contains(TOKEN));
}
