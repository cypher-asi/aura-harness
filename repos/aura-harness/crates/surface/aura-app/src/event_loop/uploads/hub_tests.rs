//! Staging through the hub: a mocked gateway with its attachment
//! endpoints, as the app's production store reaches it.

use super::*;
use aura_ui::events::AttachmentKind;
use axum::extract::Path as UrlPath;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::put;
use axum::{Json, Router};
use std::collections::HashMap;
use std::sync::Mutex;

const JWT: &str = "zos.session.token";

type Kept = Arc<Mutex<HashMap<String, Vec<u8>>>>;

/// A gateway answering every attachment request with `status` and
/// `code`, or keeping and serving objects when `status` is `None`.
async fn gateway(status: Option<(StatusCode, &'static str)>) -> (String, Kept) {
    let kept: Kept = Arc::default();
    let store = Arc::clone(&kept);
    let fetch = Arc::clone(&kept);
    let refused = move || {
        status.map(|(status, code)| {
            let body = serde_json::json!({"error": {"code": code, "message": "no"}});
            (status, Json(body))
        })
    };
    let refused_get = refused.clone();
    let app = Router::new().route(
        "/v1/attachments/{id}/{name}",
        put(
            move |UrlPath((id, name)): UrlPath<(String, String)>,
                  headers: HeaderMap,
                  body: axum::body::Bytes| async move {
                if let Some(refusal) = refused() {
                    return Err(refusal);
                }
                assert_eq!(headers["authorization"], format!("Bearer {JWT}").as_str());
                let bytes = body.len();
                store
                    .lock()
                    .unwrap()
                    .insert(format!("{id}/{name}"), body.to_vec());
                Ok((
                    StatusCode::CREATED,
                    Json(serde_json::json!({"bytes": bytes})),
                ))
            },
        )
        .get(
            move |UrlPath((id, name)): UrlPath<(String, String)>| async move {
                if let Some(refusal) = refused_get() {
                    return Err(refusal);
                }
                let kept = fetch.lock().unwrap().get(&format!("{id}/{name}")).cloned();
                kept.ok_or((
                    StatusCode::NOT_FOUND,
                    Json(serde_json::json!({"error": {"code": "NOT_FOUND", "message": "no"}})),
                ))
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.ok() });
    (url, kept)
}

fn on_hub(data: &Path, url: &str) -> UploadStore {
    let token: TokenSource = Arc::new(|| Some(JWT.to_string()));
    store_in(data).with_hub(HubUploads::new(url, token).unwrap())
}

fn shot() -> Attachment {
    Attachment {
        kind: AttachmentKind::Image,
        name: "shot.png".to_string(),
        media_type: "image/png".to_string(),
        data: b"\x89PNG\r\n\x1a\n".as_slice().into(),
        label: 1,
    }
}

#[tokio::test]
async fn an_image_stored_on_the_hub_reaches_a_node_from_another_computer() {
    let (url, kept) = gateway(None).await;
    let data = tempfile::tempdir().unwrap();
    let store = on_hub(data.path(), &url);
    let sent = [shot()];

    let staged = stage_in(&store, &sent).await;

    let commands = staged_commands(&store, &sent, &staged);
    assert!(
        matches!(
            commands.as_slice(),
            [UiCommand::Uploads(UploadOutcome::Stored(_))]
        ),
        "stored, no error: {commands:?}"
    );
    let refs = staged.unwrap().refs;
    assert_eq!(kept.lock().unwrap().len(), 1);
    let elsewhere = tempfile::tempdir().unwrap();
    let (wire, failed) = for_node(&on_hub(elsewhere.path(), &url), &refs).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(wire[0].data, "iVBORw0KGgo=");
}

#[tokio::test]
async fn a_hub_without_a_blob_token_sends_the_message_and_shows_an_error() {
    let (url, _) = gateway(Some((
        StatusCode::SERVICE_UNAVAILABLE,
        "BLOB_NOT_CONFIGURED",
    )))
    .await;
    let data = tempfile::tempdir().unwrap();
    let store = on_hub(data.path(), &url);
    let sent = [shot()];

    let staged = stage_in(&store, &sent).await;

    let commands = staged_commands(&store, &sent, &staged);
    let [UiCommand::Uploads(UploadOutcome::Stored(views)), UiCommand::ShowError(error)] =
        commands.as_slice()
    else {
        panic!("stored and an error: {commands:?}");
    };
    assert_eq!(views.len(), 1);
    assert!(error.contains("BLOB_READ_WRITE_TOKEN"), "{error}");
    assert!(error.contains("kept on this computer only"), "{error}");
    let refs = staged.unwrap().refs;
    let workspace = tempfile::tempdir().unwrap();
    let delivered = deliver_local(&store, workspace.path(), &refs).await;
    assert_eq!(delivered.images.len(), 1, "{:?}", delivered.failed);
}

#[tokio::test]
async fn a_refusal_leaves_the_message_unsent_and_says_why() {
    let (url, _) = gateway(Some((
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "UNSUPPORTED_MEDIA_TYPE",
    )))
    .await;
    let data = tempfile::tempdir().unwrap();
    let store = on_hub(data.path(), &url);
    let sent = [shot()];

    let staged = stage_in(&store, &sent).await;

    let commands = staged_commands(&store, &sent, &staged);
    let [UiCommand::Uploads(UploadOutcome::Failed { reason, .. })] = commands.as_slice() else {
        panic!("a failure: {commands:?}");
    };
    assert_eq!(
        reason,
        "the hub refused the upload (HTTP 415, UNSUPPORTED_MEDIA_TYPE)"
    );
    assert!(!reason.contains(JWT));
}
