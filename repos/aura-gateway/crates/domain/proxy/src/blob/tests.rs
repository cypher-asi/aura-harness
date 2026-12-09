//! `BlobStore` against a mock Vercel Blob on `127.0.0.1:0`: the API at
//! `/api/blob/`, the private origin at `/o/`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::Router;

use super::*;

const SECRET: &str = "fake-secret-Zq9";
const TOKEN: &str = "vercel_blob_rw_Test01_fake-secret-Zq9";

#[derive(Clone, Default)]
struct Mock {
    origin: String,
    objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    puts: Arc<Mutex<Vec<HeaderMap>>>,
    /// When set, every request answers this instead.
    reply: Arc<Mutex<Option<(StatusCode, String)>>>,
}

impl Mock {
    fn canned(&self) -> Option<Response> {
        let reply = self.reply.lock().unwrap().clone();
        reply.map(|(status, body)| (status, body).into_response())
    }

    fn set_reply(&self, status: StatusCode, body: &str) {
        *self.reply.lock().unwrap() = Some((status, body.to_string()));
    }
}

async fn mock_put(
    State(mock): State<Mock>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    mock.puts.lock().unwrap().push(headers);
    if let Some(reply) = mock.canned() {
        return reply;
    }
    let key = query["pathname"].clone();
    let mut objects = mock.objects.lock().unwrap();
    if objects.contains_key(&key) {
        return (StatusCode::CONFLICT, "{}").into_response();
    }
    objects.insert(key.clone(), body.to_vec());
    let mut url = Url::parse(&mock.origin).unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(key.split('/'));
    axum::Json(serde_json::json!({"url": url.as_str(), "pathname": key})).into_response()
}

async fn mock_get(
    State(mock): State<Mock>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    if let Some(reply) = mock.canned() {
        return reply;
    }
    let expected = format!("Bearer {TOKEN}");
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match mock.objects.lock().unwrap().get(&key) {
        Some(bytes) => bytes.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn start() -> (BlobStore, Mock) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mock = Mock {
        origin: format!("{base}/o/"),
        ..Mock::default()
    };
    let app = Router::new()
        .route("/api/blob/", put(mock_put))
        .route("/o/*key", get(mock_get))
        .layer(DefaultBodyLimit::disable())
        .with_state(mock.clone());
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    let api = Url::parse(&format!("{base}/api/blob/")).unwrap();
    let origin = Url::parse(&mock.origin).unwrap();
    (BlobStore::with_endpoints(TOKEN, api, origin).unwrap(), mock)
}

#[test]
fn from_token_rejects_malformed_tokens() {
    let long_store = format!("vercel_blob_rw_{}_secret", "a".repeat(64));
    for token in [
        "",
        "vercel_blob_rw_",
        "vercel_blob_rw_Store",
        "vercel_blob_rw__secret",
        "vercel_blob_rw_St-re_secret",
        "vercel_blob_rw_Store_",
        "vercel_blob_rw_Store_sec ret",
        "vercel_blob_rw_Store_secr\u{e9}t",
        "vercel_blob_ro_Store_secret",
        "Bearer vercel_blob_rw_Store_secret",
        long_store.as_str(),
    ] {
        // A fixed message: nothing of the token can be in it.
        assert_eq!(BlobStore::from_token(token).unwrap_err(), INVALID_TOKEN);
    }
    assert!(BlobStore::from_token(&format!("vercel_blob_rw_{}_s", "a".repeat(63))).is_ok());
}

#[test]
fn a_store_never_shows_its_token() {
    let store = BlobStore::from_token(TOKEN).unwrap();
    assert_eq!(
        store.origin.as_str(),
        "https://test01.private.blob.vercel-storage.com/"
    );
    assert_eq!(store.api.as_str(), "https://vercel.com/api/blob/");
    assert!(store.auth.is_sensitive());
    let debug = format!("{store:?}");
    assert!(!debug.contains(SECRET), "{debug}");
    assert!(BlobStore::from_value("  \n").is_none());
    assert!(BlobStore::from_value("not-a-token").is_none());
    assert!(BlobStore::from_value(&format!(" {TOKEN}\n")).is_some());
}

#[test]
fn object_urls_percent_encode_each_segment() {
    let store = BlobStore::from_token(TOKEN).unwrap();
    let url = store.object_url("attachments/ab/1-2/a #%.txt").unwrap();
    assert_eq!(
        url.as_str(),
        "https://test01.private.blob.vercel-storage.com/attachments/ab/1-2/a%20%23%25.txt"
    );
    for key in ["", "a//b", "a/./b", "a/../b", "/a", "a/"] {
        assert!(matches!(store.object_url(key), Err(BlobError::InvalidKey)));
    }
}

#[tokio::test]
async fn put_sends_vercel_headers_and_get_reads_it_back() {
    let (store, mock) = start().await;
    let key = "attachments/ab/1-2/a #%.txt";
    store.put(key, Bytes::from_static(b"one")).await.unwrap();
    let headers = mock.puts.lock().unwrap().remove(0);
    let header = |name: &str| headers.get(name).unwrap().to_str().unwrap().to_string();
    assert_eq!(header("authorization"), format!("Bearer {TOKEN}"));
    assert_eq!(header("x-vercel-blob-store-id"), "Test01");
    let id = header("x-api-blob-request-id");
    let (millis, nonce) = id.strip_prefix("Test01:").unwrap().split_once(':').unwrap();
    assert!(millis.parse::<u64>().is_ok());
    assert!(nonce.len() == 32 && nonce.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(header("x-api-blob-request-attempt"), "0");
    assert_eq!(header("x-api-version"), "13");
    assert_eq!(header("x-vercel-blob-access"), "private");
    assert_eq!(header("x-allow-overwrite"), "0");
    assert_eq!(header("x-add-random-suffix"), "0");
    assert_eq!(header("x-content-type"), "application/octet-stream");

    assert_eq!(store.get(key, 3).await.unwrap().unwrap(), b"one");
    assert!(matches!(
        store.get(key, 2).await,
        Err(BlobError::TooLarge { max: 2 })
    ));
    assert!(store
        .get("attachments/ab/1-2/other", 3)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn put_never_overwrites() {
    let (store, mock) = start().await;
    store.put("k/a", Bytes::from_static(b"1")).await.unwrap();
    let again = store.put("k/a", Bytes::from_static(b"2")).await;
    assert!(matches!(again, Err(BlobError::AlreadyExists)));

    let exists = r#"{"error":{"code":"blob_already_exists","message":"x"}}"#;
    mock.set_reply(StatusCode::BAD_REQUEST, exists);
    let coded = store.put("k/b", Bytes::from_static(b"1")).await;
    assert!(matches!(coded, Err(BlobError::AlreadyExists)));

    let said = r#"{"error":{"code":"bad_request","message":"This blob already exists"}}"#;
    mock.set_reply(StatusCode::BAD_REQUEST, said);
    let message = store.put("k/c", Bytes::from_static(b"1")).await;
    assert!(matches!(message, Err(BlobError::AlreadyExists)));
}

#[tokio::test]
async fn a_receipt_for_another_object_is_refused() {
    let (store, mock) = start().await;
    let receipt = format!(r#"{{"url":"{}k/other","pathname":"k/a"}}"#, mock.origin);
    mock.set_reply(StatusCode::OK, &receipt);
    let error = store
        .put("k/a", Bytes::from_static(b"1"))
        .await
        .unwrap_err();
    assert!(matches!(error, BlobError::Failed(_)), "{error}");
}

#[tokio::test]
async fn refusals_show_status_and_code_never_the_body_or_token() {
    let (store, mock) = start().await;
    let leak = r#"{"error":{"code":"internal_error","message":"leaked sk-live-LEAK"}}"#;
    mock.set_reply(StatusCode::INTERNAL_SERVER_ERROR, leak);
    let put = store
        .put("k/a", Bytes::from_static(b"1"))
        .await
        .unwrap_err();
    let get = store.get("k/a", 10).await.unwrap_err();
    mock.set_reply(StatusCode::BAD_GATEWAY, &format!("not json {TOKEN}"));
    let plain = store.get("k/a", 10).await.unwrap_err();
    mock.set_reply(StatusCode::BAD_GATEWAY, r#"{"error":{"code":"has space"}}"#);
    let odd = store.get("k/a", 10).await.unwrap_err();

    assert_eq!(
        put.to_string(),
        "Vercel Blob refused the PUT request (HTTP 500, code internal_error)"
    );
    assert_eq!(
        get.to_string(),
        "Vercel Blob refused the GET request (HTTP 500, code internal_error)"
    );
    assert_eq!(
        plain.to_string(),
        "Vercel Blob refused the GET request (HTTP 502)"
    );
    assert_eq!(odd.to_string(), plain.to_string());
    for error in [put, get, plain, odd] {
        for shown in [error.to_string(), format!("{error:?}")] {
            assert!(
                !shown.contains("LEAK") && !shown.contains(SECRET),
                "{shown}"
            );
        }
    }
}

#[tokio::test]
async fn an_unreachable_store_is_a_failure_without_the_token() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let api = Url::parse(&format!("{base}/api/blob/")).unwrap();
    let origin = Url::parse(&format!("{base}/o/")).unwrap();
    let store = BlobStore::with_endpoints(TOKEN, api, origin).unwrap();
    let put = store
        .put("k/a", Bytes::from_static(b"1"))
        .await
        .unwrap_err();
    let get = store.get("k/a", 1).await.unwrap_err();
    for error in [put, get] {
        assert!(matches!(error, BlobError::Failed(_)));
        assert!(!format!("{error} {error:?}").contains(SECRET));
    }
}
