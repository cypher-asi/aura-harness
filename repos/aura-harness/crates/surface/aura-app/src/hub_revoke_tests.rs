use super::*;
use aura_engine_cloud::FakeProvider;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A stub of aura-api's hub routes: one cloud hub, and the grants revoked.
async fn stub(hub: Option<Value>) -> (String, Arc<Mutex<Vec<String>>>) {
    let revoked = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/v1/hub",
            get(move || {
                let hub = hub.clone();
                async move {
                    match hub {
                        Some(hub) => (StatusCode::OK, Json(json!({ "hub": hub }))),
                        None => (StatusCode::NOT_FOUND, Json(json!({}))),
                    }
                }
            }),
        )
        .route(
            "/v1/hub/grants/{hub_id}",
            delete(
                |State(revoked): State<Arc<Mutex<Vec<String>>>>, Path(hub_id): Path<String>| async move {
                    revoked.lock().unwrap().push(hub_id);
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .with_state(Arc::clone(&revoked));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (origin, revoked)
}

#[tokio::test]
async fn the_grant_is_revoked_and_the_hubs_machine_stopped() {
    let hub = json!({ "hub_id": "h1", "state": "active", "machine": "aura-hub-1" });
    let (origin, revoked) = stub(Some(hub)).await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let fake = FakeProvider::new();
    let done = revoke(&device, "zid", Some(&fake)).await.unwrap();
    assert_eq!(revoked.lock().unwrap().as_slice(), ["h1"]);
    assert_eq!(fake.calls_matching("Hibernate"), ["Hibernate(aura-hub-1)"]);
    let (machine, _) = done.machine.clone().unwrap();
    assert_eq!(machine, "aura-hub-1");
    let said = describe(&done);
    assert!(said.contains("Revoked hub h1"), "{said}");
    assert!(said.contains("GitHub App"), "{said}");
}

#[tokio::test]
async fn without_boxd_the_machine_is_named_for_the_user_to_stop() {
    let hub = json!({ "hub_id": "h1", "state": "active", "machine": "aura-hub-1" });
    let (origin, revoked) = stub(Some(hub)).await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let done = revoke(&device, "zid", None).await.unwrap();
    assert_eq!(revoked.lock().unwrap().len(), 1);
    assert!(describe(&done).contains("Could not stop its machine aura-hub-1"));
}

#[tokio::test]
async fn no_hub_revokes_nothing() {
    let (origin, revoked) = stub(None).await;
    let device = DeviceApi::new(&origin, Duration::from_secs(5)).unwrap();
    let fake = FakeProvider::new();
    assert!(revoke(&device, "zid", Some(&fake)).await.is_err());
    assert!(revoked.lock().unwrap().is_empty());
    assert!(fake.calls().is_empty());
}
