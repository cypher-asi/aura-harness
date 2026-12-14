use super::*;
use aura_auth::{Vault, ZidIdentity};
use aura_core_auth::ZidSession;
use axum::{http::HeaderMap, response::Redirect, routing::post, Json, Router};
use chrono::Utc;
use serde_json::{json, Value};

fn provider(dir: &tempfile::TempDir) -> ManagedProvider {
    let auth = AuthManager::with_identity(
        Vault::files_at(dir.path()),
        Arc::new(ZidIdentity::new().unwrap()),
    );
    ManagedProvider::new(Arc::new(auth)).unwrap()
}

fn sign_in(provider: &ManagedProvider, token: &str) {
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
            "/v1/cloud/fleet",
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
