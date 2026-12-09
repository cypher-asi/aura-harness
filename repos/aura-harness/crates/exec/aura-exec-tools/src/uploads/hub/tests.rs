//! The store against a mocked hub: the gateway's attachment endpoints
//! on a loopback [`TestServer`].

use super::*;
use crate::uploads::{NewAttachment, Staged, UploadStore};
use crate::web::test_server::{Reply, Seen, TestServer};
use aura_core_types::attachments::AttachmentKind;
use std::path::Path;
use std::sync::Mutex;

const JWT: &str = "header.payload.signature";

fn signed_in() -> TokenSource {
    Arc::new(|| Some(JWT.to_string()))
}

fn store(root: &Path, hub: &TestServer, token: TokenSource) -> UploadStore {
    UploadStore::new(root).with_hub(HubUploads::new(&hub.url("/"), token).unwrap())
}

fn image() -> NewAttachment<'static> {
    NewAttachment {
        name: "shot #1.png",
        media_type: "image/png",
        kind: AttachmentKind::Image,
        label: 1,
        data: b"\x89PNG\r\n\x1a\npixels",
    }
}

fn json(status: u16, body: &serde_json::Value) -> Reply {
    Reply {
        status,
        ..Reply::ok("application/json", body.to_string())
    }
}

fn refused(status: u16, code: &str) -> Reply {
    json(
        status,
        &serde_json::json!({"error": {"code": code, "message": "the secret body"}}),
    )
}

/// A hub that keeps what is PUT and serves it back.
async fn keeping_hub() -> TestServer {
    let kept: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
    TestServer::respond(move |seen: &Seen| {
        let path = seen.path_and_query.split('?').next().unwrap_or_default();
        let mut kept = kept.lock().unwrap();
        match seen.method.as_str() {
            "PUT" => {
                kept.push((path.to_string(), seen.raw_body.clone()));
                json(
                    201,
                    &serde_json::json!({"pathname": path, "bytes": seen.raw_body.len()}),
                )
            }
            _ => match kept.iter().find(|(p, _)| p == path) {
                Some((_, body)) => Reply::ok("application/octet-stream", body.clone()),
                None => refused(404, "NOT_FOUND"),
            },
        }
    })
    .await
}

#[tokio::test]
async fn stages_through_the_hub_and_reads_back_from_another_computer() {
    let hub = keeping_hub().await;
    let here = tempfile::tempdir().unwrap();
    let Staged { refs, kept_local } = store(here.path(), &hub, signed_in())
        .stage(7, &[image()])
        .await
        .unwrap();
    assert_eq!(kept_local, None);
    let reference = &refs[0];

    let put = &hub.requests()[0];
    assert_eq!(put.method, "PUT");
    assert_eq!(
        put.path_and_query,
        format!(
            "/v1/attachments/{}/shot%20%231.png?kind=image",
            reference.upload_id
        )
    );
    assert_eq!(
        put.header("authorization"),
        Some(format!("Bearer {JWT}").as_str())
    );
    assert_eq!(put.header("content-type"), Some("image/png"));
    assert_eq!(put.raw_body, image().data);

    let elsewhere = tempfile::tempdir().unwrap();
    let reader = store(elsewhere.path(), &hub, signed_in());
    assert_eq!(reader.read(reference).await.unwrap(), image().data);
    reader.ensure_durable(reference).await.unwrap();
    let mut wrong = reference.clone();
    wrong.bytes += 1;
    assert!(reader.read(&wrong).await.is_err());
}

#[tokio::test]
async fn a_hub_without_a_blob_token_keeps_the_upload_here_and_says_why() {
    let hub = TestServer::respond(move |_| refused(503, "BLOB_NOT_CONFIGURED")).await;
    let here = tempfile::tempdir().unwrap();
    let store = store(here.path(), &hub, signed_in());
    let staged = store.stage(7, &[image()]).await.unwrap();
    assert_eq!(staged.kept_local, Some(HubUnavailable::NotConfigured));
    assert!(staged
        .kept_local
        .unwrap()
        .to_string()
        .contains("BLOB_READ_WRITE_TOKEN"));
    assert_eq!(store.read(&staged.refs[0]).await.unwrap(), image().data);
    store.ensure_durable(&staged.refs[0]).await.unwrap();
}

#[tokio::test]
async fn signed_out_never_calls_the_hub() {
    let hub = keeping_hub().await;
    let here = tempfile::tempdir().unwrap();
    let staged = store(here.path(), &hub, Arc::new(|| None))
        .stage(7, &[image()])
        .await
        .unwrap();
    assert_eq!(staged.kept_local, Some(HubUnavailable::SignedOut));
    assert!(hub.requests().is_empty());
}

#[tokio::test]
async fn unavailable_hubs_keep_uploads_here() {
    let cases = [
        (Reply::status(404, "Not Found"), HubUnavailable::Unsupported),
        (Reply::status(405, ""), HubUnavailable::Unsupported),
        (refused(401, "UNAUTHORIZED"), HubUnavailable::SignInRefused),
    ];
    for (reply, why) in cases {
        let hub = TestServer::respond(move |_| reply.clone()).await;
        let here = tempfile::tempdir().unwrap();
        let staged = store(here.path(), &hub, signed_in())
            .stage(7, &[image()])
            .await
            .unwrap();
        assert_eq!(staged.kept_local, Some(why));
    }
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead = format!("http://{}/", closed.local_addr().unwrap());
    drop(closed);
    let here = tempfile::tempdir().unwrap();
    let staged = UploadStore::new(here.path())
        .with_hub(HubUploads::new(&dead, signed_in()).unwrap())
        .stage(7, &[image()])
        .await
        .unwrap();
    assert_eq!(staged.kept_local, Some(HubUnavailable::Unreachable));
}

#[tokio::test]
async fn a_refusal_fails_staging_without_the_body_or_the_sign_in() {
    let hub = TestServer::respond(|_| refused(413, "PAYLOAD_TOO_LARGE")).await;
    let here = tempfile::tempdir().unwrap();
    let err = store(here.path(), &hub, signed_in())
        .stage(7, &[image()])
        .await
        .unwrap_err();
    let shown = format!("{err} {err:?}");
    assert_eq!(
        err.to_string(),
        "the hub refused the upload (HTTP 413, PAYLOAD_TOO_LARGE)"
    );
    assert!(!shown.contains("secret") && !shown.contains(JWT));

    let broken = TestServer::respond(|_| Reply::status(502, "upstream secret")).await;
    let err = store(here.path(), &broken, signed_in())
        .stage(8, &[image()])
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "the hub refused the upload (HTTP 502)");
}

#[tokio::test]
async fn a_redirect_is_never_followed() {
    let elsewhere = keeping_hub().await;
    let target = elsewhere.url("/v1/attachments");
    let hub = TestServer::respond(move |_| Reply::redirect(&target)).await;
    let here = tempfile::tempdir().unwrap();
    assert!(store(here.path(), &hub, signed_in())
        .stage(7, &[image()])
        .await
        .is_err());
    assert!(elsewhere.requests().is_empty());
}

#[tokio::test]
async fn a_missing_object_on_the_hub_is_a_local_miss() {
    let hub = keeping_hub().await;
    let staged = UploadStore::new(tempfile::tempdir().unwrap().path())
        .stage(7, &[image()])
        .await
        .unwrap();
    let reader = store(tempfile::tempdir().unwrap().path(), &hub, signed_in());
    let err = reader.read(&staged.refs[0]).await.unwrap_err();
    assert!(matches!(err, UploadError::Io { .. }), "{err:?}");
}

#[test]
fn only_http_hub_urls_are_taken() {
    for base in ["file:///tmp", "mailto:x@y", "not a url"] {
        assert!(HubUploads::new(base, signed_in()).is_err(), "{base}");
    }
    let hub = HubUploads::new("https://hub.test/base/", signed_in()).unwrap();
    assert!(!format!("{hub:?}").contains(JWT));
}
