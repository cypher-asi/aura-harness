//! Capture the actual event fields, not a second implementation of the logger.
use super::*;
use std::{collections::HashSet, sync::Mutex};
use tracing_subscriber::prelude::*;

#[derive(Clone, Default)]
struct Events(Arc<Mutex<Vec<Value>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Events {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target() != "aura_api::routes::fleet::vms" {
            return;
        }
        assert!(event.is_root());
        let mut fields = json!({});
        event.record(
            &mut |field: &tracing::field::Field, value: &dyn std::fmt::Debug| {
                let text = format!("{value:?}");
                fields[field.name()] = json!(text.trim_matches('"'));
            },
        );
        self.0.lock().unwrap().push(fields);
    }
}

thread_local! {
    /// The capture the events of this thread go to, while one is active.
    static SINK: std::cell::RefCell<Option<Events>> = const { std::cell::RefCell::new(None) };
}

/// The process-wide layer: hands each event to its thread's capture.
struct ToCapture;

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for ToCapture {
    fn on_event(&self, event: &tracing::Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>) {
        SINK.with(|sink| {
            if let Some(events) = sink.borrow().as_ref() {
                tracing_subscriber::Layer::<S>::on_event(events, event, ctx);
            }
        });
    }
}

/// Stops this thread's capture when dropped.
pub(super) struct Capturing;

impl Drop for Capturing {
    fn drop(&mut self) {
        SINK.with(|sink| *sink.borrow_mut() = None);
    }
}

#[derive(Default)]
pub(super) struct CaptureLog {
    pub(super) operation: Option<&'static str>,
    /// The exit status the refusal's event must carry, when it has one.
    pub(super) exit_code: Option<i32>,
    /// Who the refusal's event must say stopped the request, when the
    /// test says; a refusal that names a party always names a real one.
    pub(super) party: Option<&'static str>,
    events: Events,
    ids: HashSet<String>,
}

impl CaptureLog {
    /// Capture this thread's `/vms` events until the guard drops.
    ///
    /// One process-wide subscriber routes each event to the capture of the
    /// thread it happened on. A scoped subscriber per test is not enough:
    /// tracing caches each callsite's interest and the maximum level for
    /// the whole process, and parallel tests setting and dropping their own
    /// subscribers race on those caches, so a test could miss its events.
    pub(super) fn capture(&self) -> Capturing {
        static GLOBAL: std::sync::Once = std::sync::Once::new();
        GLOBAL.call_once(|| {
            // Fails only if another test set one first; this binary sets no other.
            let _ = tracing::subscriber::set_global_default(
                tracing_subscriber::registry().with(ToCapture),
            );
        });
        SINK.with(|sink| *sink.borrow_mut() = Some(self.events.clone()));
        Capturing
    }

    pub(super) fn check(&mut self, action: &str, stage: Option<&str>) {
        self.terminal(action, stage, "none");
    }
    fn terminal(&mut self, action: &str, stage: Option<&str>, cleanup: &str) -> u64 {
        let mut events = std::mem::take(&mut *self.events.0.lock().unwrap());
        if cleanup == "destroy_uncertain" {
            assert_eq!(
                events.remove(1),
                json!({"message":"unclaimed image instance needs reconciliation"})
            );
        }
        assert_eq!(events.len(), 2, "{events:?}");
        let id = events[0]["request_id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(self.ids.insert(id.into()));
        // Exact allowlist: no request data, credentials or upstream text.
        let mut expected = json!({"message":"cloud_vm","action":action,"request_id":id,"protocol":"0","outcome":"started"});
        assert_eq!(events[0], expected);
        expected.as_object_mut().unwrap().remove("protocol");
        expected["outcome"] = if let Some(stage) = stage {
            expected["stage"] = json!(stage);
            json!("refused")
        } else {
            json!("success")
        };
        let elapsed = events[1]["duration_ms"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        if let Some(operation) = self.operation {
            expected["operation"] = json!(operation);
        }
        if let Some(exit_code) = self.exit_code {
            expected["exit_code"] = json!(exit_code.to_string());
        }
        expected["cleanup"] = json!(cleanup);
        expected["duration_ms"] = json!(elapsed.to_string());
        let party = events[1].as_object_mut().unwrap().remove("party");
        let party = party.as_ref().and_then(Value::as_str);
        if let Some(party) = party {
            assert!(stage.is_some(), "only a refusal names who refused");
            let named = aura_launch::wire::Party::NAMED.map(aura_launch::wire::Party::as_str);
            assert!(named.contains(&party), "{party}");
        }
        if self.party.is_some() {
            assert_eq!(party, self.party);
        }
        assert_eq!(events[1], expected);
        elapsed
    }

    async fn refused(&mut self, world: &World, req: &Value, stage: &str) {
        self.rollback(world, req, stage, "none").await;
    }
    async fn rollback(&mut self, world: &World, req: &Value, stage: &str, cleanup: &str) -> u64 {
        let response = world.post_json(VMS, req).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        let code = match (stage, cleanup) {
            ("github_link_missing" | "writer_denied", _) => "VM_ACCESS_DENIED",
            ("writer_lookup", _) => "VM_ACCESS_UNAVAILABLE",
            ("digest_mismatch", _) => "VM_RELEASE_CHANGED",
            ("claim", "destroy_confirmed") => "VM_CLAIM_FAILED",
            (_, "destroy_confirmed") => "VM_START_FAILED",
            (_, "none") => "VM_REQUEST_INVALID",
            _ => "VM_START_UNCONFIRMED",
        };
        let body = response.json();
        assert_eq!(body["error"]["code"], code);
        explained(&body, cleanup);
        self.terminal("bootstrap", Some(stage), cleanup)
    }
}

/// The launch failure beside the old code (B2): a phase, a next action and
/// a server-written message, with nothing from the request or boxd in it.
fn explained(body: &Value, cleanup: &str) {
    let error = &body["error"];
    assert!(error["phase"].is_string(), "{body}");
    assert!(error["next"].is_string(), "{body}");
    assert!(error["launch_code"].is_string(), "{body}");
    assert!(
        error["message"].as_str().is_some_and(|m| m.len() > 20),
        "{body}"
    );
    assert_eq!(
        error["request_id"].as_str().map(str::len),
        Some(32),
        "{body}"
    );
    let text = body.to_string().to_lowercase();
    assert!(
        !text.contains("private") && !text.contains("input"),
        "{body}"
    );
    let state = match cleanup {
        "none" => "nothing",
        "destroy_confirmed" => "done",
        _ => "pending",
    };
    assert_eq!(error["cleanup"]["state"], state, "{body}");
    if state == "pending" {
        assert_eq!(error["next"], "contact_support", "{body}");
    }
}

#[tokio::test]
async fn vm_diagnostics_identify_refusals_without_disclosing_inputs() {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    let before = boxd.calls();
    let mut log = CaptureLog::default();
    let _guard = log.capture();
    let select = json!({"action":"select"});
    assert_eq!(
        world.post_json(VMS, &select).await.status,
        StatusCode::FORBIDDEN
    );
    log.check("select", Some("account_lookup"));
    world.state().await; // Sign in without finishing the GitHub link.
    image(&blob, &boxd, &"b".repeat(64));
    let unavailable = world.post_json(VMS, &select).await;
    assert_eq!(unavailable.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(unavailable.code(), "HUB_RELEASE_UNAVAILABLE");
    log.check("select", Some("image_selection"));
    image(&blob, &boxd, SHA);
    let pin = world.post_json(VMS, &select).await.json();
    log.check("select", None);
    let req = json!({"action":"bootstrap","name":pin["name"],"agent":"a".repeat(64),"owner":request("unused")["owner"],"install":INSTALL,"sha256":pin["sha256"]});
    log.refused(&world, &req, "github_link_missing").await;
    world.linked(ALL, "write").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "read");
    log.refused(&world, &req, "writer_denied").await;
    world.fake.set_role(PROJECT, "octo", 7, "write");
    for (field, stage) in [
        ("owner", "owner_mismatch"),
        ("name", "name_mismatch"),
        ("sha256", "digest_mismatch"),
        ("agent", "slot_validation"),
        ("install", "slot_validation"),
    ] {
        let mut invalid = req.clone();
        invalid[field] = json!("private\ninput");
        log.refused(&world, &invalid, stage).await;
    }
    assert_eq!(before, boxd.calls());
}

async fn linked() -> (FakeBlob, World, FakeBoxd, Value) {
    linked_with(Arc::default()).await
}

pub(super) async fn linked_with(memory: Arc<MemoryMakings>) -> (FakeBlob, World, FakeBoxd, Value) {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) = with_makings(
        false,
        false,
        None,
        Some(blob.store(Duration::from_secs(2))),
        memory,
    )
    .await;
    world.linked(ALL, "write").await;
    image(&blob, &boxd, SHA);
    let pin = world
        .post_json(VMS, &json!({"action":"select"}))
        .await
        .json();
    boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","build":pin["build"],"port":8080,"protocol":2,"sealed":0})
            .to_string(),
    );
    let req = json!({"action":"bootstrap","name":pin["name"],"agent":"a".repeat(64),"owner":request("unused")["owner"],"install":INSTALL,"sha256":pin["sha256"]});
    (blob, world, boxd, req)
}

pub(super) fn authorize(world: &World) {
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
}

#[tokio::test]
async fn writer_probe_failure_and_invalidated_selection_never_create() {
    let (blob, world, boxd, req) = linked().await;
    let before = boxd.calls();
    let mut log = CaptureLog::default();
    let _guard = log.capture();
    log.refused(&world, &req, "writer_lookup").await;
    authorize(&world);
    image(&blob, &boxd, &"b".repeat(64));
    let answer = world.post_json(VMS, &req).await;
    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.code(), "HUB_RELEASE_UNAVAILABLE");
    log.check("bootstrap", Some("image_selection"));
    assert_eq!(before, boxd.calls());
}

#[tokio::test]
async fn readiness_timeout_rolls_back_before_a_delayed_success() {
    let (_blob, world, boxd, req) = linked().await;
    authorize(&world);
    let mut log = CaptureLog::default();
    let _guard = log.capture();
    boxd.state().pending_domain_reads = 10;
    let elapsed = log
        .rollback(&world, &req, "running_timeout", "destroy_confirmed")
        .await;
    assert!(elapsed >= 3900);
    assert_eq!(boxd.state().pending_domain_reads, 0);
    assert!(!boxd.calls().iter().any(|c| c.starts_with("Exec ")));
    assert_eq!(boxd.calls().last().unwrap(), "DestroyVm fake:2");
    boxd.state().pending_domain_reads = 2;
    assert_eq!(world.post_json(VMS, &req).await.status, StatusCode::OK);
    assert!(log.terminal("bootstrap", None, "none") >= 750);
    assert_eq!(boxd.calls().last().unwrap(), "RetainClaimed fake:3");
}

#[tokio::test]
async fn failed_launch_reports_primary_reason_and_cleanup_independently() {
    use aura_api::cloud_hubs::BoxdError;
    for (stage, cleanup) in [
        ("restore", "create_uncertain"),
        ("claim", "destroy_confirmed"),
        ("claim", "release_uncertain"),
        ("retain", "destroy_uncertain"),
    ] {
        let memory = Arc::new(MemoryMakings::default());
        if cleanup == "release_uncertain" {
            memory.fail_next_release();
        }
        let (_blob, world, boxd, req) = linked_with(memory).await;
        authorize(&world);
        let mut log = CaptureLog::default();
        let _guard = log.capture();
        match stage {
            "restore" => boxd.state().lose_create_reply = true,
            "claim" => boxd.state().claim_reply = Some("private guest output".into()),
            _ => {
                for op in ["RetainClaimed", "DestroyVm"] {
                    boxd.fail_next(
                        op,
                        BoxdError::Failed {
                            op,
                            why: "private upstream text".into(),
                        },
                    );
                }
            }
        }
        log.rollback(&world, &req, stage, cleanup).await;
        let calls = boxd.calls();
        if stage == "restore" {
            assert!(calls.last().unwrap().starts_with("BuildMachine "));
        } else {
            assert_eq!(calls.last().unwrap(), "DestroyVm fake:2");
            assert_eq!(
                calls.contains(&"RetainClaimed fake:2".to_owned()),
                stage == "retain"
            );
        }
    }
}

/// A slot grant, which only an operator writes, authorizes account VMs
/// without a GitHub link; it never grants legacy fleet access, and an
/// account without one is refused before boxd is asked anything.
#[tokio::test]
async fn a_slot_grant_authorizes_account_vms_without_github() {
    for granted in [false, true] {
        let blob = FakeBlob::start(Mode::Works).await;
        let memory = Arc::new(MemoryMakings::default());
        let (world, boxd) = with_makings(
            false,
            false,
            None,
            Some(blob.store(Duration::from_secs(2))),
            Arc::clone(&memory),
        )
        .await;
        world.state().await;
        if granted {
            memory.grant_slots(world.tenant(), vec![1]);
        }
        image(&blob, &boxd, SHA);
        let pin = world
            .post_json(VMS, &json!({"action":"select"}))
            .await
            .json();
        let legacy = request(&"a".repeat(64));
        assert_eq!(
            world.post_json(FLEET, &legacy).await.code(),
            "FLEET_REFUSED"
        );
        let req = json!({"action":"bootstrap","name":pin["name"],"agent":legacy["agent"],"owner":legacy["owner"],"install":INSTALL,"sha256":SHA});
        boxd.state().claim_reply = Some(
            json!({"node_id":"{machine}","build":pin["build"],"port":8080,"protocol":2,"sealed":0})
                .to_string(),
        );
        let before = boxd.calls();
        let result = world.post_json(VMS, &req).await;
        if !granted {
            assert_eq!(result.code(), "VM_ACCESS_DENIED");
            assert_eq!(boxd.calls(), before);
            continue;
        }
        assert_eq!(result.status, StatusCode::OK, "{}", result.text);
        assert_eq!(world.post_json(VMS, &req).await.code(), "VM_SLOT_OCCUPIED");
    }
}
