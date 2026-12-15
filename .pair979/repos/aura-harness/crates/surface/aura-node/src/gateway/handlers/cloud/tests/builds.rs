//! The cloud build cache a runner's node serves: a build's capability
//! opens that build alone, and nothing else on the node.

use super::super::builds::serve;
use super::support::{claim, cloud_state, NODE_TOKEN};
use crate::gateway::{create_router, RouterState};
use aura_engine_cloud::build_cache::store::Published;
use aura_engine_cloud::build_cache::{capability, CacheStore};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::sync::Arc;
use tower::util::ServiceExt;

/// `GET uri` with `bearer`: its status and body.
async fn get(state: &RouterState, uri: &str, bearer: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("GET")
        .uri(uri)
        .header("authorization", format!("Bearer {bearer}"))
        .body(Body::empty())
        .expect("request");
    let response = create_router(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, bytes.to_vec())
}

/// A claimed node serving a cache with one published build; the cache
/// and the build's id.
fn serving(dir: &std::path::Path) -> (RouterState, Arc<CacheStore>, String) {
    let state = cloud_state(dir);
    claim(&state);
    let binary = dir.join("aura");
    std::fs::write(&binary, b"a cached aura").expect("write");
    let store = Arc::new(CacheStore::open(&dir.join("builds")).expect("cache"));
    let record = store
        .publish(Published {
            commit: "c0ffee",
            dir: "repos/aura-harness",
            binary: &binary,
            now_ms: 1,
        })
        .expect("publish");
    serve(&state, Arc::clone(&store));
    (state, store, record.build)
}

#[tokio::test]
async fn a_builds_capability_fetches_it_packed_and_marks_it_used() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (state, store, build) = serving(dir.path());
    let bearer = capability(store.key(), &build);
    let uri = format!("/v1/builds/{build}/packed");
    let (status, body) = get(&state, &uri, &bearer).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        std::fs::read(store.packed_path(&build)).expect("packed")
    );
    for _ in 0..100 {
        if store.get(&build).is_some_and(|r| r.used_ms > 1) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("serving the build didn't mark it used");
}

#[tokio::test]
async fn a_capability_opens_no_other_build_and_no_other_route() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (state, store, build) = serving(dir.path());
    let bearer = capability(store.key(), &build);
    let other = "0123456789abcdef";
    let (status, _) = get(&state, &format!("/v1/builds/{other}/packed"), &bearer).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get(&state, "/v1/queue/page", &bearer).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get(&state, "/v1/host", &bearer).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = get(&state, &format!("/v1/builds/{build}/packed"), "guess").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_build_the_cache_lacks_is_a_404_even_for_its_capability() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (state, store, _) = serving(dir.path());
    let missing = "0123456789abcdef";
    let bearer = capability(store.key(), missing);
    let (status, _) = get(&state, &format!("/v1/builds/{missing}/packed"), &bearer).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get(&state, &format!("/v1/builds/{missing}/packed"), NODE_TOKEN).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "the hub's token reads it too"
    );
}

/// Push `binary` into `store` as a hub does, its manifest saying
/// `sha256`; its build id.
fn push(store: &CacheStore, binary: &[u8], sha256: &str) -> String {
    use aura_engine_cloud::build_cache::intake::{
        incoming_manifest, incoming_packed, PushedManifest,
    };
    let build = aura_engine_cloud::fleet::build_digest(binary);
    let packed = aura_engine_cloud::build_cache::store::pack(binary).expect("pack");
    std::fs::write(store.dir().join(incoming_packed(&build)), &packed).expect("write");
    let manifest = PushedManifest {
        build: build.clone(),
        sha256: sha256.to_string(),
        packed_size: packed.len() as u64,
    };
    let json = serde_json::to_vec(&manifest).expect("json");
    std::fs::write(store.dir().join(incoming_manifest(&build)), json).expect("write");
    build
}

#[tokio::test]
async fn a_pushed_build_is_served_from_its_first_fetch() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (state, store, _) = serving(dir.path());
    let binary = b"an aura a hub pushed";
    let sha256 = aura_engine_cloud::build_cache::sha256_hex(binary);
    let build = push(&store, binary, &sha256);
    let bearer = capability(store.key(), &build);
    let (status, body) = get(&state, &format!("/v1/builds/{build}/packed"), &bearer).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        std::fs::read(store.packed_path(&build)).expect("kept")
    );
    let record = store.get(&build).expect("indexed");
    assert_eq!(
        record.origin,
        aura_engine_cloud::build_cache::BuildOrigin::Pushed
    );
}

#[tokio::test]
async fn a_pushed_build_that_fails_its_checks_is_a_404() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (state, store, _) = serving(dir.path());
    let build = push(&store, b"an aura a hub pushed", &"a".repeat(64));
    let bearer = capability(store.key(), &build);
    let (status, _) = get(&state, &format!("/v1/builds/{build}/packed"), &bearer).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(store.get(&build).is_none());
}
