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
            Ok(blob),
        )))),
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
    assert_eq!(put.body, "one");
    let url = Url::parse(&api.url(&put.path_and_query)).unwrap();
    assert_eq!(url.query_pairs().next().unwrap().1, key);
    assert_eq!(put.header("x-allow-overwrite"), Some("0"));
    assert_eq!(put.header("x-add-random-suffix"), Some("0"));
    assert_eq!(put.header("x-vercel-blob-access"), Some("private"));
    assert_eq!(
        put.header("authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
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
    let unavailable = UploadStore::private(&uploads);
    assert!(unavailable.stage_all(1, &[original()]).await.is_err());
    let denied = TestServer::start(vec![("PUT /api/blob/", Reply::status(403, TOKEN))]).await;
    let store = private(&uploads, &denied, &denied);
    let err = store.stage_all(1, &[original()]).await.unwrap_err();
    assert!(!format!("{store:?} {err:?} {err}").contains(TOKEN));
    let local = UploadStore::new(&uploads);
    let reference = local.stage_all(2, &[original()]).await.unwrap().remove(0);
    assert_eq!(unavailable.read(&reference).await.unwrap(), b"one");
    assert!(unavailable.ensure_durable(&reference).await.is_err());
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
    for body in [
        TOKEN.to_owned(),
        "{}".to_owned(),
        serde_json::json!({"url": "not a URL"}).to_string(),
        serde_json::json!({"url": format!("https://test01.public.blob.vercel-storage.com/{TOKEN}")}).to_string(),
        serde_json::json!({"url": origin.url("/uploads/wrong")}).to_string(),
    ] {
        let api = TestServer::start(vec![("PUT /api/blob/", Reply::ok("application/json", body))]).await;
        let err = private(root.path(), &api, &origin).stage_all(1, &[original()]).await.unwrap_err();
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
