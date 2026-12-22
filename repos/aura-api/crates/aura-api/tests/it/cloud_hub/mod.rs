//! `/v1/hub/cloud`: aura-api makes the caller's cloud hub in the boxd
//! account its key belongs to (a fake boxd here), one per user, without
//! a boxd key of its own, and cleans up what a failed attempt made. The
//! hub's machine is restored from the release CI published, the one cloud
//! VM launches use; no device names a build.

mod coordinator;
mod failures;
mod fleet;
mod reconnect;
mod sleep;

use crate::fake_blob::{FakeBlob, Mode};
use crate::published;
use crate::support::{
    app_with_hubs, call, token_for, FakeAccounts, HubParts, StubZauth, OTHER_USER, USER,
};
use aura_api::cloud_hubs::fake::FakeBoxd;
use aura_api::cloud_hubs::{Clock, CloudHubs, MemoryMakings};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

pub const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
/// A private build provider holding the database pool's builds, of the
/// boxd account aura-api's key belongs to.
pub const HOLDER: &str = "aura-builds-test";

/// A build a private holder serves the database runner pool.
pub fn build() -> Value {
    json!({
        "build": "0123456789abcdef",
        "sha256": SHA,
        "commit": "c".repeat(40),
        "holder": HOLDER,
        "capability": "d".repeat(64),
    })
}

/// An app whose cloud hubs are made in `boxd` from the release published
/// in `blob`, its clock at `now` ms.
pub struct World {
    pub app: Router,
    pub boxd: FakeBoxd,
    pub blob: FakeBlob,
    pub now: Arc<AtomicI64>,
    _zauth: StubZauth,
}

impl World {
    pub async fn new() -> Self {
        Self::configured(crate::support::HUB_ORIGIN, false).await
    }

    async fn configured(origin: &str, coordinator_slots: bool) -> Self {
        Self::with_catalog(origin, coordinator_slots, |_| {}).await
    }

    async fn with_catalog(
        origin: &str,
        coordinator_slots: bool,
        configure: impl FnOnce(&mut CloudHubs),
    ) -> Self {
        Self::with_stores(
            origin,
            coordinator_slots,
            Arc::default(),
            Arc::default(),
            configure,
        )
        .await
    }

    async fn with_stores(
        origin: &str,
        coordinator_slots: bool,
        accounts: Arc<FakeAccounts>,
        grants: Arc<aura_api::hub_auth::MemoryHubGrants>,
        configure: impl FnOnce(&mut CloudHubs),
    ) -> Self {
        let zauth = StubZauth::start().await;
        let boxd = FakeBoxd::new();
        boxd.put_machine(FakeBoxd::holder(HOLDER));
        let blob = FakeBlob::start(Mode::Works).await;
        published::publish_main(&blob, &boxd);
        let now = Arc::new(AtomicI64::new(1_800_000_000_000));
        let clock_now = Arc::clone(&now);
        let clock: Clock = Arc::new(move || clock_now.load(Ordering::SeqCst));
        let mut hubs = CloudHubs {
            slots: Some(aura_api::config::Secret::new(json!({(USER): {
                "agent-slot":{"aura.role":"agent","aura.agent":"alice","aura.owner":"sample"}, "coord-slot":{"aura.role":"coordinator"},
                "build-slot":{"aura.role":"build-provider"}, "queue-slot":{"aura.role":"queue-runner"}
            }}).to_string())),
            boxd: Arc::new(boxd.clone()),
            makings: Arc::new(MemoryMakings::default()),
            launches: Arc::new(aura_api::launches::MakingsLaunches::new(Arc::new(
                MemoryMakings::default(),
            ))),
            api_origin: origin.to_string(),
            recovery: Default::default(),
            coordinator_slots,
            clock,
            budget: Duration::from_secs(5),
        };
        configure(&mut hubs);
        let parts = HubParts {
            grants,
            signs: true,
            origin: Some(origin.to_string()),
            cloud: Some(Arc::new(hubs)),
            github: None,
        };
        let app = app_with_hubs(
            zauth.identity(),
            accounts,
            Some(blob.store(Duration::from_secs(2))),
            aura_api::uploads::FILE_LIMIT,
            &parts,
        );
        Self {
            app,
            boxd,
            blob,
            now,
            _zauth: zauth,
        }
    }

    /// Move the clock on by `ms`.
    pub fn later(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    /// `POST /v1/hub/cloud` requesting the server release.
    pub async fn post(&self, user: &str) -> (StatusCode, Value) {
        self.post_body(user, &json!({})).await
    }

    /// `POST /v1/hub/cloud` with `body`.
    pub async fn post_body(&self, user: &str, body: &Value) -> (StatusCode, Value) {
        self.post_to(user, body, "/v1/hub/cloud", 0).await
    }

    async fn post_to(&self, user: &str, body: &Value, path: &str, age: u64) -> (StatusCode, Value) {
        let token = token_for(user, "session-1", age);
        let request = Request::post(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// POST until the hub is ready or failed (at most `polls` times).
    pub async fn make(&self, user: &str, polls: usize) -> Value {
        let mut last = Value::Null;
        for _ in 0..polls {
            let (status, body) = self.post(user).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            last = body["cloud_hub"].clone();
            if last["state"] != "making" {
                break;
            }
        }
        last
    }

    pub async fn send(&self, user: &str, method: &str, uri: &str) -> (StatusCode, Value) {
        let token = token_for(user, "session-1", 0);
        let (status, _, body) = call(&self.app, method, uri, Some(&token)).await;
        (status, body)
    }

    /// The hub machines boxd holds (not the build provider).
    pub fn machines(&self) -> Vec<String> {
        self.boxd
            .state()
            .machines
            .keys()
            .filter(|name| name.starts_with("aura-hub-"))
            .cloned()
            .collect()
    }

    /// Machines created: hubs are restored (`BuildMachine`), others made
    /// blank (`CreateVm`).
    pub fn created(&self) -> usize {
        self.count("CreateVm") + self.count("BuildMachine")
    }

    pub fn count(&self, prefix: &str) -> usize {
        self.boxd
            .calls()
            .iter()
            .filter(|c| c.starts_with(prefix))
            .count()
    }
}

#[tokio::test]
async fn every_route_needs_a_sign_in() {
    let world = World::new().await;
    for method in ["POST", "GET", "DELETE"] {
        let (status, _, body) = call(&world.app, method, "/v1/hub/cloud", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method}: {body}");
    }
    assert!(world.boxd.calls().is_empty());
}

#[tokio::test]
async fn making_and_destroying_need_a_fresh_sign_in() {
    let world = World::new().await;
    let stale = token_for(USER, "session-1", 3600);
    for method in ["POST", "DELETE"] {
        let (status, _, body) = call(&world.app, method, "/v1/hub/cloud", Some(&stale)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert_eq!(body["error"]["code"], "FRESH_SIGN_IN_REQUIRED");
    }
    assert!(world.boxd.calls().is_empty());
}

#[tokio::test]
async fn without_a_central_key_the_routes_say_so() {
    let zauth = StubZauth::start().await;
    let app = crate::support::app(zauth.identity(), Arc::new(FakeAccounts::default()));
    let token = token_for(USER, "session-1", 0);
    let (status, _, body) = call(&app, "POST", "/v1/hub/cloud", Some(&token)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "CLOUD_HUBS_UNAVAILABLE");
}

#[tokio::test]
async fn the_first_call_makes_a_private_isolated_hub_with_a_grant_and_no_boxd_key() {
    let world = World::new().await;
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
    let machine = hub["machine"].as_str().unwrap().to_string();
    assert!(machine.starts_with("aura-hub-"));
    {
        let state = world.boxd.state();
        let vm = &state.machines[&machine];
        assert!(vm.isolated && !vm.shared);
        assert_eq!(vm.labels["aura.role"], "hub");
        assert!(vm.labels.contains_key("aura.user"));
        let stdin_of = |cmd: &str| {
            state
                .stdins
                .iter()
                .find(|(c, _)| c.ends_with(cmd))
                .map(|(_, s)| String::from_utf8_lossy(s).into_owned())
        };
        assert_eq!(stdin_of("cloud-setup key-file"), None, "no boxd key");
        assert_eq!(
            stdin_of("cloud-setup machine-file").as_deref(),
            Some(format!("{machine}\n").as_str())
        );
        assert!(
            state.calls.iter().all(|c| !c.contains("ApiKey")),
            "{:?}",
            state.calls
        );
    }
    row_and_grant_name(&world, &hub, &machine).await;
}

/// The `hubs` row names the hub's machine and a grant is the user's.
async fn row_and_grant_name(world: &World, hub: &Value, machine: &str) {
    let (status, row) = world.send(USER, "GET", "/v1/hub").await;
    assert_eq!(status, StatusCode::OK, "{row}");
    assert_eq!(row["hub"]["kind"], "cloud");
    assert_eq!(row["hub"]["machine"], machine);
    let hub_id = hub["hub_id"].as_str().unwrap();
    assert_eq!(row["hub"]["hub_id"], hub_id);
    let (status, grant) = world
        .send(USER, "GET", &format!("/v1/hub/grants/{hub_id}"))
        .await;
    assert_eq!(status, StatusCode::OK, "{grant}");
    assert_eq!(grant["grant"]["user"], USER);
}

#[tokio::test]
async fn one_hub_per_user_however_often_they_ask() {
    let world = World::new().await;
    let first = world.make(USER, 5).await;
    let again = world.make(USER, 5).await;
    assert_eq!(first["machine"], again["machine"]);
    assert_eq!(first["hub_id"], again["hub_id"]);
    assert_eq!(world.created(), 1);
}

#[tokio::test]
async fn a_second_users_hub_waits_for_an_org_of_its_own() {
    let world = World::new().await;
    let first = world.make(USER, 5).await;
    assert_eq!(first["state"], "ready");
    let (status, body) = world.post(OTHER_USER).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "CLOUD_ORG_SHARED");
    assert_eq!(world.machines().len(), 1, "the first hub only");
}

#[tokio::test]
async fn a_make_rejects_non_object_and_local_build_overrides() {
    let world = World::new().await;
    let token = token_for(USER, "session-1", 0);
    let (status, _, body) = call(&world.app, "POST", "/v1/hub/cloud", Some(&token)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "HUB_BUILD_REQUIRED");
    let mut bad = build();
    bad["holder"] = json!("local-cache");
    let (status, body) = world.post_body(USER, &json!({ "build": bad })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(world.boxd.calls().is_empty(), "{:?}", world.boxd.calls());
}

#[tokio::test]
async fn without_a_published_release_nothing_is_made_or_counted() {
    let world = World::new().await;
    published::unpublish(&world.blob);
    let (status, body) = world.post(USER).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "HUB_RELEASE_UNAVAILABLE");
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("No published cloud release"));
    assert!(world.boxd.calls().is_empty(), "{:?}", world.boxd.calls());
    let (status, _) = world.send(USER, "GET", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no attempt was recorded");
}

#[tokio::test]
async fn a_published_release_boxd_cannot_restore_makes_nothing() {
    let world = World::new().await;
    world.boxd.state().captures.clear();
    let (status, body) = world.post(USER).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "HUB_RELEASE_UNAVAILABLE");
    assert_eq!(world.boxd.calls(), ["GetSnapshot snapshot:1"]);
    let (status, _) = world.send(USER, "GET", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no attempt was recorded");
}

#[tokio::test]
async fn the_hub_is_restored_from_the_published_release_and_checks_its_sha256() {
    let world = World::new().await;
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
    assert_eq!(hub["build"], published::build_id());
    let machine = hub["machine"].as_str().unwrap();
    let calls = world.boxd.calls();
    assert!(
        calls.contains(&format!("BuildMachine {machine} snapshot:1")),
        "{calls:?}"
    );
    assert!(calls.iter().any(|c| c.starts_with("RetainClaimed ")));
    assert_eq!(world.count("CreateVm"), 0);
    let job = calls.iter().find(|c| c.contains("systemd-run")).unwrap();
    assert!(
        job.contains(&format!("{SHA}  /usr/local/bin/aura")),
        "{job}"
    );
    assert!(!job.contains("curl") && !job.contains(HOLDER), "{job}");
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with(&format!("GetVm {HOLDER}"))),
        "no holder is consulted"
    );
}

#[tokio::test]
async fn a_newer_release_leaves_the_made_hub_as_it_is_and_says_so() {
    let world = World::new().await;
    let first = world.make(USER, 5).await;
    assert_eq!(first["state"], "ready", "{first}");
    published::publish(
        &world.blob,
        &world.boxd,
        2,
        &"e".repeat(64),
        &"e".repeat(16),
    );
    let execs = world.count("Exec");
    let (status, body) = world.post(USER).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hub = &body["cloud_hub"];
    assert_eq!(hub["state"], "ready");
    assert_eq!(
        hub["build"],
        published::build_id(),
        "the hub keeps its release"
    );
    assert!(hub["reason"].as_str().unwrap().contains(&"e".repeat(16)));
    assert_eq!(world.count("Exec"), execs, "nothing is installed");
    assert_eq!(world.count("DestroyVm"), 0);
    assert_eq!(world.created(), 1);
}

#[tokio::test]
async fn a_slow_install_is_polled_and_the_status_reads_without_running_a_step() {
    let world = World::new().await;
    world.boxd.state().setup_polls = 2;
    let (_, first) = world.post(USER).await;
    assert_eq!(first["cloud_hub"]["state"], "making");
    assert_eq!(first["cloud_hub"]["step"], "build_wait");
    let calls = world.boxd.calls().len();
    let (status, read) = world.send(USER, "GET", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(read["cloud_hub"]["step"], "build_wait");
    assert_eq!(world.boxd.calls().len(), calls, "GET ran a step");
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready");
}

#[tokio::test]
async fn status_is_404_before_anything_was_asked_for() {
    let world = World::new().await;
    let (status, body) = world.send(USER, "GET", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn destroying_takes_the_machine_its_grant_and_its_row() {
    let world = World::new().await;
    let hub = world.make(USER, 5).await;
    let hub_id = hub["hub_id"].as_str().unwrap().to_string();
    let (status, body) = world.send(USER, "DELETE", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(world.machines().is_empty());
    let (status, _) = world.send(USER, "GET", "/v1/hub").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, grant) = world
        .send(USER, "GET", &format!("/v1/hub/grants/{hub_id}"))
        .await;
    assert!(grant["grant"]["revoked_at_ms"].is_i64(), "{grant}");
    let (_, read) = world.send(USER, "GET", "/v1/hub/cloud").await;
    assert_eq!(read["cloud_hub"]["state"], "failed");
}

#[tokio::test]
async fn any_signed_in_user_gets_the_published_release_without_enrollment() {
    let world = World::new().await;
    let hub = world.make("6f1c0d5e-0000-4000-8000-000000000003", 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
    assert_eq!(hub["build"], published::build_id());
}
