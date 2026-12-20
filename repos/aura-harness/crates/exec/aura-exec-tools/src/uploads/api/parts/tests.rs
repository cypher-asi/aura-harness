//! Files of any size against a fake of aura-api's uploads store, which
//! keeps whole files, parts and manifests as aura-api does.

use super::super::SignIn;
use super::*;
use crate::uploads::{ApiCopy, NewAttachment, UploadData, UploadStore};
use crate::web::test_server::{Reply, Seen, TestServer};
use aura_core_types::attachments::AttachmentKind;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

const TOKEN: &str = "zid-access-token";

struct Fixed(Option<&'static str>);

#[async_trait::async_trait]
impl SignIn for Fixed {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        self.0.map(|token| Zeroizing::new(token.to_string()))
    }
}

/// What the fake keeps, by request path.
type Kept = Arc<Mutex<HashMap<String, Vec<u8>>>>;

fn json(status: u16, body: &serde_json::Value) -> Reply {
    let mut reply = Reply::ok("application/json", body.to_string());
    reply.status = status;
    reply
}

fn not_found() -> Reply {
    json(404, &serde_json::json!({"error": {"code": "NOT_FOUND"}}))
}

/// aura-api's uploads routes, kept in `kept`. With `parts` off it is an
/// aura-api from before parts: it knows whole files only.
fn uploads_store(kept: &Kept, parts: bool, seen: &Seen) -> Reply {
    if seen.header("authorization") != Some(&format!("Bearer {TOKEN}")) {
        return json(401, &serde_json::json!({"error": {"code": "UNAUTHORIZED"}}));
    }
    let path = seen.path_and_query.clone();
    let is_part = path.contains("/parts/");
    let is_manifest = path.ends_with("/manifest");
    if !parts && (is_part || is_manifest) {
        return not_found();
    }
    let mut kept = kept.lock().unwrap();
    match seen.method.as_str() {
        "PUT" if is_manifest => {
            let new: serde_json::Value = serde_json::from_slice(&seen.raw_body).unwrap();
            let bytes = new["bytes"].as_u64().unwrap();
            let manifest = serde_json::json!({
                "bytes": bytes,
                "sha256": new["sha256"],
                "part_bytes": PART_BYTES,
                "parts": bytes.div_ceil(PART_BYTES),
            });
            kept.insert(path, manifest.to_string().into_bytes());
            json(201, &manifest)
        }
        "PUT" => {
            let bytes = seen.raw_body.len();
            // What Vercel does to a bigger request.
            assert!(bytes as u64 <= PART_BYTES, "a request over 4 MiB");
            kept.insert(path, seen.raw_body.clone());
            json(201, &serde_json::json!({ "bytes": bytes }))
        }
        _ => kept.get(&path).map_or_else(not_found, |bytes| {
            Reply::ok("application/octet-stream", bytes.clone())
        }),
    }
}

async fn fake(parts: bool) -> (TestServer, Kept) {
    let kept = Kept::default();
    let store = Arc::clone(&kept);
    let server = TestServer::respond(move |seen: &Seen| uploads_store(&store, parts, seen)).await;
    (server, kept)
}

fn store(root: &Path, server: &TestServer, token: Option<&'static str>) -> UploadStore {
    let api = UploadApi::new(&server.url("/"), Arc::new(Fixed(token))).unwrap();
    UploadStore::new(root).with_api(Some(api))
}

/// A file a little over two parts long, with a recognisable pattern.
fn big() -> Vec<u8> {
    let len = usize::try_from(PART_BYTES * 2 + 1000).unwrap();
    (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

/// `bytes` written to a file in `dir` and staged in `store` by its path.
async fn staged(store: &UploadStore, dir: &Path, bytes: &[u8]) -> AttachmentRef {
    let source = dir.join("source.bin");
    std::fs::write(&source, bytes).unwrap();
    let new = NewAttachment {
        name: "data set.bin",
        media_type: "application/octet-stream",
        kind: AttachmentKind::File,
        label: 1,
        data: UploadData::File {
            path: &source,
            bytes: bytes.len() as u64,
        },
    };
    store.stage_all(7, &[new]).await.unwrap().remove(0)
}

fn paths(server: &TestServer, method: &str) -> Vec<String> {
    (server.requests().into_iter())
        .filter(|seen| seen.method == method)
        .map(|seen| seen.path_and_query)
        .collect()
}

#[tokio::test]
async fn a_big_file_goes_up_in_parts_and_comes_back_whole_on_another_computer() {
    let (server, _kept) = fake(true).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, Some(TOKEN));
    let bytes = big();
    let reference = staged(&local, here.path(), &bytes).await;
    let root = format!("/v1/uploads/{}/data%20set.bin", reference.upload_id);

    let copied = local.copy_file_to_api(&reference).await.unwrap();

    assert_eq!(copied, ApiCopy::Stored);
    assert_eq!(
        paths(&server, "PUT"),
        [
            format!("{root}/parts/0"),
            format!("{root}/parts/1"),
            format!("{root}/parts/2"),
            format!("{root}/manifest"),
        ]
    );
    // Sent again, nothing goes: aura-api has it whole.
    local.copy_file_to_api(&reference).await.unwrap();
    assert_eq!(paths(&server, "PUT").len(), 4);

    let elsewhere = tempfile::tempdir().unwrap();
    let other = store(elsewhere.path(), &server, Some(TOKEN));
    let fetched = other.ensure_local(&reference).await.unwrap();
    assert_eq!(std::fs::read(&fetched).unwrap(), bytes);
    let left: Vec<_> = std::fs::read_dir(fetched.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["data set.bin"], "nothing half-written is left");
    // The second time it is the local copy: no more requests.
    let before = server.requests().len();
    other.ensure_local(&reference).await.unwrap();
    assert_eq!(server.requests().len(), before);
}

#[tokio::test]
async fn a_file_that_fits_one_request_goes_whole() {
    let (server, _kept) = fake(true).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, Some(TOKEN));
    let reference = staged(&local, here.path(), b"small").await;

    local.copy_file_to_api(&reference).await.unwrap();

    let root = format!("/v1/uploads/{}/data%20set.bin", reference.upload_id);
    assert_eq!(paths(&server, "PUT"), [root]);
    let elsewhere = tempfile::tempdir().unwrap();
    let other = store(elsewhere.path(), &server, Some(TOKEN));
    let fetched = other.ensure_local(&reference).await.unwrap();
    assert_eq!(std::fs::read(fetched).unwrap(), b"small");
}

#[tokio::test]
async fn bytes_that_do_not_match_the_manifest_are_not_kept() {
    let (server, kept) = fake(true).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, Some(TOKEN));
    let reference = staged(&local, here.path(), &big()).await;
    local.copy_file_to_api(&reference).await.unwrap();
    let part = format!("/v1/uploads/{}/data%20set.bin/parts/1", reference.upload_id);
    kept.lock().unwrap().get_mut(&part).unwrap()[0] ^= 0xff;

    let elsewhere = tempfile::tempdir().unwrap();
    let other = store(elsewhere.path(), &server, Some(TOKEN));
    let error = other.ensure_local(&reference).await.unwrap_err();

    assert!(error.to_string().contains("SHA-256"), "{error}");
    assert_eq!(other.local_path(&reference), None);
    let folder = elsewhere.path().join(reference.upload_id.as_str());
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
}

#[tokio::test]
async fn forwarding_a_big_file_compares_hashes_and_backfills_in_the_background() {
    let (server, kept) = fake(true).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, Some(TOKEN));
    let reference = staged(&local, here.path(), &big()).await;
    let manifest = format!(
        "/v1/uploads/{}/data%20set.bin/manifest",
        reference.upload_id
    );

    // aura-api has none: the forward goes on, and the copy follows it.
    local.ensure_durable(&reference).await.unwrap();
    let arrived = async {
        while !kept.lock().unwrap().contains_key(&manifest) {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(60), arrived)
        .await
        .expect("the background copy reaches aura-api");

    // The same bytes pass; changed ones never do.
    local.ensure_durable(&reference).await.unwrap();
    let path = local.local_path(&reference).unwrap();
    let mut changed = std::fs::read(&path).unwrap();
    changed[5] ^= 0xff;
    std::fs::write(&path, changed).unwrap();
    let error = local.ensure_durable(&reference).await.unwrap_err();
    assert!(error.to_string().contains("differs"), "{error}");

    // With the local copy gone it is fetched back for the forward.
    std::fs::remove_file(&path).unwrap();
    local.ensure_durable(&reference).await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), big());
}

#[tokio::test]
async fn an_aura_api_from_before_parts_refuses_the_parts_and_still_serves_whole_files() {
    let (server, kept) = fake(false).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, Some(TOKEN));
    let reference = staged(&local, here.path(), &big()).await;

    let error = local.copy_file_to_api(&reference).await.unwrap_err();
    assert!(
        matches!(error, UploadError::ApiRejected { status: 404, .. }),
        "{error}"
    );
    // The local copy is untouched and still serves.
    assert!(local.ensure_local(&reference).await.is_ok());

    // A file an older build kept whole is fetched as it streams.
    let small = staged(&local, here.path(), b"kept whole").await;
    let whole = format!("/v1/uploads/{}/data%20set.bin", small.upload_id);
    (kept.lock().unwrap()).insert(whole, b"kept whole".to_vec());
    let elsewhere = tempfile::tempdir().unwrap();
    let other = store(elsewhere.path(), &server, Some(TOKEN));
    let fetched = other.ensure_local(&small).await.unwrap();
    assert_eq!(std::fs::read(fetched).unwrap(), b"kept whole");
}

#[tokio::test]
async fn without_a_sign_in_a_big_file_stays_here_and_a_missing_one_says_to_sign_in() {
    let (server, _kept) = fake(true).await;
    let here = tempfile::tempdir().unwrap();
    let local = store(&here.path().join("uploads"), &server, None);
    let reference = staged(&local, here.path(), &big()).await;

    let copied = local.copy_file_to_api(&reference).await.unwrap();
    assert_eq!(copied, ApiCopy::NotSignedIn);
    local.ensure_durable(&reference).await.unwrap();
    assert!(server.requests().is_empty());

    std::fs::remove_file(local.local_path(&reference).unwrap()).unwrap();
    assert!(matches!(
        local.ensure_local(&reference).await,
        Err(UploadError::NotSignedIn)
    ));
}
