use super::*;
use aura_auth::{Vault, ZidIdentity};
use aura_core_auth::ZidSession;
use axum::{http::HeaderMap, response::Redirect, routing::post, Json, Router};
use chrono::Utc;
use serde_json::{json, Value};

pub(super) fn provider(dir: &tempfile::TempDir) -> ManagedProvider {
    let auth = AuthManager::with_identity(
        Vault::files_at(dir.path()),
        Arc::new(ZidIdentity::new().unwrap()),
    );
    ManagedProvider::new(Arc::new(auth)).unwrap()
}

pub(super) fn sign_in(provider: &ManagedProvider, token: &str) {
    provider
        .auth
        .vault()
        .save_zid_session(&ZidSession {
            access_token: token.into(),
            refresh_token: "not-for-the-fleet".into(),
            session_id: "session".into(),
            machine_id: "fixture".into(),
            identity_id: "test".into(),
            email: "test@example.invalid".into(),
            expires_at: Utc::now() + chrono::Duration::hours(1),
            created_at: Utc::now(),
        })
        .unwrap();
}

pub(crate) fn runner_fixture(dir: &tempfile::TempDir, origin: &str) -> ManagedProvider {
    let mut fleet = provider(dir);
    sign_in(&fleet, "fixture-zid");
    fleet.endpoint = format!("{origin}/v1/cloud/fleet");
    fleet
}

fn slot(name: &str, status: &str) -> Value {
    json!({"name": name, "status": status, "labels": {"slot": name, "team": "a=b"},
           "region": "test", "domain": "slot.example.invalid"})
}

type Requests = tokio::sync::mpsc::UnboundedReceiver<(axum::http::HeaderValue, Value)>;
async fn stub(provider: &mut ManagedProvider) -> (String, Requests, tokio::task::JoinHandle<()>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new()
        .route(
            "/v1/cloud/{service}",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    if body["action"] == "select" {
                        return Json(selection());
                    }
                    tx.send((headers["authorization"].clone(), body.clone()))
                        .unwrap();
                    if body["action"] == "bootstrap" {
                        return Json(receipt());
                    }
                    let machines = match body["action"].as_str().unwrap() {
                        "list" => vec![slot("other", "hibernated"), slot("one", "running")],
                        "cancel" => vec![slot("one", "running")],
                        "ensure" => vec![slot("one", "starting")],
                        "wake" | "hibernate" | "destroy" => vec![],
                        "get" if body["name"] == "missing" => vec![],
                        "get" => vec![slot("one", "hibernated")],
                        _ => panic!("unexpected action"),
                    };
                    Json(json!({"machines": machines}))
                },
            ),
        )
        .route(
            "/redirect",
            post(|| async { Redirect::temporary("/v1/cloud/fleet") }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    provider.endpoint = format!("{origin}/v1/cloud/fleet");
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    (origin, rx, server)
}
fn check_requests(rx: &mut Requests) {
    for (action, name) in [
        ("ensure", "one"),
        ("list", ""),
        ("hibernate", "one"),
        ("get", "one"),
        ("wake", "one"),
        ("destroy", "one"),
        ("get", "missing"),
        ("get", "wrong"),
    ] {
        let (auth, body) = rx.try_recv().unwrap();
        assert_eq!(
            auth,
            if action == "ensure" {
                "Bearer first"
            } else {
                "Bearer second"
            }
        );
        assert_eq!(body, json!({"action": action, "name": name}));
    }
}
#[tokio::test]
async fn only_action_and_name_leave_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    assert_eq!(
        provider.endpoint,
        format!("{DEFAULT_AURA_API_URL}/v1/cloud/fleet")
    );
    let (origin, mut rx, server) = stub(&mut provider).await;
    sign_in(&provider, "first");
    let mut spec = NewMachine::named("one");
    spec.labels.insert("slot".into(), "forged".into());
    spec.env.insert("TOKEN".into(), "private".into());
    spec.packages.push("command".into());
    spec.secrets.push("secret".into());
    let machine = provider.create(&spec, &MachineOrigin::Fresh).await.unwrap();
    assert_eq!(machine.status, MachineStatus::Creating);
    assert_eq!(machine.labels["slot"], "one");
    assert!(machine.isolated && !machine.shared);
    assert_eq!((machine.vcpu, machine.memory_bytes), (2, 8 << 30));
    sign_in(&provider, "second");
    let list = provider
        .list(&["team=a=b".into(), "slot=one".into()])
        .await
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, MachineStatus::Running);
    provider.hibernate("one").await.unwrap();
    assert_eq!(
        provider.get("one").await.unwrap().unwrap().status,
        MachineStatus::Hibernated
    );
    provider.wake("one").await.unwrap();
    provider.destroy("one").await.unwrap();
    assert!(provider.get("missing").await.unwrap().is_none());
    assert!(matches!(
        provider.get("wrong").await,
        Err(CloudError::InvalidResponse { .. })
    ));
    check_requests(&mut rx);
    provider.endpoint = format!("{origin}/redirect");
    assert!(provider.get("one").await.is_err());
    assert!(rx.try_recv().is_err());
    server.abort();
}

#[tokio::test]
async fn fleet_refusal_is_not_a_sign_in_prompt_and_response_text_stays_private() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    let refusal = |status: u16, code: &str, message: &str| {
        let body = json!({"error": {"code": code, "message": message}});
        axum::http::Response::builder()
            .status(status)
            .body(body.to_string())
            .unwrap()
            .into()
    };
    for (status, code, message) in [
        (403, "FLEET_GRANT_MISSING", "PRIVATE"),
        (403, "FLEET_RELEASE_CONFLICT", "PRIVATE"),
        (403, "FLEET_GRANT_MISSING", &"x".repeat(4096)),
        (401, "FLEET_RELEASE_CONFLICT", "PRIVATE"),
        (403, "FLEET_REFUSED", "PRIVATE"),
        (403, "FRESH_SIGN_IN_REQUIRED", "PRIVATE"),
        (401, "FRESH_SIGN_IN_REQUIRED", "PRIVATE"),
        (401, "PRIVATE", "FRESH_SIGN_IN_REQUIRED"),
        (401, "FRESH_SIGN_IN_REQUIRED", &"x".repeat(4096)),
        (503, "CLOUD_HUB_BOXD", "PRIVATE"),
    ] {
        let response = refusal(status, code, message);
        let error = provider
            .decode::<Value>("list", response, MAX_RESPONSE_BYTES)
            .await
            .unwrap_err();
        assert!(!error.to_string().contains("PRIVATE"));
        match status {
            403 => assert!(matches!(error, CloudError::FleetDenied("list"))),
            503 => assert!(crate::exec_errors::is_transient(&error)),
            _ if code == "FRESH_SIGN_IN_REQUIRED" && message.len() < 4096 => {
                assert!(matches!(error, CloudError::FreshSignInRequired("list")));
            }
            _ => assert!(matches!(error, CloudError::Auth(_))),
        }
    }
}

#[tokio::test]
async fn refuses_unsupported_operations_before_authentication() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    assert!(matches!(provider.list(&[]).await, Err(CloudError::Auth(_))));
    let mut spec = NewMachine::named("one");
    for origin in [
        MachineOrigin::Fork("other".into()),
        MachineOrigin::Snapshot("snap".into()),
    ] {
        assert!(matches!(
            provider.create(&spec, &origin).await,
            Err(CloudError::Rpc { .. })
        ));
    }
    spec.shared = true;
    assert!(matches!(
        provider.create(&spec, &MachineOrigin::Fresh).await,
        Err(CloudError::Rpc { .. })
    ));
    spec.shared = false;
    spec.isolated = false;
    assert!(matches!(
        provider.create(&spec, &MachineOrigin::Fresh).await,
        Err(CloudError::Rpc { .. })
    ));
    assert!(provider.machine_sizes().await.is_err());
    assert!(provider.set_auto_hibernate("one", 0).await.is_err());
    assert!(provider
        .exec("one", "command", None, TIMEOUT)
        .await
        .is_err());
}

pub(super) fn selection() -> Value {
    json!({"name":"one","build":"0123456789abcdef","commit":"b".repeat(40),"sha256":"a".repeat(64)})
}

pub(super) fn receipt() -> Value {
    let mut machine = slot("one", "running");
    machine["domain"] = json!("one.fleet.example.invalid");
    machine["labels"] = json!({"aura.generation":"c".repeat(64),"aura.install":"test","aura.commit":"b".repeat(40),"aura.role":"agent", "aura.owner":"owner", "aura.agent":"agent-id", "aura.release":"a".repeat(64)});
    let build = "0123456789abcdef";
    json!({"machines": [machine], "build":build, "node_token":"a".repeat(64),
           "claimed":{"node_id":"one","port":8080,"protocol":2,"sealed":0,"build":build,"tools":["git_ship"]}})
}

#[tokio::test]
async fn bootstrap_sends_only_the_slot_binding_and_returns_the_validated_claim() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    let (_, mut rx, server) = stub(&mut provider).await;
    sign_in(&provider, "fresh");
    let ready = provider
        .managed_bootstrap()
        .unwrap()
        .bootstrap("one", "agent-id", "owner", "test", None)
        .await
        .unwrap();
    let (auth, body) = rx.try_recv().unwrap();
    assert_eq!(auth, "Bearer fresh");
    assert_eq!(
        body,
        json!({"action":"bootstrap","install":"test","sha256":"a".repeat(64), "name":"one", "agent":"agent-id", "owner":"owner"})
    );
    assert_eq!(ready.machine.url(), "https://one.fleet.example.invalid");
    assert_eq!(ready.node_token.expose(), "a".repeat(64));
    assert_eq!(ready.claimed.tools, ["git_ship"]);
    assert!(rx.try_recv().is_err());
    server.abort();
}

#[tokio::test]
async fn cancel_rejects_invalid_generations_locally_and_nonempty_replies_without_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    let (_, mut calls, server) = stub(&mut provider).await;
    sign_in(&provider, "fresh");
    let slot: Slot = serde_json::from_value(slot("one", "running")).unwrap();
    let mut machine = MachineInfo::from(slot);
    for generation in [
        None,
        Some("a".repeat(63)),
        Some("A".repeat(64)),
        Some("x".repeat(64)),
    ] {
        if let Some(value) = generation {
            machine.labels.insert("aura.generation".into(), value);
        }
        assert!(matches!(
            provider.cancel(&machine).await,
            Err(CloudError::InvalidResponse { op: "cancel", .. })
        ));
        assert!(calls.try_recv().is_err());
    }
    machine
        .labels
        .insert("aura.generation".into(), "c".repeat(64));
    assert!(matches!(
        provider.cancel(&machine).await,
        Err(CloudError::InvalidResponse { op: "cancel", .. })
    ));
    assert_eq!(
        calls.try_recv().unwrap().1,
        json!({"action":"cancel", "name":"one", "generation":"c".repeat(64)})
    );
    assert!(calls.try_recv().is_err());
    server.abort();
}

#[tokio::test]
async fn bootstrap_rejects_inconsistent_receipts_without_echoing_response_data() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    sign_in(&provider, "fresh");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let cases = invalid_receipts();
    let mut app = Router::new();
    for (i, (pointer, value)) in cases.iter().enumerate() {
        let mut body = receipt();
        *body.pointer_mut(pointer).unwrap() = value.clone();
        app = app.route(
            &format!("/{i}"),
            post(move |Json(req): Json<Value>| async move {
                Json(if req["action"] == "select" {
                    selection()
                } else {
                    body
                })
            }),
        );
    }
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for (i, (pointer, _)) in cases.iter().enumerate() {
        provider.endpoint = format!("{origin}/{i}");
        let result = provider
            .bootstrap("one", "agent-id", "owner", "test", None)
            .await;
        assert!(
            matches!(result, Err(CloudError::UnconfirmedBootstrap(message)) if message == "returned an invalid or mismatched slot receipt"),
            "{pointer}"
        );
    }
    server.abort();
}

fn invalid_receipts() -> Vec<(&'static str, Value)> {
    let mut missing_generation = receipt()["machines"][0]["labels"].clone();
    missing_generation
        .as_object_mut()
        .unwrap()
        .remove("aura.generation");
    vec![
        ("/machines/0/labels", missing_generation),
        ("/machines", json!([])),
        (
            "/machines",
            json!([receipt()["machines"][0], receipt()["machines"][0]]),
        ),
        ("/machines/0/status", json!("starting")),
        ("/machines/0/name", json!("other")),
        ("/machines/0/labels/aura.role", json!("hub")),
        ("/machines/0/labels/aura.owner", json!("other")),
        ("/machines/0/labels/aura.agent", json!("other")),
        ("/machines/0/labels/aura.generation", json!("f".repeat(63))),
        ("/machines/0/labels/aura.generation", json!("A".repeat(64))),
        ("/machines/0/labels/aura.generation", json!("g".repeat(64))),
        ("/machines/0/labels/aura.release", Value::Null),
        ("/machines/0/labels/aura.release", json!("b".repeat(64))),
        ("/machines/0/labels/aura.commit", json!("c".repeat(40))),
        ("/machines/0/labels/aura.release", json!("not-a-sha256")),
        ("/machines/0/domain", json!("one..invalid")),
        ("/machines/0/domain", json!("one.")),
        ("/machines/0/domain", json!("one.example/path")),
        ("/machines/0/domain", json!("one.example:80")),
        ("/machines/0/domain", json!("http://one.example")),
        ("/machines/0/domain", json!("one.boxd.sh@attacker.invalid")),
        ("/machines/0/domain", json!("other.boxd.sh")),
        ("/build", json!("fedcba9876543210")),
        ("/claimed/build", Value::Null),
        ("/claimed/node_id", json!("other")),
        ("/claimed/port", json!(80)),
        ("/claimed/protocol", json!(0)),
        ("/claimed/sealed", json!(1)),
        ("/node_token", json!("not-a-node-token")),
        ("/node_token", json!("x".repeat(64))),
    ]
}

#[tokio::test]
async fn extra_slot_pins_the_exact_name_across_bootstrap() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    sign_in(&provider, "fresh");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    provider.endpoint = format!("http://{}/vm", listener.local_addr().unwrap());
    let app = Router::new().route(
        "/vm",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body["agent"], "agent-id");
            if body["action"] == "select" {
                let mut pin = selection();
                pin["name"] = json!("one-2");
                return Json(pin);
            }
            assert_eq!(body["name"], "one-2");
            let mut r = receipt();
            r["machines"][0]["name"] = json!("one-2");
            r["machines"][0]["domain"] = json!("one-2.fleet.example.invalid");
            r["claimed"]["node_id"] = json!("one-2");
            Json(r)
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let slot = provider
        .bootstrap("one", "agent-id", "owner", "test", None)
        .await
        .unwrap();
    assert_eq!(slot.machine.name, "one-2");
    server.abort();
    for invalid in ["one-0", "one-02", "one-64", "two-1", "one-1-2"] {
        assert!(!super::bootstrap::account_slot("one", invalid));
    }
}

/// aura-api's refusals carry a launch failure beside the old code
/// (`docs/cloud-boot/`, B2): its message is shown, under the old code's
/// error kind, so retry rules stay as they were.
#[tokio::test]
async fn launch_failure_messages_replace_fixed_refusal_text() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    let refusal = |code: &str, message: &str| -> reqwest::Response {
        let body = json!({"error": {"code": code, "phase": "reserve", "next": "ask_admin",
            "launch_code": "CAPACITY_EXHAUSTED", "message": message, "cleanup": {"state": "nothing"}}});
        axum::http::Response::builder()
            .status(403)
            .body(body.to_string())
            .unwrap()
            .into()
    };
    let said = "No free cloud VM slot. Every slot this account is granted is in use.";
    let capacity = provider
        .decode::<Value>("bootstrap", refusal("VM_CAPACITY_EXHAUSTED", said), 4096)
        .await
        .unwrap_err();
    assert!(matches!(&capacity, CloudError::VmRefused { reason, .. } if reason == said));
    let newer = provider
        .decode::<Value>(
            "bootstrap",
            refusal("VM_SOMETHING_NEW", "A newer cause."),
            4096,
        )
        .await
        .unwrap_err();
    assert_eq!(
        newer.to_string(),
        "Cloud VM bootstrap refused (403). A newer cause."
    );
    let occupied = provider
        .decode::<Value>(
            "select",
            refusal("VM_SLOT_OCCUPIED", "VM `a` is not this launch's."),
            4096,
        )
        .await
        .unwrap_err();
    assert!(matches!(&occupied, CloudError::SlotOccupied(text) if text.contains("VM `a`")));
}

#[test]
fn only_launch_failures_are_explained() {
    let table = [
        (json!({"error": {"code": "X", "message": "PRIVATE"}}), None),
        (
            json!({"error": {"phase": "boot", "message": "PRIVATE"}}),
            None,
        ),
        (
            json!({"error": {"phase": "boot", "next": "retry", "message": "  "}}),
            None,
        ),
        (
            json!({"error": {"phase": "boot", "next": "retry", "message": "Line one\u{1b}[31m\nline two"}}),
            Some("Line one[31m\nline two".to_owned()),
        ),
    ];
    for (body, shown) in table {
        assert_eq!(model::explanation(&body), shown, "{body}");
    }
    let long = json!({"error": {"phase": "boot", "next": "retry", "message": "x".repeat(5000)}});
    assert_eq!(model::explanation(&long).unwrap().len(), 600);
}

#[test]
fn a_refusal_without_a_message_keeps_its_fixed_text() {
    let fixed = model::refusal("bootstrap", Some("VM_CLAIM_FAILED"), None);
    assert_eq!(
        fixed.to_string(),
        "Cloud VM bootstrap refused (403). Node claim failed. VM removed."
    );
    assert!(matches!(
        model::refusal("bootstrap", Some("VM_NEW"), None),
        CloudError::FleetDenied("bootstrap")
    ));
}
