//! Publishing and fetching media against a fake of aura-api's media
//! store, which keeps parts and manifests as aura-api does.

use super::super::SignIn;
use super::*;
use crate::web::test_server::{Reply, Seen, TestServer};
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

/// aura-api's media routes, kept in `kept`.
fn media_store(kept: &Kept, seen: &Seen) -> Reply {
    if seen.header("authorization") != Some(&format!("Bearer {TOKEN}")) {
        return json(401, &serde_json::json!({"error": {"code": "UNAUTHORIZED"}}));
    }
    let path = seen.path_and_query.clone();
    let mut kept = kept.lock().unwrap();
    match (seen.method.as_str(), path.contains("/parts/")) {
        ("PUT", true) => {
            let bytes = seen.raw_body.len();
            assert!(bytes as u64 <= PART_BYTES, "a part over 4 MiB");
            kept.insert(path, seen.raw_body.clone());
            json(201, &serde_json::json!({ "bytes": bytes }))
        }
        ("PUT", false) => {
            let new: serde_json::Value = serde_json::from_slice(&seen.raw_body).unwrap();
            let bytes = new["bytes"].as_u64().unwrap();
            let manifest = serde_json::json!({
                "bytes": bytes,
                "content_type": new["content_type"],
                "sha256": new["sha256"],
                "part_bytes": PART_BYTES,
                "parts": bytes.div_ceil(PART_BYTES),
            });
            kept.insert(path, manifest.to_string().into_bytes());
            json(201, &manifest)
        }
        _ => kept.get(&path).map_or_else(
            || json(404, &serde_json::json!({"error": {"code": "NOT_FOUND"}})),
            |bytes| Reply::ok("application/octet-stream", bytes.clone()),
        ),
    }
}

async fn fake() -> (TestServer, Kept) {
    let kept = Kept::default();
    let store = Arc::clone(&kept);
    let server = TestServer::respond(move |seen: &Seen| media_store(&store, seen)).await;
    (server, kept)
}

/// The fetches left half-written in `dir`.
fn partials(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".partial"))
        .collect()
}

fn api(server: &TestServer, token: Option<&'static str>) -> UploadApi {
    UploadApi::new(&server.url("/"), Arc::new(Fixed(token))).unwrap()
}

/// An MP4 a little over two parts long, with a recognisable pattern.
fn clip() -> Vec<u8> {
    let mut bytes = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2".to_vec();
    let len = usize::try_from(PART_BYTES * 2 + 1000).unwrap();
    bytes.extend((bytes.len()..len).map(|i| u8::try_from(i % 251).unwrap()));
    bytes
}

#[tokio::test]
async fn a_clip_goes_up_in_parts_and_comes_back_whole() {
    let (server, _kept) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my clip.mp4");
    let bytes = clip();
    std::fs::write(&path, &bytes).unwrap();
    let api = api(&server, Some(TOKEN));

    let published = api.publish_media(&path, 1_764_590_000_000).await.unwrap();
    assert_eq!(published.format, MediaFormat::Mp4);
    assert_eq!(published.bytes, bytes.len() as u64);
    assert_eq!(published.link.name, "my clip.mp4");
    let requests = server.requests();
    let puts: Vec<&str> = requests.iter().map(|r| r.path_and_query.as_str()).collect();
    let root = format!(
        "/v1/media/{}/my%20clip.mp4",
        published.link.media_id.as_str()
    );
    assert_eq!(
        puts,
        [
            format!("{root}/parts/0"),
            format!("{root}/parts/1"),
            format!("{root}/parts/2"),
            root.clone(),
        ]
    );
    let manifest: serde_json::Value = serde_json::from_slice(&requests[3].raw_body).unwrap();
    assert_eq!(manifest["content_type"], "video/mp4");

    let dest = dir.path().join("cache").join("clip.mp4");
    let fetched = api.fetch_media(&published.link, &dest).await.unwrap();
    assert_eq!(fetched, bytes.len() as u64);
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    assert!(partials(dest.parent().unwrap()).is_empty());
}

#[tokio::test]
async fn only_an_authorized_consumer_can_fetch_after_the_producer_is_gone() {
    // A synthetic 1x1 grayscale PNG.
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0:~\x9bU\
                \0\0\0\nIDATx\x9cc`\0\0\0\x02\0\x01H\xaf\xa4q\0\0\0\0IEND\xaeB`\x82";
    let (server, _kept) = fake().await;
    let producer = tempfile::tempdir().unwrap();
    let source = producer.path().join("render.png");
    std::fs::write(&source, png).unwrap();
    let published = api(&server, Some(TOKEN))
        .publish_media(&source, 1_764_590_000_000)
        .await
        .unwrap();
    assert_eq!(published.format, MediaFormat::Png);
    assert_eq!(published.bytes, png.len() as u64);
    producer.close().unwrap();
    assert!(!source.parent().unwrap().exists());

    // Only the serialized link crosses over. Production generates the id suffix.
    let link = MediaLink::parse(&published.link.to_string()).unwrap();
    assert!(link.media_id.as_str().starts_with("1764590000000-"));
    assert_eq!(link.name, "render.png");
    let consumer = tempfile::tempdir().unwrap();
    let dest = consumer.path().join(&link.name);
    let denied = api(&server, Some("wrong-token"));
    assert!(matches!(
        denied.fetch_media(&link, &dest).await,
        Err(UploadError::ApiUnauthorized)
    ));
    assert!(!dest.exists() && partials(consumer.path()).is_empty());

    let authorized = api(&server, Some(TOKEN));
    let fetched = authorized.fetch_media(&link, &dest).await.unwrap();
    assert_eq!(fetched, png.len() as u64);
    assert_eq!(std::fs::read(&dest).unwrap(), png.as_slice());
    assert!(partials(consumer.path()).is_empty());

    let requests = server.requests();
    let routes: Vec<_> = requests
        .iter()
        .map(|r| (r.method.as_str(), r.path_and_query.as_str()))
        .collect();
    let root = format!("/v1/media/{}/render.png", link.media_id.as_str());
    let part = format!("{root}/parts/0");
    assert_eq!(
        routes,
        [
            ("PUT", part.as_str()),
            ("PUT", root.as_str()),
            ("GET", root.as_str()),
            ("GET", root.as_str()),
            ("GET", part.as_str()),
        ]
    );
    assert_eq!(
        requests[2].header("authorization"),
        Some("Bearer wrong-token")
    );
}

#[tokio::test]
async fn what_isnt_media_is_never_sent() {
    let (server, _kept) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let api = api(&server, Some(TOKEN));
    for (name, bytes) in [
        ("notes.txt", b"hello".to_vec()),
        ("run.mp4", b"#!/bin/sh\nrm -rf /\n".to_vec()),
        ("empty.mp4", Vec::new()),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        let error = api.publish_media(&path, 1).await.unwrap_err();
        assert!(
            matches!(error, UploadError::NotMedia { .. }),
            "{name}: {error}"
        );
    }
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn without_a_sign_in_nothing_is_sent() {
    let (server, _kept) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.mp4");
    std::fs::write(&path, b"\0\0\0\x18ftypisom").unwrap();
    let api = api(&server, None);
    assert!(matches!(
        api.publish_media(&path, 1).await,
        Err(UploadError::SignInNeeded)
    ));
    let link = MediaLink::new(UploadId::parse("1-abc").unwrap(), "clip.mp4").unwrap();
    assert!(matches!(
        api.fetch_media(&link, &dir.path().join("out.mp4")).await,
        Err(UploadError::SignInNeeded)
    ));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_part_that_differs_leaves_nothing_behind() {
    let (server, kept) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.mp4");
    std::fs::write(&path, clip()).unwrap();
    let api = api(&server, Some(TOKEN));
    let published = api.publish_media(&path, 1).await.unwrap();

    // The same size, other bytes: only the SHA-256 tells.
    for (key, bytes) in kept.lock().unwrap().iter_mut() {
        if key.ends_with("/parts/1") {
            bytes[10] ^= 0xff;
        }
    }
    let dest = dir.path().join("out.mp4");
    let error = api.fetch_media(&published.link, &dest).await.unwrap_err();
    assert!(error.to_string().contains("SHA-256"), "{error}");
    assert!(!dest.exists() && partials(dir.path()).is_empty());

    // A part cut short is refused by its size.
    for (key, bytes) in kept.lock().unwrap().iter_mut() {
        if key.ends_with("/parts/2") {
            bytes.pop();
        }
    }
    let error = api.fetch_media(&published.link, &dest).await.unwrap_err();
    assert!(error.to_string().contains("size"), "{error}");
    assert!(partials(dir.path()).is_empty());
}

#[test]
fn two_fetches_of_one_file_write_apart() {
    let dest = std::path::Path::new("/cache/clip.mp4");
    let (a, b) = (partial_path(dest), partial_path(dest));
    assert_ne!(a, b);
    assert_eq!(a.parent(), dest.parent());
    let name = a.file_name().unwrap().to_string_lossy().into_owned();
    assert!(
        name.starts_with(".clip.mp4.") && name.ends_with(".partial"),
        "{name}"
    );
}

#[test]
fn only_a_sound_manifest_is_fetched_by() {
    let sound = |bytes, part_bytes, parts| Manifest {
        bytes,
        sha256: "a".repeat(64),
        part_bytes,
        parts,
    };
    assert!(sound(PART_BYTES + 1, PART_BYTES, 2).is_sound());
    assert!(!sound(PART_BYTES + 1, PART_BYTES, 1).is_sound());
    assert!(!sound(0, PART_BYTES, 0).is_sound());
    assert!(!sound(MAX_MEDIA_BYTES + 1, PART_BYTES, 65).is_sound());
    assert!(!sound(10, 0, 0).is_sound());
    assert!(!sound(10, PART_BYTES * 2, 1).is_sound());
    let mut bad_hash = sound(10, PART_BYTES, 1);
    bad_hash.sha256 = "z".repeat(64);
    assert!(!bad_hash.is_sound());
}
