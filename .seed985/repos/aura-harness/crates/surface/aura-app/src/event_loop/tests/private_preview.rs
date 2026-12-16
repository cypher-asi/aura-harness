//! Exercise the app side of a private chat click with independent app fixtures.
use super::{borrowed, fixture, loop_state, UiCommand};
use crate::event_loop::uploads::media::{fetch_for_ui, markdown_link, publish, Placed};
use aura_core_types::media::MediaLink;
use aura_exec_tools::uploads::{SignIn, UploadApi, UploadError};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

struct Session(&'static str);

#[async_trait::async_trait]
impl SignIn for Session {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        Some(Zeroizing::new(self.0.to_owned()))
    }
}

type Store = Arc<Mutex<HashMap<String, Bytes>>>;

// The fixture image fits in one part. Preserve the publisher's checksum and
// serve only bytes actually uploaded, keyed by the full request path.
async fn store(
    State(files): State<Store>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Bytes, StatusCode> {
    if headers
        .get("authorization")
        .is_none_or(|h| h != "Bearer owner")
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let path = uri.path();
    let mut files = files.lock().unwrap();
    if method == Method::GET {
        return files.get(path).cloned().ok_or(StatusCode::NOT_FOUND);
    }
    let value = if path.contains("/parts/") {
        body
    } else {
        let mut manifest: serde_json::Value = serde_json::from_slice(&body).unwrap();
        manifest["part_bytes"] = (4 * 1024 * 1024).into();
        manifest["parts"] = 1.into();
        Bytes::from(manifest.to_string())
    };
    let receipt = serde_json::json!({"bytes": value.len()});
    files.insert(path.to_owned(), value);
    Ok(Bytes::from(receipt.to_string()))
}

async fn publish_then_delete(origin: &str, png: &[u8]) -> String {
    let (producer, _) = fixture();
    let api = UploadApi::new(origin, Arc::new(Session("owner"))).unwrap();
    producer.hub.inbox.uploads_api.set(api).unwrap();
    let path = producer.workspace.join("render.png");
    tokio::fs::write(&path, png).await.unwrap();
    let published = publish(&producer.hub, &path, Placed::Copy).await.unwrap();
    let data = producer.hub.registry.lock().unwrap().data_dir().to_owned();
    let workspace = producer.workspace.clone();
    drop(producer);
    assert!(!workspace.exists() && !data.exists());
    markdown_link(&published.link)
}

async fn preview(origin: &str, markdown: &str, session: Session) -> Result<Vec<u8>, String> {
    let (consumer, mut commands) = fixture();
    let api = UploadApi::new(origin, Arc::new(session)).unwrap();
    consumer.hub.inbox.uploads_api.set(api).unwrap();
    let url = markdown
        .split_once("](")
        .unwrap()
        .1
        .strip_suffix(')')
        .unwrap();
    let media = MediaLink::parse(url).unwrap();
    let data = consumer.hub.registry.lock().unwrap().data_dir().to_owned();
    let cache = data
        .join("media-cache")
        .join(media.media_id.as_str())
        .join("render.png");
    assert!(!cache.exists());
    let mut b = borrowed(&consumer);
    fetch_for_ui(&loop_state(&consumer, &mut b), url.to_owned());
    let reply = tokio::time::timeout(Duration::from_secs(10), commands.recv())
        .await
        .unwrap();
    let Some(UiCommand::MediaFetched(reply)) = reply else {
        panic!("expected the preview result");
    };
    assert_eq!(reply.link, url);
    match reply.result {
        Ok(path) => {
            assert_eq!(path, cache);
            Ok(tokio::fs::read(path).await.unwrap())
        }
        Err(error) => {
            assert!(!cache.exists());
            Err(error)
        }
    }
}

#[tokio::test]
async fn only_the_owner_can_preview_from_a_fresh_app_after_workspace_deletion() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .route("/v1/media/{*key}", axum::routing::get(store).put(store))
        .with_state(Store::default());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(37, 23)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let markdown = publish_then_delete(&origin, png.get_ref()).await;
    assert_eq!(
        preview(&origin, &markdown, Session("other"))
            .await
            .unwrap_err(),
        UploadError::ApiUnauthorized.to_string()
    );
    assert_eq!(
        preview(&origin, &markdown, Session("owner")).await.unwrap(),
        png.into_inner()
    );
    server.abort();
}
