//! Multipart arbitrary-file uploads against the fake private Blob store.

use super::{app_without_blob, check_read_back, code, path, send, working};
use crate::support::{GOOD_TOKEN, OTHER_TOKEN};
use aura_api::uploads::VERCEL_FILE_LIMIT;
use axum::http::{header, HeaderMap, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const NAME: &str = "notes.bin";
const RAW: &str = "application/pdf";
const JSON: &str = "application/json";

fn part(n: &str) -> String {
    path(&format!("{NAME}/parts/{n}"))
}

fn manifest() -> String {
    path(&format!("{NAME}/manifest"))
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn put(
    app: &Router,
    uri: &str,
    mime: &str,
    bytes: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    send(app, "PUT", uri, Some(GOOD_TOKEN), Some((mime, bytes))).await
}

async fn store_manifest(app: &Router, bytes: u64, sha256: &str, parts: u64) {
    let payload = json!({ "bytes": bytes, "sha256": sha256 });
    let expected = json!({
        "bytes": bytes, "sha256": sha256, "part_bytes": VERCEL_FILE_LIMIT, "parts": parts,
    });
    let (status, _, body) = put(app, &manifest(), JSON, payload.to_string().into_bytes()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
    let (status, headers, body) = send(app, "GET", &manifest(), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
}

#[tokio::test]
async fn a_full_part_and_a_short_tail_round_trip() {
    let (app, _) = working().await;
    let mut file = vec![0xa5; VERCEL_FILE_LIMIT];
    file.extend_from_slice(b"tail");
    for (n, chunk) in file.chunks(VERCEL_FILE_LIMIT).enumerate() {
        let (status, _, body) = put(&app, &part(&n.to_string()), RAW, chunk.to_vec()).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({ "part": n, "bytes": chunk.len(), "sha256": digest(chunk) })
        );
    }
    store_manifest(&app, file.len() as u64, &digest(&file), 2).await;
    for (n, chunk) in file.chunks(VERCEL_FILE_LIMIT).enumerate() {
        check_read_back(&app, &format!("{NAME}/parts/{n}"), chunk).await;
    }
}

#[tokio::test]
async fn a_large_manifest_needs_no_parts_and_seals_both_writes() {
    let (app, _) = working().await;
    let bytes = 50_u64 << 30;
    let sha256 = digest(b"claimed file digest");
    store_manifest(&app, bytes, &sha256, 12_800).await;
    let replacement = json!({ "bytes": 1, "sha256": digest(&[42]) });
    for (uri, mime, body) in [
        (part("0"), RAW, vec![42]),
        (manifest(), JSON, replacement.to_string().into_bytes()),
    ] {
        let (status, _, body) = put(&app, &uri, mime, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(code(&body), "UPLOAD_COMPLETE", "{uri}");
    }
    let (status, _, _) = send(&app, "GET", &part("0"), Some(GOOD_TOKEN), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_part_requires_a_canonical_number_and_a_nonempty_bounded_body() {
    let (app, _) = working().await;
    for n in ["01", "x", "-1", "1000000000"] {
        let uri = part(n);
        let (status, _, _) = put(&app, &uri, RAW, vec![42]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "PUT {uri}");
        let (status, _, _) = send(&app, "GET", &uri, Some(GOOD_TOKEN), None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "GET {uri}");
    }
    let (status, _, _) = put(&app, &part("0"), RAW, Vec::new()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, body) = put(&app, &part("0"), RAW, vec![0; VERCEL_FILE_LIMIT + 1]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(code(&body), "TOO_LARGE");
}

#[tokio::test]
async fn a_manifest_accepts_only_the_size_and_a_lower_hex_digest() {
    let (app, _) = working().await;
    let hash = digest(b"x");
    for value in [
        json!({ "bytes": 1, "sha256": hash, "parts": 1 }),
        json!({ "bytes": -1, "sha256": hash }),
        json!({ "bytes": 1 }),
        json!({ "bytes": 1, "sha256": hash.to_uppercase() }),
        json!({ "bytes": 1, "sha256": "g".repeat(64) }),
        json!({ "bytes": 1, "sha256": "a".repeat(63) }),
    ] {
        let (status, _, _) = put(&app, &manifest(), JSON, value.to_string().into_bytes()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{value}");
    }
    let mut body = json!({ "bytes": 1, "sha256": hash })
        .to_string()
        .into_bytes();
    body.resize(4097, b' ');
    let (status, _, _) = put(&app, &manifest(), JSON, body.clone()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    body.pop();
    let (status, _, _) = put(&app, &manifest(), JSON, body).await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn multipart_requests_require_authentication_and_configured_storage() {
    let (app, blob) = working().await;
    let unconfigured = app_without_blob().await;
    let body = json!({ "bytes": 1, "sha256": digest(&[42]) })
        .to_string()
        .into_bytes();
    for (uri, mime, bytes) in [(part("0"), RAW, vec![42]), (manifest(), JSON, body)] {
        for (method, content) in [("GET", None), ("PUT", Some((mime, bytes)))] {
            let (status, _, _) = send(&app, method, &uri, None, content.clone()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            let (status, _, body) =
                send(&unconfigured, method, &uri, Some(GOOD_TOKEN), content).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {uri}");
            assert_eq!(code(&body), "UPLOADS_UNAVAILABLE");
        }
    }
    assert_eq!(blob.kept.lock().unwrap().requests, 0);
}

#[tokio::test]
async fn multipart_reads_are_owner_scoped_and_delete_removes_all_objects() {
    let (app, blob) = working().await;
    let base = path(NAME);
    assert_eq!(
        put(&app, &base, "application/octet-stream", vec![1])
            .await
            .0,
        StatusCode::CREATED
    );
    for n in ["0", "1"] {
        assert_eq!(
            put(&app, &part(n), RAW, vec![2]).await.0,
            StatusCode::CREATED
        );
    }
    store_manifest(&app, VERCEL_FILE_LIMIT as u64 + 1, &digest(b"file"), 2).await;
    for uri in [manifest(), part("0")] {
        let (status, _, _) = send(&app, "GET", &uri, Some(OTHER_TOKEN), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    let delete = || send(&app, "DELETE", &base, Some(GOOD_TOKEN), None);
    assert_eq!(delete().await.0, StatusCode::NO_CONTENT);
    assert!(blob.kept.lock().unwrap().objects.is_empty());
    for uri in [base.clone(), manifest(), part("0"), part("1")] {
        let (status, _, _) = send(&app, "GET", &uri, Some(GOOD_TOKEN), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
    }
    assert_eq!(delete().await.0, StatusCode::NO_CONTENT);
}
