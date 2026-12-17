//! Disposable runner enrollment through the HTTP router, not a prebuilt
//! selection. Only the identity issuer, GitHub, Boxd and guest are fixtures.
use super::{World, ALL};
use crate::cloud_hub::{build, HOLDER};
use crate::fake_blob::{FakeBlob, Mode};
use crate::support::USER;
use aura_api::cloud_hubs::release;
use aura_api::cloud_hubs::{fake::FakeBoxd, CloudHubs, MemoryMakings};
use aura_api::config::Secret;
use axum::http::{header, StatusCode};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

mod agents;
mod automatic;
mod postgres;

const MANAGED: &str = "/v1/cloud/fleet/runner/managed";
const FLEET: &str = "/v1/cloud/fleet";

async fn register(store: &aura_api::blob::BlobStore) {
    let boxd = FakeBoxd::new();
    boxd.put_machine(FakeBoxd::holder(HOLDER));
    release::stage(
        store,
        &boxd,
        &serde_json::to_vec(&build()).unwrap(),
        &"c".repeat(40),
        crate::cloud_hub::SHA,
    )
    .await
    .unwrap();
    assert_eq!(boxd.calls(), [format!("GetVm {HOLDER}")]);
}

fn name() -> String {
    slot_name("acme/app", "c0ffee00")
}

fn slot_name(repo: &str, nonce: &str) -> String {
    let hash = blake3::hash(format!("aura-repo:{repo}").as_bytes()).to_hex();
    format!("aura-queue-{}-{nonce}", &hash[..8])
}

fn prepare() -> Value {
    json!({"action":"prepare", "repository":"acme/app", "repository_id":11, "target":"main"})
}

async fn fixture(slots: bool, releases: bool) -> (World, FakeBoxd) {
    configured(slots, releases, None).await
}

async fn configured(
    slots: bool,
    releases: bool,
    pool: Option<aura_db::PgPool>,
) -> (World, FakeBoxd) {
    with_store(slots, releases, pool, None).await
}

async fn with_store(
    slots: bool,
    releases: bool,
    pool: Option<aura_db::PgPool>,
    store: Option<Arc<aura_api::blob::BlobStore>>,
) -> (World, FakeBoxd) {
    with_makings(slots, releases, pool, store, Arc::default(), &[]).await
}

async fn with_makings(
    slots: bool,
    releases: bool,
    pool: Option<aura_db::PgPool>,
    store: Option<Arc<aura_api::blob::BlobStore>>,
    memory: Arc<MemoryMakings>,
    accounts: &[&str],
) -> (World, FakeBoxd) {
    let boxd = FakeBoxd::new();
    boxd.put_machine(FakeBoxd::holder(HOLDER));
    let roster = json!({(USER): {(name()): {
        "aura.role":"queue-runner", "aura.queue-v1":"11:7:main", "aura.snapshot":"clean"
    }}});
    let makings: Arc<dyn aura_api::cloud_hubs::Makings> = match &pool {
        Some(db) => Arc::new(aura_api::cloud_hubs::PgMakings::new(db.clone())),
        None => memory,
    };
    let launches: Arc<dyn aura_api::launches::LaunchStores> = match &pool {
        Some(db) => Arc::new(aura_api::launches::PgLaunches::new(db.clone())),
        None => Arc::new(aura_api::launches::MakingsLaunches::new(makings.clone())),
    };
    let hubs = CloudHubs {
        slots: slots.then(|| Secret::new(roster.to_string())),
        releases: releases.then(|| Secret::new(json!({(USER): build()}).to_string())),
        boxd: Arc::new(boxd.clone()),
        makings,
        launches,
        api_origin: "https://api.test.invalid".into(),
        recovery: Default::default(),
        vm_accounts: accounts.iter().map(|s| (*s).to_owned()).collect(),
        coordinator_slots: false,
        clock: Arc::new(|| 1_800_000_000_000),
        budget: Duration::from_secs(5),
    };
    (
        World::with_cloud(true, Some(Arc::new(hubs)), pool, store).await,
        boxd,
    )
}

#[tokio::test]
async fn empty_inventory_needs_no_catalog_but_runners_need_both() {
    for inputs in [(false, false), (true, false), (false, true)] {
        let (world, boxd) = fixture(inputs.0, inputs.1).await;
        world.linked(ALL, "write").await;
        assert_empty_inventory(&world).await;
        let before = boxd.calls();
        let refused = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert_eq!(refused.code(), "FLEET_REFUSED");
        assert_eq!(boxd.calls(), before);
    }
}

async fn assert_empty_inventory(world: &World) {
    let list = world
        .post_json(FLEET, &json!({"action":"list","name":""}))
        .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.text);
    assert_eq!(list.json(), json!({"machines":[]}));
}

#[tokio::test]
async fn repo_access_and_statuses_are_checked_before_allocating() {
    let no_status: Vec<_> = ALL
        .iter()
        .copied()
        .filter(|(p, _)| *p != "statuses")
        .collect();
    for (permissions, role) in [(ALL, "read"), (no_status.as_slice(), "write")] {
        let (world, boxd) = fixture(true, true).await;
        world.linked(permissions, role).await;
        let refused = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert!(!boxd.calls().iter().any(|call| call.starts_with("CreateVm")));
    }
}

#[tokio::test]
async fn enrolled_candidate_is_prepared_once_and_has_no_initial_lease() {
    let (world, boxd) = fixture(true, true).await;
    world.linked(ALL, "write").await;
    let list = json!({"action":"list", "name":""});
    assert_eq!(world.post_json(FLEET, &list).await.status, StatusCode::OK);
    let mut wrong = prepare();
    wrong["target"] = json!("other");
    assert_eq!(
        world.post_json(MANAGED, &wrong).await.status,
        StatusCode::FORBIDDEN
    );
    guest(&boxd, &name(), "fake:2", &prepare());
    for _ in 0..2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
        let body = answer.json();
        assert_eq!(body["name"], name());
        assert_eq!(body["identity_id"], USER);
        assert_eq!(body.get("lease"), Some(&Value::Null));
        assert!(!answer.text.contains("guest-only"));
    }
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
}

fn guest(boxd: &FakeBoxd, slot: &str, instance: &str, request: &Value) {
    guest_build(boxd, slot, instance, request, &build()["build"]);
}

fn guest_build(boxd: &FakeBoxd, slot: &str, instance: &str, request: &Value, build_id: &Value) {
    boxd.state().claim_reply = Some(
        json!({"node_id":slot, "port":8080, "sealed":0, "protocol":2, "build":build_id})
            .to_string(),
    );
    boxd.state().queue_reply = Some(
        json!({
            "name":slot, "instance_id":instance, "process_id":"1".repeat(64),
            "repository":request["repository"], "repository_id":request["repository_id"],
            "target":"main", "build":build_id, "lease":null, "result":null,
            "node_token":"guest-only"
        })
        .to_string(),
    );
}
