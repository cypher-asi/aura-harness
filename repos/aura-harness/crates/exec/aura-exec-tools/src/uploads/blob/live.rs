//! Operator-only: from the harness workspace, against an intentionally selected private store:
//!
//! ```sh
//! AURA_BLOB_SMOKE_DATA_DIR=/absolute/hub/data cargo test -p aura-exec-tools --lib uploads::blob::live::private_round_trip -- --ignored --exact --nocapture
//! ```
//!
//! `.env.local` is not runtime configuration: do not source it or export a token.
//! Use the already provisioned hub `private-blob.token` in place. The cache is
//! disposable, but the PUT and delete are real. After a confirmed PUT we attempt
//! cleanup even if a check fails. Interruption, an ambiguous PUT, or a failed
//! delete can leave the object behind. Inspect the printed unique filename and
//! remove only that run's object; never clear the uploads prefix.

use super::*;
use crate::uploads::{NewAttachment, UploadStore};
use aura_core_types::attachments::AttachmentKind;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[tokio::test]
#[ignore = "operator only: writes and deletes a real private Blob"]
async fn private_round_trip() -> Result<(), Box<dyn std::error::Error>> {
    let hub = PathBuf::from(
        std::env::var_os("AURA_BLOB_SMOKE_DATA_DIR").ok_or("select a hub data directory")?,
    );
    if !hub.is_absolute() {
        return Err("select an absolute hub data directory".into());
    }
    let cache = tempfile::tempdir()?;
    if cache
        .path()
        .canonicalize()?
        .starts_with(hub.canonicalize()?)
    {
        return Err("select a temporary directory outside the hub data directory".into());
    }
    // Initialize exactly as the hub does, then share only its initialized backend.
    let hub_store = UploadStore::private(hub.join("uploads"));
    let blob = hub_store
        .backend()
        .await?
        .ok_or("private backend missing")?;
    let store = UploadStore {
        root: cache.path().join("uploads"),
        blob: hub_store.blob.clone(),
        env_token: None,
    };
    let name = format!("aura-smoke-{}.bin", uuid::Uuid::new_v4());
    eprintln!("Smoke object filename: {name}");
    let data = b"\x00aura\xff\x80\r\n";
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let reference = store
        .stage_all(
            now.try_into()?,
            &[NewAttachment {
                name: &name,
                media_type: "application/octet-stream",
                kind: AttachmentKind::File,
                label: 1,
                data,
            }],
        )
        .await?
        .remove(0);
    let url = blob.object_url(&reference)?;
    eprintln!("Smoke object path: {}", url.path());
    let checked = check_download(&store, blob, &reference, &url, data).await;
    delete_fixture(blob, &reference, &url).await?;
    checked
}

async fn check_download(
    store: &UploadStore,
    blob: &Blob,
    reference: &AttachmentRef,
    url: &Url,
    data: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let status = blob
        .client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| "anonymous GET failed")?
        .status();
    if !matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ) {
        return Err(format!("expected anonymous denial, got {status}").into());
    }
    tokio::fs::remove_file(store.path_of(reference)?).await?;
    if store.read(reference).await? != data {
        return Err("remote bytes differ".into());
    }
    Ok(())
}

async fn delete_fixture(
    blob: &Blob,
    reference: &AttachmentRef,
    url: &Url,
) -> Result<(), Box<dyn std::error::Error>> {
    // No list/prefix operation and no deletion target taken from service output.
    let deletion = blob
        .api_request(blob.client.post(blob.api.join("delete")?))
        .json(&serde_json::json!({"urls": [url.as_str()]}))
        .send()
        .await
        .map_err(|_| "smoke object deletion failed")?;
    if !deletion.status().is_success() {
        return Err(format!("smoke object deletion rejected: {}", deletion.status()).into());
    }
    if blob.get(reference).await?.is_some() {
        return Err("smoke object still readable after deletion".into());
    }
    Ok(())
}
