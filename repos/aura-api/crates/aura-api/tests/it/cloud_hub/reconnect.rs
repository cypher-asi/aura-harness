//! Disposable runner, session, Git lease and journal. No real provider calls.
use super::*;
use crate::support::app_with_runner;
use aura_api::{
    accounts::Accounts,
    auth::ZosUserId,
    cloud_hubs::{Vm, VmStatus},
    runner::*,
};
use chrono::{DateTime, TimeDelta, Utc};
use tokio::sync::{Mutex, MutexGuard, Notify};

const ROOT: &str = "/v1/cloud/fleet/runner";
const PAGE: &str = "/v1/queue/page?finished=0";
const ENTRIES: &str = "/v1/queue/entries";
const NOW: i64 = 1_800_000_000_000;

struct Journal {
    current: Evidence,
    pending: Vec<String>,
    clock: Clock,
}
struct Fixture {
    journal: Mutex<Journal>,
    locking: Notify,
}
struct Locked<'a>(MutexGuard<'a, Journal>);

#[async_trait::async_trait]
impl Authority for Fixture {
    async fn lock(&self, _: &Binding) -> Option<Box<dyn Transaction + '_>> {
        self.locking.notify_one();
        Some(Box::new(Locked(self.journal.lock().await)))
    }
}

#[async_trait::async_trait]
impl Transaction for Locked<'_> {
    fn current(&self) -> &Evidence {
        &self.0.current
    }
    async fn execute(
        mut self: Box<Self>,
        command: Command,
        deadline: DateTime<Utc>,
    ) -> Option<Value> {
        if (self.0.clock)() >= deadline.timestamp_millis() {
            return None;
        }
        Some(match command {
            Command::Page { finished: 0 } => {
                json!({"owner":self.current().git_lease.owner,"repository_id":42,"drained":false,"entries":[],"older":0,"held":null})
            }
            Command::Enqueue(request) => {
                self.0.pending.push(request.push.branch);
                json!({"kind":"added","id":"q2"})
            }
            Command::Log(_) => json!({"text":"test"}),
            Command::Act(_) => json!({"Ok":{}}),
            _ => return None,
        })
    }
}

fn selection() -> Value {
    let tag = blake3::hash(b"aura-repo:org/repo").to_hex();
    json!({"name":format!("aura-queue-{}",&tag[..8]),"repository":"Org/Repo","repository_id":42,"target":"main"})
}

fn push() -> Value {
    json!({"push":{"branch":"new","head":"a".repeat(40),"remote":"origin"},"origin":{}})
}

async fn evidence(accounts: &FakeAccounts) -> Evidence {
    let user = ZosUserId::new(USER).unwrap();
    let tenant = accounts.sign_in(&user).await.unwrap();
    let queue: Queue = serde_json::from_value(selection()).unwrap();
    let machine = Vm {
        name: queue.name.clone(),
        status: VmStatus::Running,
        shared: false,
        isolated: true,
        region: "test".into(),
        domain: "invalid.example".into(),
        labels: [
            ("aura.role".into(), "queue-runner".into()),
            ("aura.user".into(), tenant.user_id.to_string()),
            ("aura.managed".into(), "fleet-v1".into()),
        ]
        .into(),
    };
    let lease = Lease {
        owner: format!("runner:{}", queue.name),
        epoch: 8,
        expires_at: DateTime::from_timestamp_millis(NOW + 90_000).unwrap(),
    };
    Evidence {
        revision: 1,
        instance_id: "vm-1".into(),
        process_id: "boot-1".into(),
        git_lease: lease.clone(),
        process_lease: lease,
        binding: Binding {
            user,
            tenant,
            session: "session-1".into(),
            queue,
            machine,
        },
    }
}

struct TestApp {
    world: World,
    fixture: Arc<Fixture>,
    relay: Arc<Relay>,
}

fn parts(current: &Evidence, boxd: FakeBoxd, clock: Clock) -> HubParts {
    let slots = json!({(USER):{(current.binding.queue.name.clone()):{"aura.role":"queue-runner"}}});
    let hubs = CloudHubs {
        slots: Some(aura_api::config::Secret::new(slots.to_string())),
        boxd: Arc::new(boxd),
        makings: Arc::new(MemoryMakings::default()),
        launches: Arc::new(aura_api::launches::MakingsLaunches::new(Arc::new(
            MemoryMakings::default(),
        ))),
        api_origin: crate::support::HUB_ORIGIN.into(),
        recovery: Default::default(),
        coordinator_slots: false,
        clock,
        budget: Duration::from_secs(5),
    };
    HubParts {
        cloud: Some(Arc::new(hubs)),
        grants: Arc::default(),
        signs: true,
        origin: None,
        github: None,
    }
}

impl TestApp {
    async fn new() -> Self {
        let zauth = StubZauth::start().await;
        let accounts = Arc::new(FakeAccounts::default());
        let current = evidence(&accounts).await;
        let boxd = FakeBoxd::new();
        boxd.put_machine(current.binding.machine.clone());
        let now = Arc::new(AtomicI64::new(NOW));
        let time = now.clone();
        let clock: Clock = Arc::new(move || time.load(Ordering::SeqCst));
        let parts = parts(&current, boxd.clone(), clock.clone());
        let fixture = Arc::new(Fixture {
            journal: Mutex::new(Journal {
                current,
                pending: vec!["existing".into()],
                clock: clock.clone(),
            }),
            locking: Notify::new(),
        });
        let relay = Arc::new(Relay::new(fixture.clone(), clock));
        let app = app_with_runner(
            zauth.identity(),
            accounts,
            None,
            aura_api::uploads::FILE_LIMIT,
            &parts,
            Some(relay.clone()),
        );
        Self {
            world: World {
                app,
                boxd,
                blob: crate::fake_blob::FakeBlob::start(crate::fake_blob::Mode::Works).await,
                now,
                _zauth: zauth,
            },
            fixture,
            relay,
        }
    }

    async fn request(&self, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
        let uri = format!("{ROOT}{path}");
        let req = if body.is_null() {
            Request::get(uri)
        } else {
            Request::post(uri)
        };
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let response = self
            .world
            .app
            .clone()
            .oneshot(
                req.header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        if status.is_success() {
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
        let bytes = axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn grant(&self) -> Value {
        let (status, grant) = self
            .request("/reconnect", &token_for(USER, "session-1", 0), selection())
            .await;
        assert_eq!(status, StatusCode::OK, "{grant}");
        grant
    }

    async fn refused(&self, token: &str) {
        for (path, input) in [(PAGE, Value::Null), (ENTRIES, push())] {
            assert_eq!(
                self.request(path, token, input).await.0,
                StatusCode::FORBIDDEN
            );
        }
        assert_eq!(self.fixture.journal.lock().await.pending, ["existing"]);
    }
}

#[tokio::test]
async fn grant_and_scoped_relay() {
    let test = TestApp::new().await;
    let grant = test.grant().await;
    let token = grant["token"].as_str().unwrap();
    assert_eq!(grant.as_object().unwrap().len(), 11);
    assert_eq!(grant["scope"], "queue-incumbent-v1");
    assert_eq!(grant["identity_id"], USER);
    assert_eq!(
        grant["tenant_user_id"],
        grant["machine"]["labels"]["aura.user"]
    );
    assert_eq!(grant["machine"]["status"], "running");
    assert_eq!(grant["instance_id"], "vm-1");
    assert_eq!(grant["lease"]["epoch"], 8);
    assert_eq!(
        grant["expires_at"],
        DateTime::<Utc>::from_timestamp_millis(NOW + 60_000)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    );
    let (status, page) = test.request(PAGE, token, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["owner"], grant["lease"]["owner"]);
    for (path, input) in [
        (ENTRIES, push()),
        ("/v1/queue/log", json!({"id":"q1","from":0})),
        (
            "/v1/queue/act",
            json!({"action":{"action":"cancel","id":"q1"},"by":"test"}),
        ),
    ] {
        assert_eq!(test.request(path, token, input).await.0, StatusCode::OK);
    }
    assert_eq!(
        test.fixture.journal.lock().await.pending,
        ["existing", "new"]
    );
    assert!(test
        .world
        .boxd
        .calls()
        .iter()
        .all(|call| call.starts_with("GetVm")));
}

#[tokio::test]
async fn missing_authority_invalid_requests_and_wrong_account() {
    let world = World::new().await;
    assert_eq!(
        world
            .post_to(USER, &selection(), &format!("{ROOT}/reconnect"), 0)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert!(world.boxd.calls().is_empty());
    let test = TestApp::new().await;
    for token in [
        token_for(USER, "session-1", 900),
        token_for(OTHER_USER, "session-1", 0),
        token_for(USER, "different", 0),
    ] {
        assert!(test
            .request("/reconnect", &token, selection())
            .await
            .0
            .is_client_error());
    }
}

#[tokio::test]
async fn relay_rejects_extended_scope_and_revoked_grants() {
    let test = TestApp::new().await;
    let grant = test.grant().await;
    let token = grant["token"].as_str().unwrap();
    for path in [
        "start",
        "drain",
        "handoff",
        "restart",
        "release",
        "release-if-drained",
        "exec",
        "preship",
        "live",
    ] {
        assert!(!test
            .request(&format!("/v1/queue/{path}"), token, json!({}))
            .await
            .0
            .is_success());
    }
    let mut bad = push();
    bad["push"]["remote"] = json!("other");
    for (path, input) in [
        (ENTRIES, bad),
        (
            "/v1/queue/act",
            json!({"by":"me","action":{"action":"drain"}}),
        ),
        ("/v1/queue/page?finished=0&target=x", Value::Null),
    ] {
        assert_eq!(
            test.request(path, token, input).await.0,
            StatusCode::FORBIDDEN
        );
    }
    test.refused("not-a-grant").await;
    test.relay.revoke(token).await;
    test.refused(token).await;
}

#[tokio::test]
async fn stale_evidence_fences_reads_and_writes() {
    let test = TestApp::new().await;
    let grant = test.grant().await;
    let token = grant["token"].as_str().unwrap();
    let original = test.fixture.journal.lock().await.current.clone();
    let mutations: [fn(&mut Evidence); 12] = [
        |e| e.instance_id.push('2'),
        |e| e.process_id.push('2'),
        |e| e.binding.session.clear(),
        |e| e.binding.tenant.user_id = e.binding.tenant.org_id,
        |e| e.binding.queue.repository_id += 1,
        |e| e.binding.queue.repository.push('x'),
        |e| e.binding.queue.target.push('x'),
        |e| e.git_lease.owner.push('x'),
        |e| e.process_lease.epoch += 1,
        |e| {
            e.git_lease.epoch += 1;
            e.process_lease = e.git_lease.clone();
        },
        |e| {
            e.git_lease.expires_at += TimeDelta::seconds(1);
            e.process_lease = e.git_lease.clone();
        },
        |e| e.binding.machine.status = VmStatus::Stopped,
    ];
    for mutate in mutations {
        let mut next = original.clone();
        mutate(&mut next);
        test.fixture.journal.lock().await.current = next;
        test.refused(token).await;
    }
    test.fixture.journal.lock().await.current = original;
    test.world.later(60_000);
    test.refused(token).await;
    let renewed = test.grant().await;
    assert_eq!(renewed["expires_at"], renewed["lease"]["expires_at"]);
    test.world.later(30_000);
    test.refused(renewed["token"].as_str().unwrap()).await;
    assert_eq!(
        test.request("/reconnect", &token_for(USER, "session-1", 0), selection())
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn stop_or_revocation_while_waiting_for_fence() {
    for stop in [false, true] {
        let test = TestApp::new().await;
        let grant = test.grant().await;
        let token = grant["token"].as_str().unwrap();
        test.fixture.locking.notified().await;
        let mut journal = test.fixture.journal.lock().await;
        let race = async {
            test.fixture.locking.notified().await;
            if stop {
                journal.current.binding.machine.status = VmStatus::Stopped;
            } else {
                test.relay.revoke(token).await;
            }
            drop(journal);
        };
        let ((status, _), ()) = tokio::join!(test.request(ENTRIES, token, push()), race);
        assert_eq!(status, StatusCode::FORBIDDEN);
        test.refused(token).await;
    }
}
