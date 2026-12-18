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
struct Capturing;

impl Drop for Capturing {
    fn drop(&mut self) {
        SINK.with(|sink| *sink.borrow_mut() = None);
    }
}

#[derive(Default)]
struct CaptureLog {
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
    fn capture(&self) -> Capturing {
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

    /// The two events of one request: `started`, then `outcome` (with
    /// `stage` when refused).
    fn events(&mut self, action: &str) -> (Value, Value) {
        let events = std::mem::take(&mut *self.events.0.lock().unwrap());
        assert_eq!(events.len(), 2, "{events:?}");
        let id = events[0]["request_id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(self.ids.insert(id.into()));
        // Exact allowlist: no request data, credentials or upstream text.
        let started = json!({"message":"cloud_vm","action":action,"request_id":id,"protocol":"0","outcome":"started"});
        assert_eq!(events[0], started);
        let elapsed = events[1]["duration_ms"].as_str().unwrap();
        assert!(elapsed.parse::<u64>().is_ok());
        let mut expected = started;
        expected["duration_ms"] = json!(elapsed);
        (expected, events[1].clone())
    }

    fn check(&mut self, action: &str, stage: Option<&str>) {
        let (mut expected, last) = self.events(action);
        expected.as_object_mut().unwrap().remove("protocol");
        expected["outcome"] = if let Some(stage) = stage {
            expected["stage"] = json!(stage);
            json!("refused")
        } else {
            json!("success")
        };
        assert_eq!(last, expected);
    }

    /// A retired action: logged as such, still at protocol 0. Its id.
    fn retired(&mut self, action: &str) -> String {
        let (mut expected, last) = self.events(action);
        expected["outcome"] = json!("retired");
        assert_eq!(last, expected);
        expected["request_id"].as_str().unwrap().to_owned()
    }

    async fn refused(&mut self, world: &World, req: &Value, stage: &str) {
        let response = world.post_json(VMS, req).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        let code = match stage {
            "github_link_missing" | "writer_denied" => "VM_ACCESS_DENIED",
            _ => "VM_ACCESS_UNAVAILABLE",
        };
        let body = response.json();
        assert_eq!(body["error"]["code"], code);
        explained(&body);
        self.check(action_of(req), Some(stage));
    }
}

fn action_of(req: &Value) -> &str {
    req["action"].as_str().unwrap()
}

/// The launch failure beside the old code (B2): a phase, a next action and
/// a server-written message, with nothing from the request or boxd in it.
fn explained(body: &Value) {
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
    assert_eq!(error["cleanup"]["state"], "nothing", "{body}");
}

/// What old clients sent for each retired `/vms` action.
fn retired_requests() -> Vec<Value> {
    let (name, owner) = primary();
    let plan =
        json!({"provider":"chatgpt","access_token":"synthetic-access","account_id":"test-subject"});
    vec![
        json!({"action":"select"}),
        json!({"action":"select","agent":"a".repeat(64)}),
        json!({"action":"diagnose"}),
        json!({"action":"bootstrap","name":name,"agent":"a".repeat(64),"owner":owner,
            "install":INSTALL,"sha256":SHA,"plan":plan}),
        json!({"action":"cancel","name":name,"generation":GENERATION}),
    ]
}

/// Each answers 410 `UPDATE_APP` and touches nothing: with no account,
/// and with a writer's account and a legacy row the request names.
#[tokio::test]
async fn retired_actions_answer_update_app_and_touch_nothing() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd) = unlinked(memory.clone(), &[]).await;
    let mut log = CaptureLog::default();
    let _guard = log.capture();
    let before = boxd.calls();
    for req in retired_requests() {
        assert_retired(&world, &mut log, &req).await;
    }
    assert_eq!(boxd.calls(), before);
    assert!(memory.reserved_tenants().is_empty());
    assert!(
        world.accounts.tenants.lock().unwrap().is_empty(),
        "no sign-in"
    );
    world.linked(ALL, "write").await;
    authorize(&world);
    let name = legacy_row(&world, memory.as_ref(), &boxd, false).await;
    let machine = boxd.state().machines[&name].clone();
    let before = boxd.calls();
    for req in retired_requests() {
        assert_retired(&world, &mut log, &req).await;
    }
    assert_eq!(boxd.calls(), before);
    assert_eq!(boxd.state().machines[&name], machine);
    assert_eq!(memory.reserved_tenants().len(), 1);
    assert!(memory.vm_slots(world.tenant()).await.unwrap()[0].generation == GENERATION);
}

async fn assert_retired(world: &World, log: &mut CaptureLog, req: &Value) {
    let answer = world.post_json(VMS, req).await;
    assert_eq!(answer.status, StatusCode::GONE, "{req}: {}", answer.text);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let error = &answer.json()["error"];
    assert_eq!(error["code"], "UPDATE_APP", "{req}");
    assert_eq!(error["next"], "update_app");
    assert!(error["message"].as_str().is_some_and(|m| !m.is_empty()));
    let id = log.retired(action_of(req));
    assert_eq!(error["request_id"], id, "the logged request");
    let text = answer.text.to_lowercase();
    assert!(!text.contains("synthetic") && !text.contains(INSTALL));
}

/// The app over a fake boxd and Blob with an image, nobody linked to GitHub.
async fn unlinked(memory: Arc<MemoryMakings>, accounts: &[&str]) -> (FakeBlob, World, FakeBoxd) {
    let blob = FakeBlob::start(Mode::Works).await;
    let store = Some(blob.store(Duration::from_secs(2)));
    let (world, boxd) = with_makings(false, false, None, store, memory, accounts).await;
    image(&blob, &boxd, SHA);
    (blob, world, boxd)
}

pub(super) async fn linked_with(memory: Arc<MemoryMakings>) -> (FakeBlob, World, FakeBoxd) {
    let (blob, world, boxd) = unlinked(memory, &[]).await;
    world.linked(ALL, "write").await;
    // What the node answers a launch's claim with.
    boxd.state().claim_reply = Some(
        json!({"node_id":"{machine}","build":build()["build"],"port":8080,"protocol":2,"sealed":0})
            .to_string(),
    );
    (blob, world, boxd)
}

pub(super) fn authorize(world: &World) {
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "write");
}

/// Waking a legacy row checks the caller may spend, and each refusal
/// names its stage in the log and its cause in the body, without inputs.
#[tokio::test]
async fn wake_refusals_identify_access_stages_without_disclosing_inputs() {
    let memory = Arc::new(MemoryMakings::default());
    let (_blob, world, boxd) = unlinked(memory.clone(), &[]).await;
    let mut log = CaptureLog::default();
    let _guard = log.capture();
    let wake = json!({"action":"wake","name":primary().0});
    assert_eq!(world.post_json(VMS, &wake).await.code(), "FLEET_REFUSED");
    log.check("wake", Some("account_lookup"));
    legacy_row(&world, memory.as_ref(), &boxd, false).await;
    let before = boxd.calls();
    log.refused(&world, &wake, "github_link_missing").await;
    world.linked(ALL, "write").await;
    log.refused(&world, &wake, "writer_lookup").await;
    world
        .fake
        .install(6, "cypher-asi", ALL, &[(1_127_937_869, PROJECT)]);
    world.fake.set_role(PROJECT, "octo", 7, "read");
    log.refused(&world, &wake, "writer_denied").await;
    assert_eq!(before, boxd.calls(), "no machine is touched before access");
    world.fake.set_role(PROJECT, "octo", 7, "write");
    assert_eq!(world.post_json(VMS, &wake).await.status, StatusCode::OK);
    log.check("wake", None);
    assert_eq!(boxd.calls().last().unwrap(), "StartVm fake:2");
}

/// An account on the VM allowlist wakes its legacy row without a GitHub
/// link; another subject's entry grants this one nothing.
#[tokio::test]
async fn account_vm_grant_requires_exact_subject() {
    for subject in ["another-user", USER] {
        let memory = Arc::new(MemoryMakings::default());
        let (_blob, world, boxd) = unlinked(memory.clone(), &[subject]).await;
        let name = legacy_row(&world, memory.as_ref(), &boxd, false).await;
        let before = boxd.calls();
        let result = world
            .post_json(VMS, &json!({"action":"wake","name":name}))
            .await;
        if subject != USER {
            assert_eq!(result.code(), "VM_ACCESS_DENIED");
            assert_eq!(boxd.calls(), before);
            continue;
        }
        assert_eq!(result.status, StatusCode::OK, "{}", result.text);
        assert!(boxd.calls().last().unwrap().starts_with("StartVm "));
    }
}
