use super::super::tests::{provider, sign_in};
use super::*;
use axum::{extract::Path, http::HeaderMap, routing::post, Json, Router};
use serde_json::{json, Value};

type Seen = tokio::sync::mpsc::UnboundedReceiver<(String, String, Value)>;

/// An API that records each request's path, authorization and body, and
/// lists one sleeping account VM.
async fn stub(provider: &mut ManagedProvider) -> (Seen, tokio::task::JoinHandle<()>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/cloud/{service}",
        post(
            move |Path(service): Path<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
                let auth = headers["authorization"].to_str().unwrap().to_string();
                tx.send((service, auth, body.clone())).unwrap();
                let machines = if body["action"] == "list" {
                    vec![json!({"name": "aura-vm-a", "status": "hibernated", "labels": {},
                                "region": "test", "domain": "aura-vm-a.example.invalid"})]
                } else {
                    vec![]
                };
                Json(json!({"machines": machines}))
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    provider.endpoint = format!("http://{}/v1/cloud/fleet", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (rx, server)
}

#[tokio::test]
async fn list_and_destroy_send_only_action_and_name_to_the_vms_api_with_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    let (mut seen, server) = stub(&mut provider).await;
    sign_in(&provider, "session-bearer");

    let listed = provider.account_vms().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "aura-vm-a");
    assert_eq!(listed[0].status, crate::MachineStatus::Hibernated);
    provider.destroy_account_vm("aura-vm-a").await.unwrap();

    for (action, name) in [("list", ""), ("destroy", "aura-vm-a")] {
        let (service, auth, body) = seen.try_recv().unwrap();
        assert_eq!(service, "vms");
        assert_eq!(auth, "Bearer session-bearer");
        assert_eq!(body, json!({"action": action, "name": name}));
    }
    assert!(seen.try_recv().is_err());
    server.abort();
}

#[tokio::test]
async fn a_name_that_is_not_an_account_vm_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut provider = provider(&dir);
    let (mut seen, server) = stub(&mut provider).await;
    sign_in(&provider, "session-bearer");
    for name in ["", "aura-re36-aa", "queue-runner", "aura-vm"] {
        let err = provider.destroy_account_vm(name).await.unwrap_err();
        assert!(matches!(err, CloudError::BadState { .. }), "{name}: {err}");
    }
    assert!(seen.try_recv().is_err());
    server.abort();
}

#[test]
fn the_account_base_is_the_signed_in_owners_vm_name() {
    let dir = tempfile::tempdir().unwrap();
    let provider = provider(&dir);
    assert_eq!(provider.account_base(), None, "signed out");
    sign_in(&provider, "session-bearer");
    let base = provider.account_base().unwrap();
    let hash = base.strip_prefix(VM_PREFIX).unwrap();
    assert_eq!(hash.len(), 32);
    assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
    let owner = blake3::hash(b"aura-owner:zid:test").to_hex();
    assert_eq!(hash, &owner[..32]);
}
