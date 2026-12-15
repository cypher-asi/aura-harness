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
        let elapsed = events[1]["duration_ms"]
            .as_str()
            .unwrap()
            .parse::<u64>()
            .unwrap();
        expected["cleanup"] = json!(cleanup);
        expected["duration_ms"] = json!(elapsed.to_string());
        assert_eq!(events[1], expected);
        elapsed
    }

    async fn refused(&mut self, world: &World, req: &Value, stage: &str) {
        self.rollback(world, req, stage, "none").await;
    }
    async fn rollback(&mut self, world: &World, req: &Value, stage: &str, cleanup: &str) -> u64 {
        let response = world.post_json(VMS, req).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        assert_eq!(
            response.json(),
            json!({"error":{"code":"FLEET_REFUSED","message":"Cloud machine unavailable or access denied."}})
        );
        self.terminal("bootstrap", Some(stage), cleanup)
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

async fn linked() -> (FakeBlob, World, FakeBoxd, Value) {
    let blob = FakeBlob::start(Mode::Works).await;
    let (world, boxd) =
        with_store(false, false, None, Some(blob.store(Duration::from_secs(2)))).await;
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

fn authorize(world: &World) {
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
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(log.events.clone()));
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
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(log.events.clone()));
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
        ("retain", "destroy_uncertain"),
    ] {
        let (_blob, world, boxd, req) = linked().await;
        authorize(&world);
        let mut log = CaptureLog::default();
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(log.events.clone()),
        );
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

#[tokio::test]
async fn paired_server() {
    let (_blob, world, boxd, req) = linked().await;
    authorize(&world);
    let baseline = boxd.state().machines.len();
    let valid = boxd.state().claim_reply.replace("PRIVATE".into());
    let events = Events::default();
    let _guard =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(events.clone()));
    let app = paired_router(&world, &boxd, valid);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let status = tokio::task::spawn_blocking(move || {
        std::process::Command::new("timeout")
            .args([
                "30",
                &std::env::var("DESK").unwrap(),
                "paired_client",
                "--nocapture",
            ])
            .env("PAIR", address.to_string())
            .env("SESSION", &world.zid)
            .env("REQUEST", req.to_string())
            .status()
            .unwrap()
    })
    .await
    .unwrap();
    server.abort();
    let _ = server.await;
    assert!(tokio::net::TcpStream::connect(address).await.is_err());
    let rows = events.0.lock().unwrap();
    for row in rows.iter().skip(1).step_by(2) {
        eprintln!("{row}");
    }
    assert!(status.success());
    assert_eq!(rows.len(), 10);
    assert_eq!(rows[3]["stage"], "claim");
    assert_eq!(rows[3]["cleanup"], "destroy_confirmed");
    assert_eq!(boxd.state().machines.len(), baseline);
    for op in ["BuildMachine ", "RetainClaimed ", "DestroyVm "] {
        eprintln!(
            "{op}{}",
            boxd.calls()
                .iter()
                .filter(|call| call.starts_with(op))
                .count()
        );
    }
}

fn paired_router(world: &World, boxd: &FakeBoxd, valid: Option<String>) -> axum::Router {
    let fake = boxd.clone();
    world.app.clone().layer(axum::middleware::from_fn(
        move |req: axum::extract::Request, next: axum::middleware::Next| {
            let fake = fake.clone();
            let valid = valid.clone();
            async move {
                assert_eq!(req.uri().path(), VMS);
                let response = next.run(req).await;
                let mut state = fake.state();
                if !response.status().is_success() {
                    state.claim_reply = valid;
                }
                if let Some((_, bytes)) = state
                    .stdins
                    .iter()
                    .rev()
                    .find(|(cmd, _)| cmd.ends_with("node claim --stdin"))
                {
                    let claim: Value = serde_json::from_slice(bytes).unwrap();
                    std::fs::write("node", claim["node_token"].as_str().unwrap()).unwrap();
                }
                eprintln!(
                    "VM HTTP {} inventory={}",
                    response.status(),
                    state.machines.len()
                );
                response
            }
        },
    ))
}
