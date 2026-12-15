//! `/v1/media/{media_id}/{name}`: generated media kept as parts plus a
//! manifest, against the stub zauth and a fake private Blob store.

use crate::fake_blob::{FakeBlob, Mode};
use crate::support::{
    app_with_uploads, sign_raw, StubZauth, GOOD_CLAIMS, GOOD_HEADER, GOOD_TOKEN, OTHER_TOKEN, USER,
    ZAUTH_SEED,
};
use aura_api::media::PART_BYTES;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const ID: &str = "1764590000000-a1b2c3";
const MEDIA: &str = "/v1/media/1764590000000-a1b2c3/clip.mp4";

async fn working() -> (Router, FakeBlob) {
    let blob = FakeBlob::start(Mode::Works).await;
    let zauth = StubZauth::start().await;
    let app = app_with_uploads(
        zauth.identity(),
        Arc::default(),
        Some(blob.store(Duration::from_secs(5))),
    );
    (app, blob)
}

/// The answer to `method uri` with `token` and `body`: its status and body.
async fn send(
    app: &Router,
    (method, uri): (&str, &str),
    token: Option<&str>,
    body: Option<Vec<u8>>,
) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(bytes) => {
            request = request.header(header::CONTENT_LENGTH, bytes.len());
            Body::from(bytes)
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 32 << 20)
        .await
        .unwrap();
    (status, bytes.to_vec())
}

fn code(body: &[u8]) -> String {
    let json: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    json["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn part(n: u32) -> String {
    format!("{MEDIA}/parts/{n}")
}

/// A clip a little over two parts long, with a recognisable pattern.
fn clip() -> Vec<u8> {
    (0..PART_BYTES * 2 + 1000)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect()
}

fn manifest_for(bytes: &[u8]) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "bytes": bytes.len(),
        "content_type": "video/mp4",
        "sha256": hex::encode(Sha256::digest(bytes)),
    }))
    .unwrap()
}

/// Send `bytes` as parts, then complete it.
async fn upload(app: &Router, bytes: &[u8]) {
    for (n, chunk) in (0u32..).zip(bytes.chunks(PART_BYTES)) {
        let (status, body) = send(
            app,
            ("PUT", &part(n)),
            Some(GOOD_TOKEN),
            Some(chunk.to_vec()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "part {n}: {}", code(&body));
        let receipt: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(receipt["part"], n);
        assert_eq!(receipt["bytes"], chunk.len());
        assert_eq!(receipt["sha256"], hex::encode(Sha256::digest(chunk)));
    }
    let (status, body) = send(
        app,
        ("PUT", MEDIA),
        Some(GOOD_TOKEN),
        Some(manifest_for(bytes)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{}", code(&body));
}

#[tokio::test]
async fn a_clip_over_the_request_limit_round_trips_in_parts() {
    let (app, blob) = working().await;
    let bytes = clip();
    upload(&app, &bytes).await;

    let (status, body) = send(&app, ("GET", MEDIA), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    let manifest: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(manifest["bytes"], bytes.len());
    assert_eq!(manifest["parts"], 3);
    assert_eq!(manifest["part_bytes"], PART_BYTES);
    assert_eq!(manifest["content_type"], "video/mp4");

    let mut read = Vec::new();
    for n in 0..3 {
        let (status, body) = send(&app, ("GET", &part(n)), Some(GOOD_TOKEN), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.len() <= PART_BYTES);
        read.extend(body);
    }
    assert_eq!(read, bytes);
    assert_eq!(manifest["sha256"], hex::encode(Sha256::digest(&read)));

    let owner = &hex::encode(Sha256::digest(USER.as_bytes()))[..32];
    let kept = blob.kept.lock().unwrap();
    assert_eq!(
        kept.pathnames.last().unwrap(),
        &format!("media/{owner}/{ID}/clip.mp4/manifest.json"),
        "the manifest is written last"
    );
}

#[tokio::test]
async fn complete_media_never_changes() {
    let (app, _blob) = working().await;
    let bytes = b"\0\0\0\x18ftypisom-a-short-clip".to_vec();
    upload(&app, &bytes).await;

    let (status, body) = send(&app, ("PUT", &part(0)), Some(GOOD_TOKEN), Some(vec![1; 8])).await;
    assert_eq!(
        (status, code(&body).as_str()),
        (StatusCode::CONFLICT, "MEDIA_COMPLETE")
    );
    let again = send(
        &app,
        ("PUT", MEDIA),
        Some(GOOD_TOKEN),
        Some(manifest_for(&bytes)),
    )
    .await;
    assert_eq!(again.0, StatusCode::CONFLICT);

    let (_, read) = send(&app, ("GET", &part(0)), Some(GOOD_TOKEN), None).await;
    assert_eq!(read, bytes);
}

#[tokio::test]
async fn a_part_may_be_sent_again_before_completion() {
    let (app, _blob) = working().await;
    for bytes in [vec![1; 16], vec![2; 16]] {
        let (status, _) = send(&app, ("PUT", &part(0)), Some(GOOD_TOKEN), Some(bytes)).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (_, read) = send(&app, ("GET", &part(0)), Some(GOOD_TOKEN), None).await;
    assert_eq!(read, vec![2; 16]);
    let (status, _) = send(&app, ("GET", MEDIA), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "not complete yet");
}

#[tokio::test]
async fn another_user_and_no_sign_in_never_reach_it() {
    let (app, blob) = working().await;
    upload(&app, b"\0\0\0\x18ftypisom").await;

    for uri in [MEDIA.to_string(), part(0)] {
        let (status, _) = send(&app, ("GET", &uri), Some(OTHER_TOKEN), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    let requests = blob.kept.lock().unwrap().requests;
    for (method, uri) in [
        ("GET", MEDIA.to_string()),
        ("PUT", part(1)),
        ("DELETE", MEDIA.to_string()),
    ] {
        let (status, _) = send(&app, (method, &uri), None, Some(vec![1])).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
    assert_eq!(blob.kept.lock().unwrap().requests, requests);
}

/// Each `(uri, body, status, code)` of `cases`, `PUT` signed in, is
/// refused as said, and Blob is never asked.
async fn refused(cases: Vec<(String, Vec<u8>, StatusCode, &str)>) {
    let (app, blob) = working().await;
    for (uri, body, status, error) in cases {
        let (got, answer) = send(&app, ("PUT", &uri), Some(GOOD_TOKEN), Some(body)).await;
        assert_eq!((got, code(&answer).as_str()), (status, error), "{uri}");
    }
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
}

#[tokio::test]
async fn bad_parts_are_refused_before_blob() {
    let invalid = (StatusCode::BAD_REQUEST, "INVALID_MEDIA");
    refused(vec![
        (part(64), vec![1], invalid.0, invalid.1),
        (format!("{MEDIA}/parts/01"), vec![1], invalid.0, invalid.1),
        (part(0), Vec::new(), invalid.0, invalid.1),
        (
            part(0),
            vec![0; PART_BYTES + 1],
            StatusCode::PAYLOAD_TOO_LARGE,
            "TOO_LARGE",
        ),
        (
            "/v1/media/NOT-HEX/clip.mp4/parts/0".to_string(),
            vec![1],
            StatusCode::BAD_REQUEST,
            "INVALID_UPLOAD",
        ),
    ])
    .await;
}

#[tokio::test]
async fn bad_manifests_are_refused_before_blob() {
    let html = json!({"bytes": 5, "content_type": "text/html", "sha256": "0".repeat(64)});
    refused(vec![
        (
            MEDIA.to_string(),
            b"not json".to_vec(),
            StatusCode::BAD_REQUEST,
            "INVALID_MEDIA",
        ),
        (
            MEDIA.to_string(),
            serde_json::to_vec(&html).unwrap(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
        ),
    ])
    .await;
}

#[tokio::test]
async fn delete_takes_the_manifest_and_every_part() {
    let (app, blob) = working().await;
    upload(&app, &clip()).await;
    let (status, _) = send(&app, ("DELETE", MEDIA), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(blob.kept.lock().unwrap().objects.is_empty());
    let (status, _) = send(&app, ("GET", MEDIA), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// The round trip above uses a signed fixture pinned to live zauth's issuer,
// independent of the configured default. The previous issuer is not an alias.
#[tokio::test]
async fn previous_issuer_cannot_publish_or_fetch_even_with_the_same_key_and_subject() {
    let (app, _) = working().await;
    let claims = GOOD_CLAIMS.replace("https://zauth.zero.tech", "https://zid.zero.tech");
    let token = sign_raw(ZAUTH_SEED, GOOD_HEADER, &claims);
    let path = part(0);
    let (status, _) = send(&app, ("PUT", &path), Some(&token), Some(vec![1])).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    upload(&app, &[1]).await;
    for uri in [MEDIA, &path] {
        let (status, _) = send(&app, ("GET", uri), Some(&token), None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
