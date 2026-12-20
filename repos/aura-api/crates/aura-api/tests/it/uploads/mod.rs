//! `PUT`, `GET` and `DELETE /v1/uploads/{upload_id}/{name}` against the
//! stub zauth and a fake private Blob store.

mod delete;
mod parts;

use crate::fake_blob::{FakeBlob, Mode, TOKEN};
use crate::support::{app_on, app_with_uploads, StubZauth, GOOD_TOKEN, OTHER_TOKEN, USER};
use aura_api::blob::BlobStore;
use axum::body::Body;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-the-rest-of-a-png";
const ID: &str = "1764590000000-a1b2c3";

async fn app(uploads: Option<Arc<BlobStore>>) -> Router {
    let zauth = StubZauth::start().await;
    app_with_uploads(zauth.identity(), Arc::default(), uploads)
}

async fn working() -> (Router, FakeBlob) {
    let blob = FakeBlob::start(Mode::Works).await;
    let app = app(Some(blob.store(Duration::from_secs(5)))).await;
    (app, blob)
}

/// The answer to `method uri`, with an optional token, content type and body.
async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    content: Option<(&str, Vec<u8>)>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match content {
        Some((content_type, bytes)) => {
            request = request
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CONTENT_LENGTH, bytes.len());
            Body::from(bytes)
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 32 << 20).await.unwrap();
    (parts.status, parts.headers, bytes.to_vec())
}

fn code(body: &[u8]) -> String {
    let json: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    json["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn path(name: &str) -> String {
    format!("/v1/uploads/{ID}/{name}")
}

#[tokio::test]
async fn an_image_and_a_file_round_trip_under_the_users_owner_key() {
    let (app, blob) = working().await;

    let (status, headers, body) = send(
        &app,
        "PUT",
        &path("screen%20shot.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", PNG.to_vec())),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let receipt: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(receipt["upload_id"], ID);
    assert_eq!(receipt["name"], "screen shot.png");
    assert_eq!(receipt["bytes"], PNG.len());
    assert_eq!(receipt["content_type"], "image/png");

    let file = b"# notes\n".to_vec();
    let put = send(
        &app,
        "PUT",
        &path("notes.md"),
        Some(GOOD_TOKEN),
        Some(("application/octet-stream", file.clone())),
    )
    .await;
    assert_eq!(put.0, StatusCode::CREATED);

    let owner = &hex::encode(Sha256::digest(USER.as_bytes()))[..32];
    assert_eq!(
        blob.kept.lock().unwrap().pathnames,
        [
            format!("uploads/{owner}/{ID}/screen shot.png"),
            format!("uploads/{owner}/{ID}/notes.md"),
        ]
    );

    check_read_back(&app, "screen%20shot.png", PNG).await;
    check_read_back(&app, "notes.md", &file).await;
}

/// `name` reads back as `bytes`, opaque and never cached.
async fn check_read_back(app: &Router, name: &str, bytes: &[u8]) {
    let (status, headers, body) = send(app, "GET", &path(name), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, bytes);
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment");
}

#[tokio::test]
async fn another_user_never_reaches_an_upload() {
    let (app, _blob) = working().await;
    let png = Some(("image/png", PNG.to_vec()));
    assert_eq!(
        send(&app, "PUT", &path("a.png"), Some(GOOD_TOKEN), png)
            .await
            .0,
        StatusCode::CREATED
    );

    let (status, _, body) = send(&app, "GET", &path("a.png"), Some(OTHER_TOKEN), None).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(code(&body), "NOT_FOUND");
}

#[tokio::test]
async fn without_a_sign_in_nothing_reaches_blob() {
    let (app, blob) = working().await;
    let png = || Some(("image/png", PNG.to_vec()));

    for token in [None, Some("wrong-token")] {
        let (status, _, body) = send(&app, "PUT", &path("a.png"), token, png()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(code(&body), "UNAUTHORIZED");
        let (status, _, _) = send(&app, "GET", &path("a.png"), token, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // Refused before anything else is checked, even without Blob.
    let unconfigured = app_without_blob().await;
    assert_eq!(
        send(&unconfigured, "PUT", &path("a.png"), None, png())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
}

async fn app_without_blob() -> Router {
    app(None).await
}

#[tokio::test]
async fn a_bad_id_or_name_is_invalid() {
    let (app, blob) = working().await;
    for uri in [
        "/v1/uploads/NOT-HEX/a.png".to_string(),
        format!("/v1/uploads/{}/a.png", "a".repeat(41)),
        path(".hidden.png"),
        path("ends-with-dot."),
        path("a%3Cb.png"),
        path("a%5Cb.png"),
        path("a%2Fb.png"),
        path(&"n".repeat(101)),
    ] {
        let (status, _, body) = send(
            &app,
            "PUT",
            &uri,
            Some(GOOD_TOKEN),
            Some(("image/png", PNG.to_vec())),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(code(&body), "INVALID_UPLOAD", "{uri}");
    }
    let empty = send(
        &app,
        "PUT",
        &path("a.bin"),
        Some(GOOD_TOKEN),
        Some(("application/octet-stream", Vec::new())),
    )
    .await;
    assert_eq!(code(&empty.2), "INVALID_UPLOAD");
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
}

#[tokio::test]
async fn sizes_over_the_limits_are_too_large() {
    let (app, blob) = working().await;
    let mut image = PNG.to_vec();
    image.resize(3_932_161, 0);
    let (status, _, body) = send(
        &app,
        "PUT",
        &path("big.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", image)),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(code(&body), "TOO_LARGE");

    let file = vec![0; 10 * 1024 * 1024 + 1];
    let (status, _, body) = send(
        &app,
        "PUT",
        &path("big.bin"),
        Some(GOOD_TOKEN),
        Some(("application/octet-stream", file)),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(code(&body), "TOO_LARGE");

    // A file just at its limit is taken: well past the 1 MiB of other routes.
    let file = vec![0; 10 * 1024 * 1024];
    let (status, _, _) = send(
        &app,
        "PUT",
        &path("max.bin"),
        Some(GOOD_TOKEN),
        Some(("application/octet-stream", file)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(blob.kept.lock().unwrap().pathnames.len(), 1);
}

/// As a Vercel Function, files stop at 4 MiB, under Vercel's 4.5 MB
/// request cap, and the largest image still fits.
#[tokio::test]
async fn a_vercel_function_takes_files_up_to_4_mib() {
    let blob = FakeBlob::start(Mode::Works).await;
    let zauth = StubZauth::start().await;
    let app = app_on(
        zauth.identity(),
        Arc::default(),
        Some(blob.store(Duration::from_secs(5))),
        aura_api::uploads::VERCEL_FILE_LIMIT,
    );
    let put = |name: &'static str, content_type: &'static str, bytes: Vec<u8>| {
        let app = app.clone();
        async move {
            let (status, _, body) = send(
                &app,
                "PUT",
                &path(name),
                Some(GOOD_TOKEN),
                Some((content_type, bytes)),
            )
            .await;
            (status, code(&body))
        }
    };
    let (status, code) = put(
        "big.bin",
        "application/octet-stream",
        vec![0; 4 * 1024 * 1024 + 1],
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (StatusCode::PAYLOAD_TOO_LARGE, "TOO_LARGE")
    );

    let (status, _) = put(
        "max.bin",
        "application/octet-stream",
        vec![0; 4 * 1024 * 1024],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let mut image = PNG.to_vec();
    image.resize(3_932_160, 0);
    let (status, _) = put("max.png", "image/png", image).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(blob.kept.lock().unwrap().pathnames.len(), 2);

    let (status, _, bytes) = send(&app, "GET", &path("max.bin"), Some(GOOD_TOKEN), None).await;
    assert_eq!((status, bytes.len()), (StatusCode::OK, 4 * 1024 * 1024));
}

#[tokio::test]
async fn only_the_four_image_types_and_octet_stream_are_taken() {
    let (app, blob) = working().await;
    for content_type in ["text/html", "image/svg+xml", "application/pdf"] {
        let (status, _, body) = send(
            &app,
            "PUT",
            &path("a.bin"),
            Some(GOOD_TOKEN),
            Some((content_type, b"<p>".to_vec())),
        )
        .await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{content_type}");
        assert_eq!(code(&body), "UNSUPPORTED_MEDIA_TYPE");
    }
    let (status, _, body) = send(
        &app,
        "PUT",
        &path("fake.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", b"GIF89a....".to_vec())),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(code(&body), "UNSUPPORTED_MEDIA_TYPE");
    let gif = send(
        &app,
        "PUT",
        &path("a.gif"),
        Some(GOOD_TOKEN),
        Some(("IMAGE/GIF; charset=x", b"GIF89a....".to_vec())),
    )
    .await;
    assert_eq!(gif.0, StatusCode::CREATED);
    assert_eq!(blob.kept.lock().unwrap().pathnames.len(), 1);
}

#[tokio::test]
async fn without_a_blob_token_uploads_are_unavailable() {
    let app = app_without_blob().await;
    let (status, _, body) = send(
        &app,
        "PUT",
        &path("a.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", PNG.to_vec())),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code(&body), "UPLOADS_UNAVAILABLE");
    let (status, _, _) = send(&app, "GET", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_failing_blob_is_a_bad_gateway_that_names_no_token() {
    let blob = FakeBlob::start(Mode::Fails).await;
    let app = app(Some(blob.store(Duration::from_secs(5)))).await;

    let (status, _, body) = send(
        &app,
        "PUT",
        &path("a.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", PNG.to_vec())),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(code(&body), "BLOB_ERROR");
    assert!(!String::from_utf8_lossy(&body).contains(TOKEN));

    let (status, _, body) = send(&app, "GET", &path("a.png"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(!String::from_utf8_lossy(&body).contains(TOKEN));
}

#[tokio::test]
async fn a_hanging_blob_times_out() {
    let blob = FakeBlob::start(Mode::Hangs).await;
    let app = app(Some(blob.store(Duration::from_secs(1)))).await;

    let (status, _, body) = send(
        &app,
        "PUT",
        &path("a.png"),
        Some(GOOD_TOKEN),
        Some(("image/png", PNG.to_vec())),
    )
    .await;

    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(code(&body), "BLOB_TIMEOUT");
}

#[tokio::test]
async fn an_upload_is_never_overwritten() {
    let (app, _blob) = working().await;
    let png = || Some(("image/png", PNG.to_vec()));
    assert_eq!(
        send(&app, "PUT", &path("a.png"), Some(GOOD_TOKEN), png())
            .await
            .0,
        StatusCode::CREATED
    );
    let (status, _, body) = send(&app, "PUT", &path("a.png"), Some(GOOD_TOKEN), png()).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(code(&body), "BLOB_ERROR");
}
