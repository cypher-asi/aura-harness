use super::*;
use crate::uploads::{NewAttachment, UploadStore};
use crate::web::test_server::{Reply, TestServer};
use aura_core_types::attachments::AttachmentKind;
use std::path::Path;

const TOKEN: &str = "vercel_blob_rw_Test01_fake-secret";

fn private(root: &Path, api: &TestServer, origin: &TestServer) -> UploadStore {
    let mut blob = Blob::configure(TOKEN).unwrap();
    blob.api = api.url("/api/blob/").parse().unwrap();
    blob.origin = origin.url("/").parse().unwrap();
    UploadStore {
        root: root.into(),
        blob: Some(std::sync::Arc::new(tokio::sync::OnceCell::new_with(Some(
            blob,
        )))),
        env_token: None,
    }
}

fn original() -> NewAttachment<'static> {
    NewAttachment {
        name: "a #%.txt",
        media_type: "text/plain",
        kind: AttachmentKind::File,
        label: 1,
        data: b"one",
    }
}

async fn put_server(origin: &TestServer, reference: &AttachmentRef) -> TestServer {
    let receipt = serde_json::json!({
        "url": origin.url(&format!("/uploads/{}/a%20%23%25.txt", reference.upload_id)),
        "pathname": format!("uploads/{}/a #%.txt", reference.upload_id),
    });
    let reply = Reply::ok("application/json", receipt.to_string());
    TestServer::start(vec![("PUT /api/blob/", reply)]).await
}

fn check_put(api: &TestServer, put: &crate::web::test_server::Seen, key: &str) {
    assert_eq!(put.body, "one");
    let url = Url::parse(&api.url(&put.path_and_query)).unwrap();
    let mut query = url.query_pairs();
    let (param, pathname) = query.next().unwrap();
    assert_eq!(param, "pathname");
    assert_eq!(pathname, key);
    assert!(query.next().is_none());
    assert_eq!(put.header("x-vercel-blob-store-id"), Some("Test01"));
    assert_eq!(put.header("x-api-blob-request-attempt"), Some("0"));
    let id = put.header("x-api-blob-request-id").unwrap();
    let (millis, nonce) = id.strip_prefix("Test01:").unwrap().split_once(':').unwrap();
    assert!(millis.parse::<u64>().is_ok());
    assert!(!nonce.is_empty() && nonce.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(put.header("x-api-version"), Some("13"));
    assert_eq!(
        put.header("x-content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(put.header("x-allow-overwrite"), Some("0"));
    assert_eq!(put.header("x-add-random-suffix"), Some("0"));
    assert_eq!(put.header("x-vercel-blob-access"), Some("private"));
    assert_eq!(
        put.header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
}

#[tokio::test]
async fn puts_private_immutable_original_and_reads_from_another_root() {
    let root = tempfile::tempdir().unwrap();
    let reference = UploadStore::new(root.path())
        .stage_all(7, &[original()])
        .await
        .unwrap()
        .remove(0);
    let path = format!("/uploads/{}/a%20%23%25.txt", reference.upload_id);
    let origin = TestServer::start(vec![(&path, Reply::ok("text/plain", "one"))]).await;
    let api = put_server(&origin, &reference).await;
    let store = private(root.path(), &api, &origin);
    let blob = store.backend().await.unwrap().unwrap();
    blob.put(&reference, b"one").await.unwrap();
    let key = format!("uploads/{}/{}", reference.upload_id, reference.name);
    let put = &api.requests()[0];
    check_put(&api, put, &key);
    assert_eq!(store.read(&reference).await.unwrap(), b"one");
    assert_eq!(api.requests().len(), 1);

    let other = tempfile::tempdir().unwrap();
    let reader = private(other.path(), &api, &origin);
    assert_eq!(reader.read(&reference).await.unwrap(), b"one");
    reader.ensure_durable(&reference).await.unwrap();
    assert_eq!(
        origin.requests()[0].header("authorization"),
        put.header("authorization")
    );
    let mut wrong = reference.clone();
    wrong.bytes = 2;
    assert!(reader.read(&wrong).await.is_err());

    let moved = TestServer::start(vec![(&path, Reply::redirect(&api.url("/leak")))]).await;
    assert!(private(other.path(), &api, &moved)
        .read(&reference)
        .await
        .is_err());
    assert_eq!(api.requests().len(), 1);
}

#[tokio::test]
async fn failures_do_not_publish_refs_and_legacy_original_can_be_retried() {
    let root = tempfile::tempdir().unwrap();
    let uploads = root.path().join("uploads");
    let local_only = UploadStore::private(&uploads);
    let denied = TestServer::start(vec![("PUT /api/blob/", Reply::status(403, TOKEN))]).await;
    let store = private(&uploads, &denied, &denied);
    let err = store.stage_all(1, &[original()]).await.unwrap_err();
    assert!(!format!("{store:?} {err:?} {err}").contains(TOKEN));
    assert_eq!(err.to_string(), "private Blob: PUT rejected (HTTP 403)");
    let local = UploadStore::new(&uploads);
    let reference = local.stage_all(2, &[original()]).await.unwrap().remove(0);
    assert_eq!(local_only.read(&reference).await.unwrap(), b"one");
    local_only.ensure_durable(&reference).await.unwrap();
    assert!(store.ensure_durable(&reference).await.is_err());
    let api = put_server(&denied, &reference).await;
    private(&uploads, &api, &denied)
        .ensure_durable(&reference)
        .await
        .unwrap();
    assert_eq!(api.requests()[0].body, "one");
}

#[tokio::test]
async fn invalid_put_receipts_fail_without_disclosing_the_body() {
    let root = tempfile::tempdir().unwrap();
    let origin = TestServer::start(vec![]).await;
    let reference = UploadStore::new(root.path())
        .stage_all(7, &[original()])
        .await
        .unwrap()
        .remove(0);
    let url = origin.url(&format!("/uploads/{}/a%20%23%25.txt", reference.upload_id));
    let pathname = format!("uploads/{}/{}", reference.upload_id, reference.name);
    for body in [
        serde_json::json!({"url": url}).to_string(),
        serde_json::json!({"url": url, "pathname": "wrong"}).to_string(),
        serde_json::json!({"url": origin.url("/wrong"), "pathname": pathname}).to_string(),
        TOKEN.to_owned(),
        "{}".to_owned(),
        serde_json::json!({"url": "not a URL"}).to_string(),
        serde_json::json!({"url": format!("https://test01.public.blob.vercel-storage.com/{TOKEN}")}).to_string(),
        serde_json::json!({"url": origin.url("/uploads/wrong")}).to_string(),
    ] {
        let api = TestServer::start(vec![("PUT /api/blob/", Reply::ok("application/json", body))]).await;
        let store = private(root.path(), &api, &origin);
        let err = store.backend().await.unwrap().unwrap().put(&reference, b"one").await.unwrap_err();
        assert!(matches!(err, UploadError::Blob("invalid PUT response")));
    }
    assert!(origin.requests().is_empty());
}

#[test]
fn private_origin_requires_a_single_store_label() {
    let blob = Blob::configure(TOKEN).unwrap();
    assert_eq!(
        blob.origin.as_str(),
        "https://test01.private.blob.vercel-storage.com/"
    );
    assert!(Blob::configure("vercel_blob_rw_attacker.invalid/#_secret").is_err());
}

#[tokio::test]
async fn binary_original_survives_private_transport_on_cache_miss() {
    let root = tempfile::tempdir().unwrap();
    let bytes = b"\x00\xff\x80\r\n";
    let reference = UploadStore::new(root.path())
        .stage_all(
            7,
            &[NewAttachment {
                data: bytes,
                ..original()
            }],
        )
        .await
        .unwrap()
        .remove(0);
    let path = format!("/uploads/{}/a%20%23%25.txt", reference.upload_id);
    let origin =
        TestServer::start(vec![(&path, Reply::ok("application/octet-stream", bytes))]).await;
    let api = put_server(&origin, &reference).await;
    let other = tempfile::tempdir().unwrap();
    let store = private(other.path(), &api, &origin);
    store
        .backend()
        .await
        .unwrap()
        .unwrap()
        .put(&reference, bytes)
        .await
        .unwrap();
    assert_eq!(api.requests()[0].raw_body, bytes);
    assert_eq!(store.read(&reference).await.unwrap(), bytes);
}

fn env_token(token: &str) -> crate::uploads::BlobToken {
    crate::uploads::BlobToken::new(zeroize::Zeroizing::new(token.to_owned()))
}

#[tokio::test]
async fn the_env_token_is_used_without_a_token_file() {
    let data = tempfile::tempdir().unwrap();
    let store =
        UploadStore::private(data.path().join("uploads")).with_token(Some(env_token(TOKEN)));
    assert!(!format!("{store:?}").contains(TOKEN));
    let blob = store.backend().await.unwrap().unwrap();
    assert_eq!(blob.store_id, "Test01");

    let bad = UploadStore::private(data.path().join("uploads")).with_token(Some(env_token("nope")));
    let err = bad.backend().await.unwrap_err();
    assert!(matches!(
        err,
        UploadError::Blob("invalid token in private-blob.token")
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn the_token_file_wins_over_the_env_token() {
    use std::os::unix::fs::PermissionsExt;
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("private-blob.token");
    std::fs::write(&path, "vercel_blob_rw_FromFile_secret\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let store =
        UploadStore::private(data.path().join("uploads")).with_token(Some(env_token(TOKEN)));
    assert_eq!(store.backend().await.unwrap().unwrap().store_id, "FromFile");
}

#[tokio::test]
async fn a_rejection_names_vercels_error_code_but_not_the_body() {
    let root = tempfile::tempdir().unwrap();
    let body = serde_json::json!({"error": {"code": "store_not_found", "message": TOKEN}});
    let denied = TestServer::start(vec![(
        "PUT /api/blob/",
        Reply::status(400, &body.to_string()),
    )])
    .await;
    let store = private(root.path(), &denied, &denied);
    let err = store.stage_all(1, &[original()]).await.unwrap_err();
    assert_eq!(
        err.to_string(),
        "private Blob: PUT rejected (HTTP 400, store_not_found)"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn private_store_requires_a_restricted_regular_token_file() {
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};

    let data = tempfile::tempdir().unwrap();
    let root = data.path().join("uploads");
    let path = data.path().join("private-blob.token");
    fs::write(&path, format!("{TOKEN}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(UploadStore::private(&root).backend().await.is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(UploadStore::private(&root)
        .backend()
        .await
        .unwrap()
        .is_some());
    let target = data.path().join("secret");
    fs::rename(&path, &target).unwrap();
    symlink(target, path).unwrap();
    assert!(UploadStore::private(&root).backend().await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn private_stage_retries_after_token_is_installed() {
    use crate::uploads::provision_private_blob;

    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("private-blob.token");
    let mut store = UploadStore::private(data.path().join("uploads"));
    let attachments = [
        original(),
        NewAttachment {
            name: "picture.png",
            media_type: "image/png",
            kind: AttachmentKind::Image,
            label: 2,
            data: b"image bytes",
        },
    ];
    // No token yet: the uploads are kept on this computer only.
    let kept = store.stage_all(1, &attachments).await.unwrap();
    assert_eq!(store.read(&kept[1]).await.unwrap(), b"image bytes");
    assert!(store.backend().await.unwrap().is_none());

    provision_private_blob(data.path(), TOKEN.as_bytes()).unwrap();
    assert_private_install(data.path(), &path);

    // Initialize from disk on the same store, then redirect only this test's client.
    store.backend().await.unwrap().unwrap();
    let origin = TestServer::start(vec![]).await;
    let api = accepting_puts(&mut store, &origin).await;
    let refs = store.stage_all(2, &attachments).await.unwrap();
    let puts = api.requests();
    assert_eq!(refs.len(), attachments.len());
    assert_eq!(puts.len(), attachments.len());
    for ((reference, attachment), put) in refs.iter().zip(attachments).zip(puts) {
        assert_eq!(reference.kind, attachment.kind);
        assert_eq!(reference.name, attachment.name);
        assert_eq!(store.read(reference).await.unwrap(), attachment.data);
        assert_eq!(put.body.as_bytes(), attachment.data);
        assert_eq!(
            put.header("authorization"),
            Some(format!("Bearer {TOKEN}").as_str())
        );
    }
}

#[cfg(unix)]
#[test]
fn invalid_input_does_not_install_a_token() {
    use crate::uploads::provision_private_blob;
    let data = tempfile::tempdir().unwrap();
    for input in [
        "".to_owned(),
        "malformed".to_owned(),
        format!("{TOKEN}{}", "x".repeat(8192)),
    ] {
        assert!(provision_private_blob(data.path(), input.as_bytes()).is_err());
        assert!(!data.path().join("private-blob.token").exists());
    }
}

#[cfg(unix)]
async fn accepting_puts(store: &mut UploadStore, origin: &TestServer) -> TestServer {
    use std::sync::Arc;

    let base: Url = origin.url("/").parse().unwrap();
    let api = TestServer::respond(move |request| {
        let url = base.join(&request.path_and_query).unwrap();
        assert_eq!(request.method, "PUT");
        assert_eq!(url.path(), "/api/blob/");
        let (_, key) = url.query_pairs().find(|(k, _)| k == "pathname").unwrap();
        let mut object = base.clone();
        object
            .path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .extend(key.split('/'));
        Reply::ok(
            "application/json",
            serde_json::json!({"url": object.as_str(), "pathname": key}).to_string(),
        )
    })
    .await;
    let blob = Arc::get_mut(store.blob.as_mut().unwrap())
        .unwrap()
        .get_mut()
        .unwrap();
    blob.api = api.url("/api/blob/").parse().unwrap();
    blob.origin = origin.url("/").parse().unwrap();
    api
}

#[cfg(unix)]
fn assert_private_install(data: &Path, path: &Path) {
    use crate::uploads::provision_private_blob;
    use std::{fs, os::unix::fs::PermissionsExt};
    let entry = fs::symlink_metadata(path).unwrap();
    assert!(entry.is_file());
    assert!(matches!(entry.permissions().mode() & 0o7777, 0o400 | 0o600));
    let replacement = b"vercel_blob_rw_Other_another-secret";
    assert!(provision_private_blob(data, replacement.as_slice()).is_err());
    assert_eq!(fs::read_to_string(path).unwrap().trim_end(), TOKEN);
}
