//! The attachment endpoints through the router, against a mock Vercel
//! Blob (API and private origin) on `127.0.0.1:0`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, State as MockState};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::Router;
use reqwest::Url;
use tower::ServiceExt;

use super::{object_key, user_folder};
use crate::handlers::proxy::tests::{test_jwt, test_state};
use crate::router;
use crate::state::AttachmentsConfig;
use aura_gateway_proxy::blob::BlobStore;

const SECRET: &str = "attachments-cookie-secret";
const BLOB_TOKEN: &str = "vercel_blob_rw_Test01_blob-secret-Zq9";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake pixels";

#[derive(Clone, Default)]
struct MockBlob {
    origin: String,
    objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    /// When set, every request answers this instead.
    refuse: Option<(StatusCode, &'static str)>,
}

async fn blob_put(
    MockState(mock): MockState<MockBlob>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Some(refusal) = mock.refuse {
        return refusal.into_response();
    }
    assert_eq!(
        headers["authorization"],
        format!("Bearer {BLOB_TOKEN}").as_str()
    );
    assert_eq!(headers["x-vercel-blob-access"], "private");
    let key = query["pathname"].clone();
    let mut objects = mock.objects.lock().unwrap();
    if objects.contains_key(&key) {
        return (
            StatusCode::BAD_REQUEST,
            r#"{"error":{"code":"blob_already_exists","message":"This blob already exists"}}"#,
        )
            .into_response();
    }
    objects.insert(key.clone(), body.to_vec());
    let mut url = Url::parse(&mock.origin).unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(key.split('/'));
    axum::Json(serde_json::json!({"url": url.as_str(), "pathname": key})).into_response()
}

async fn blob_get(MockState(mock): MockState<MockBlob>, UrlPath(key): UrlPath<String>) -> Response {
    match mock.objects.lock().unwrap().get(&key) {
        Some(bytes) => bytes.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn mock_blob(refuse: Option<(StatusCode, &'static str)>) -> (BlobStore, MockBlob) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mock = MockBlob {
        origin: format!("{base}/o/"),
        refuse,
        ..MockBlob::default()
    };
    let app = Router::new()
        .route("/api/blob/", put(blob_put))
        .route("/o/*key", get(blob_get))
        .layer(DefaultBodyLimit::disable())
        .with_state(mock.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    let api = Url::parse(&format!("{base}/api/blob/")).unwrap();
    let origin = Url::parse(&mock.origin).unwrap();
    let store = BlobStore::with_endpoints(BLOB_TOKEN, api, origin).unwrap();
    (store, mock)
}

fn app(blob: Option<BlobStore>) -> Router {
    let mut state = test_state(
        SECRET,
        "http://billing.invalid".to_string(),
        "anthropic-test".to_string(),
        None,
        None,
    );
    state.attachments = AttachmentsConfig::new(blob);
    router::create_router().with_state(state)
}

fn put_request(user: Option<&str>, path: &str, media_type: &str, body: &[u8]) -> Request<Body> {
    let mut request = Request::put(path).header("content-type", media_type);
    if let Some(user) = user {
        request = request.header(
            "authorization",
            format!("Bearer {}", test_jwt(SECRET, user)),
        );
    }
    request.body(Body::from(body.to_vec())).unwrap()
}

fn get_request(user: &str, path: &str) -> Request<Body> {
    Request::get(path)
        .header(
            "authorization",
            format!("Bearer {}", test_jwt(SECRET, user)),
        )
        .body(Body::empty())
        .unwrap()
}

/// Status, error code (when JSON) and the body.
async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Option<String>, Vec<u8>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    let code = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|json| json["error"]["code"].as_str().map(str::to_string));
    (status, code, body)
}

const IMAGE_PATH: &str = "/v1/attachments/1764590000000-3fa2c1/shot%20%231.png";

#[tokio::test]
async fn an_image_is_stored_for_its_user_and_read_back() {
    let (store, mock) = mock_blob(None).await;
    let app = app(Some(store));

    let put = put_request(
        Some("user-a"),
        &format!("{IMAGE_PATH}?kind=image"),
        "image/png",
        PNG,
    );
    let (status, _, body) = send(&app, put).await;
    assert_eq!(status, StatusCode::CREATED);
    let receipt: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(receipt["bytes"], PNG.len());
    let key = object_key("user-a", "1764590000000-3fa2c1", "shot #1.png");
    assert_eq!(mock.objects.lock().unwrap()[&key], PNG);
    assert!(key.starts_with(&format!("attachments/{}/", user_folder("user-a"))));

    let (status, _, body) = send(&app, get_request("user-a", IMAGE_PATH)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, PNG);

    let (status, code, _) = send(&app, get_request("user-b", IMAGE_PATH)).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::NOT_FOUND, Some("NOT_FOUND"))
    );

    let again = put_request(
        Some("user-a"),
        &format!("{IMAGE_PATH}?kind=image"),
        "image/png",
        PNG,
    );
    let (status, code, _) = send(&app, again).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::CONFLICT, Some("ALREADY_EXISTS"))
    );
}

#[tokio::test]
async fn without_a_blob_token_the_endpoints_say_so() {
    let app = app(None);
    let put = put_request(
        Some("user-a"),
        &format!("{IMAGE_PATH}?kind=image"),
        "image/png",
        PNG,
    );
    let (status, code, _) = send(&app, put).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(code.as_deref(), Some("BLOB_NOT_CONFIGURED"));
    let (status, code, _) = send(&app, get_request("user-a", IMAGE_PATH)).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("BLOB_NOT_CONFIGURED"))
    );
}

#[tokio::test]
async fn a_request_without_a_valid_jwt_is_refused() {
    let (store, mock) = mock_blob(None).await;
    let app = app(Some(store));
    let put = put_request(None, &format!("{IMAGE_PATH}?kind=image"), "image/png", PNG);
    assert_eq!(send(&app, put).await.0, StatusCode::UNAUTHORIZED);
    let forged = Request::put(format!("{IMAGE_PATH}?kind=image"))
        .header("content-type", "image/png")
        .header(
            "authorization",
            format!("Bearer {}", test_jwt("another-secret", "user-a")),
        )
        .body(Body::from(PNG.to_vec()))
        .unwrap();
    assert_eq!(send(&app, forged).await.0, StatusCode::UNAUTHORIZED);
    assert!(mock.objects.lock().unwrap().is_empty());
}

#[tokio::test]
async fn size_and_type_limits_are_enforced() {
    let (store, mock) = mock_blob(None).await;
    let app = app(Some(store));
    let big_image = [PNG, &vec![0; super::IMAGE_MAX_BYTES]].concat();
    let big_file = vec![b'x'; super::FILE_MAX_BYTES + 1];
    let cases: [(&str, &str, &[u8], StatusCode, &str); 7] = [
        (
            "kind=image",
            "image/png",
            &big_image,
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
        ),
        (
            "kind=file",
            "application/zip",
            &big_file,
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
        ),
        (
            "kind=image",
            "image/svg+xml",
            PNG,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
        ),
        (
            "kind=image",
            "image/png",
            b"<svg/>",
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
        ),
        (
            "kind=image",
            "not a type",
            PNG,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "UNSUPPORTED_MEDIA_TYPE",
        ),
        (
            "kind=other",
            "image/png",
            PNG,
            StatusCode::BAD_REQUEST,
            "BAD_REQUEST",
        ),
        (
            "kind=file",
            "text/plain",
            b"",
            StatusCode::BAD_REQUEST,
            "BAD_REQUEST",
        ),
    ];
    for (query, media_type, body, status, code) in cases {
        let request = put_request(
            Some("user-a"),
            &format!("{IMAGE_PATH}?{query}"),
            media_type,
            body,
        );
        let (got, got_code, _) = send(&app, request).await;
        assert_eq!(
            (got, got_code.as_deref()),
            (status, Some(code)),
            "{query} {media_type}"
        );
    }
    let file = put_request(
        Some("user-a"),
        "/v1/attachments/1764590000000-3fa2c1/report.pdf?kind=file",
        "application/pdf",
        b"%PDF-1.7",
    );
    assert_eq!(send(&app, file).await.0, StatusCode::CREATED);
    assert_eq!(mock.objects.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn bad_upload_ids_and_names_are_refused() {
    let (store, mock) = mock_blob(None).await;
    let app = app(Some(store));
    for path in [
        "/v1/attachments/ABC/shot.png",
        "/v1/attachments/1-2/..",
        "/v1/attachments/1-2/.hidden",
        "/v1/attachments/1-2/a%2Fb.png",
        "/v1/attachments/1-2/a%5Cb.png",
        "/v1/attachments/1-2/a%00b.png",
    ] {
        let request = put_request(
            Some("user-a"),
            &format!("{path}?kind=image"),
            "image/png",
            PNG,
        );
        let (status, _, _) = send(&app, request).await;
        assert!(status.is_client_error(), "{path}: {status}");
    }
    assert!(mock.objects.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_blob_refusal_is_a_bad_gateway_without_vercels_body_or_the_token() {
    let refusal = (
        StatusCode::FORBIDDEN,
        r#"{"error":{"code":"forbidden","message":"secret detail"}}"#,
    );
    let (store, _) = mock_blob(Some(refusal)).await;
    let app = app(Some(store));
    let put = put_request(
        Some("user-a"),
        &format!("{IMAGE_PATH}?kind=image"),
        "image/png",
        PNG,
    );
    let (status, code, body) = send(&app, put).await;
    assert_eq!(
        (status, code.as_deref()),
        (StatusCode::BAD_GATEWAY, Some("STORAGE_ERROR"))
    );
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains("403") && body.contains("forbidden"), "{body}");
    assert!(
        !body.contains("secret detail") && !body.contains("blob-secret"),
        "{body}"
    );
}

#[test]
fn each_user_has_their_own_folder() {
    assert_eq!(user_folder("user-a").len(), 32);
    assert_ne!(user_folder("user-a"), user_folder("user-b"));
    assert!(!object_key("user-a", "1-2", "x.png").contains("user-a"));
}
