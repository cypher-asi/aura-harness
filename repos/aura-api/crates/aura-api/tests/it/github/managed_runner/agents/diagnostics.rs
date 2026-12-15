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

#[derive(Default)]
struct CaptureLog {
    events: Events,
    ids: HashSet<String>,
}

impl CaptureLog {
    fn check(&mut self, action: &str, stage: Option<&str>) {
        let events = std::mem::take(&mut *self.events.0.lock().unwrap());
        assert_eq!(events.len(), 2);
        let id = events[0]["request_id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(self.ids.insert(id.into()));
        // Exact allowlist: no request data, credentials or upstream text.
        let mut expected =
            json!({"message":"cloud_vm","action":action,"request_id":id,"outcome":"started"});
        assert_eq!(events[0], expected);
        expected["outcome"] = if let Some(stage) = stage {
            expected["stage"] = json!(stage);
            json!("refused")
        } else {
            json!("success")
        };
        assert_eq!(events[1], expected);
    }

    async fn refused(&mut self, world: &World, req: &Value, stage: &str) {
        let response = world.post_json(VMS, req).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        assert_eq!(
            response.json(),
            json!({"error":{"code":"FLEET_REFUSED","message":"Cloud machine unavailable or access denied."}})
        );
        self.check("bootstrap", Some(stage));
    }
}

#[tokio::test]
async fn vm_diagnostics_identify_refusals_without_disclosing_inputs() {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
    let before = boxd.calls();
    let mut log = CaptureLog::default();
    let subscriber = tracing_subscriber::registry().with(log.events.clone());
    let _guard = tracing::subscriber::set_default(subscriber);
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
