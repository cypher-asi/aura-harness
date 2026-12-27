//! Disposable runner enrollment through the HTTP router, not a prebuilt
//! selection. Only the identity issuer, GitHub, Boxd and guest are fixtures.
use super::{World, ALL};
use crate::cloud_hub::{build, HOLDER};
use crate::fake_blob::{FakeBlob, Mode};
use crate::published;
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

/// A world with the static slot roster or not, and with a release CI
/// published or not.
async fn fixture(slots: bool, published: bool) -> (World, FakeBoxd) {
    configured(slots, published, None).await
}

async fn configured(
    slots: bool,
    published: bool,
    pool: Option<aura_db::PgPool>,
) -> (World, FakeBoxd) {
    with_store(slots, published, pool, None).await
}

/// `published` publishes into a store of its own: a test passing `store`
/// publishes into it itself.
async fn with_store(
    slots: bool,
    published: bool,
    pool: Option<aura_db::PgPool>,
    store: Option<Arc<aura_api::blob::BlobStore>>,
) -> (World, FakeBoxd) {
    with_makings(slots, published, pool, store, Arc::default()).await
}

async fn with_makings(
    slots: bool,
    published: bool,
    pool: Option<aura_db::PgPool>,
    store: Option<Arc<aura_api::blob::BlobStore>>,
    memory: Arc<MemoryMakings>,
) -> (World, FakeBoxd) {
    let boxd = FakeBoxd::new();
    boxd.put_machine(FakeBoxd::holder(HOLDER));
    let store = match (published, store) {
        (false, store) => store,
        (true, None) => {
            let blob = FakeBlob::start(Mode::Works).await;
            published::publish_main(&blob, &boxd);
            Some(blob.store(Duration::from_secs(2)))
        }
        (true, Some(_)) => panic!("publish into the store you pass yourself"),
    };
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
        boxd: Arc::new(boxd.clone()),
        makings,
        launches,
        api_origin: "https://api.test.invalid".into(),
        recovery: Default::default(),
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
async fn empty_inventory_needs_no_catalog_but_runners_need_slots_or_grants() {
    for published in [false, true] {
        let (world, boxd) = fixture(false, published).await;
        world.linked(ALL, "write").await;
        assert_empty_inventory(&world).await;
        let before = boxd.calls();
        let refused = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert_eq!(refused.json(), refusal("pool_missing"));
        assert_eq!(boxd.calls(), before);
    }
}

#[tokio::test]
async fn a_static_runner_waits_for_a_published_release() {
    let (world, boxd) = fixture(true, false).await;
    world.linked(ALL, "write").await;
    assert_empty_inventory(&world).await;
    let before = boxd.calls();
    let refused = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(
        refused.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        refused.text
    );
    assert_eq!(refused.code(), "HUB_RELEASE_UNAVAILABLE");
    let calls = boxd.calls();
    assert_eq!(calls[before.len()..], [format!("GetVm {}", name())]);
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
        assert_eq!(refused.json(), refusal("github_access"));
        assert!(!boxd.calls().iter().any(|call| call.starts_with("CreateVm")));
    }
}

fn refusal(reason: &str) -> Value {
    json!({"error":{"code":"FLEET_REFUSED", "reason":reason}})
}

#[tokio::test]
async fn managed_refusals_only_expose_the_failed_stage() {
    let (world, boxd) = fixture(true, true).await;
    world.linked(ALL, "write").await;
    guest(&boxd, &name(), "fake:2", &prepare());
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.status,
        StatusCode::OK
    );
    let mut page = prepare();
    page["action"] = json!("page");
    page["process_id"] = json!("1".repeat(64));
    page["instance_id"] = json!("fake:2");
    page["epoch"] = json!(1);
    let mut wrong_process = page.clone();
    wrong_process["process_id"] = json!("2".repeat(64));
    let mut wrong_instance = page.clone();
    wrong_instance["instance_id"] = json!("private-instance");
    let mut unbound = prepare();
    unbound["target"] = json!("other");
    for (body, reason) in [
        (json!({"action":"private input"}), "request"),
        (unbound, "binding"),
        (wrong_instance, "instance"),
        (wrong_process, "receipt"),
        (page, "lease"),
    ] {
        let answer = world.post_json(MANAGED, &body).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(answer.json(), refusal(reason));
    }
    boxd.state().queue_reply = Some("private upstream failure".into());
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.json(),
        refusal("dispatch")
    );
    assert_eq!(credential_writes(&boxd), 1, "failed probes cannot renew");
}

fn credential_writes(boxd: &FakeBoxd) -> usize {
    boxd.calls()
        .iter()
        .filter(|call| call.starts_with("SetVar AURA_GHQ_"))
        .count()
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
    for attempt in 1..=2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
        let body = answer.json();
        assert_eq!(body["name"], name());
        assert_eq!(body["identity_id"], USER);
        assert_eq!(body.get("lease"), Some(&Value::Null));
        assert!(!answer.text.contains("guest-only"));
        assert_eq!(credential_writes(&boxd), attempt);
    }
    world.fake.set_role("acme/app", "octo", 7, "read");
    assert_eq!(
        world.post_json(MANAGED, &prepare()).await.json(),
        refusal("github_access")
    );
    assert_eq!(credential_writes(&boxd), 2);
    assert_eq!(
        boxd.calls()
            .iter()
            .filter(|c| c.starts_with("CreateVm"))
            .count(),
        1
    );
    restored_from_the_published_release(&boxd);
}

/// The static runner was restored from the published capture, checks its
/// sha256 and was given no download capability.
fn restored_from_the_published_release(boxd: &FakeBoxd) {
    let state = boxd.state();
    assert_eq!(state.runner_specs[&name()].0, published::capture(1).id);
    let labels = &state.machines[&name()].labels;
    assert_eq!(labels["aura.release"], crate::cloud_hub::SHA);
    assert_eq!(labels["aura.build"], published::build_id());
    let (start, stdin) = state
        .stdins
        .iter()
        .find(|(command, _)| command.contains("AURA_MANAGED_RUNNER"))
        .expect("the start script");
    assert!(start.contains("sha256sum -c"), "{start}");
    assert!(
        !start.contains("/v1/builds/"),
        "nothing is downloaded: {start}"
    );
    assert!(!String::from_utf8_lossy(stdin).contains("Authorization"));
    assert!(!state.calls.iter().any(|c| c == &format!("GetVm {HOLDER}")));
}

#[tokio::test]
async fn a_bound_static_runner_keeps_its_release_after_a_newer_publish() {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(true, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    published::publish_main(&blob, &boxd);
    world.linked(ALL, "write").await;
    // A fresh sign-in makes the account the runner routes look up.
    assert_empty_inventory(&world).await;
    guest(&boxd, &name(), "fake:2", &prepare());
    let answer = world.post_json(MANAGED, &prepare()).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    published::publish(&blob, &boxd, 2, &"e".repeat(64), &"e".repeat(16));
    // Once made, the runner answers from its own sealed receipt and labels:
    // neither a newer release nor none at all changes it.
    for _ in 0..2 {
        let answer = world.post_json(MANAGED, &prepare()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
        assert_eq!(answer.json()["build"], published::build_id());
        published::unpublish(&blob);
    }
    let state = boxd.state();
    assert_eq!(
        state.machines[&name()].labels["aura.release"],
        crate::cloud_hub::SHA
    );
    let made = state
        .calls
        .iter()
        .filter(|c| c.starts_with("CreateVm"))
        .count();
    assert_eq!(made, 1);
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
