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
                    tx.send((headers["authorization"].clone(), body.clone()))
                        .unwrap();
                    let machines = match body["action"].as_str().unwrap() {
                        "list" => vec![slot("other", "hibernated"), slot("one", "running")],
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

/// The old generation cancel is retired: a machine this run did not
/// launch is refused locally, whatever its labels, and nothing is sent.
#[tokio::test]
async fn cancel_of_a_machine_not_launched_in_this_run_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    let (_, mut calls, server) = stub(&mut provider).await;
    sign_in(&provider, "fresh");
    let slot: Slot = serde_json::from_value(slot("one", "running")).unwrap();
    let mut machine = MachineInfo::from(slot);
    for generation in [None, Some("c".repeat(64))] {
        if let Some(value) = generation {
            machine.labels.insert("aura.generation".into(), value);
        }
        assert!(matches!(
            provider.cancel(&machine).await,
            Err(CloudError::BadState { op: "cancel", .. })
        ));
        assert!(calls.try_recv().is_err());
    }
    server.abort();
}

mod launch_refusals;
