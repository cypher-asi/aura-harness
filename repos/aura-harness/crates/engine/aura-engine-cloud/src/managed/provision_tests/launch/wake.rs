//! The power API acknowledges a wake before the guest accepts claims.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

#[derive(Default)]
struct Guest {
    wakes: AtomicUsize,
    probes: AtomicUsize,
    serving: AtomicBool,
    recycled: AtomicBool,
    asleep: AtomicBool,
    delay_power: AtomicBool,
    starting: AtomicBool,
}

fn inventory(machine: &MachineInfo, guest: Arc<Guest>) -> Router {
    let slot = json!({
        "name": machine.name, "labels": machine.labels, "domain": machine.domain,
        "region": "test", "status": "hibernated",
    });
    Router::new().route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| {
            let mut slot = slot.clone();
            let guest = guest.clone();
            async move {
                assert_eq!(body["name"], BASE);
                match body["action"].as_str() {
                    Some("wake") => {
                        if guest.delay_power.load(SeqCst) {
                            std::future::pending::<()>().await;
                        }
                        guest.wakes.fetch_add(1, SeqCst);
                        Json(json!({"machines":[]}))
                    }
                    Some("get") => {
                        if guest.starting.load(SeqCst) {
                            slot["status"] = json!("starting");
                        } else if guest.wakes.load(SeqCst) > 0 && !guest.asleep.load(SeqCst) {
                            slot["status"] = json!("running");
                        }
                        if guest.recycled.load(SeqCst) {
                            slot["labels"]["aura.generation"] = json!("f".repeat(64));
                        }
                        Json(json!({"machines":[slot]}))
                    }
                    _ => panic!("unexpected fleet request"),
                }
            }
        }),
    )
}

fn health(guest: Arc<Guest>) -> Router {
    Router::new().route(
        "/health",
        get(move |headers: HeaderMap| {
            let guest = guest.clone();
            async move {
                assert!(!headers.contains_key("authorization"));
                assert!(!headers.contains_key("x-aura-cloud-hub"));
                assert!(guest.wakes.load(SeqCst) > 0);
                match guest.probes.fetch_add(1, SeqCst) {
                    0 => (StatusCode::BAD_GATEWAY, "starting"),
                    1 => (StatusCode::OK, "<html>proxy</html>"),
                    _ if guest.serving.load(SeqCst) => (StatusCode::OK, r#"{"status":"ok"}"#),
                    _ => (StatusCode::OK, r#"{"status":"starting"}"#),
                }
            }
        }),
    )
}

async fn restart() -> (Fixture, Arc<Guest>, Arc<FakeBackend>) {
    restart_as(false).await
}

async fn restart_as(starting: bool) -> (Fixture, Arc<Guest>, Arc<FakeBackend>) {
    let backend = Arc::new(FakeBackend::default());
    let first = launch_fixture(&backend, "success");
    let machine = first
        .fleet
        .provision(launch_request())
        .await
        .unwrap()
        .machine;
    drop(first);
    let guest = Arc::new(Guest::default());
    guest.starting.store(starting, SeqCst);
    if starting {
        guest.wakes.store(1, SeqCst);
    }
    let app = backend
        .router()
        .merge(inventory(&machine, guest.clone()))
        .merge(health(guest.clone()));
    let second = signed(app);
    let owner = ("0123abcd", vec![]);
    let view = second
        .fleet
        .adopt(AGENT, "0://terminal/test", "project", BASE, owner, None)
        .await
        .unwrap();
    let initial = if starting {
        VmState::Claiming
    } else {
        VmState::Hibernated
    };
    assert_eq!(view.state, initial);
    (second, guest, backend)
}

#[tokio::test(start_paused = true)]
async fn cancelling_a_power_request_never_strands_the_saved_vm_in_waking() {
    let (f, guest, backend) = restart().await;
    guest.delay_power.store(true, SeqCst);
    assert!(
        tokio::time::timeout(Duration::from_secs(1), f.fleet.ensure_awake(AGENT))
            .await
            .is_err()
    );
    assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Hibernated);
    assert_eq!(backend.node.script().claims.len(), 1);
    guest.delay_power.store(false, SeqCst);
    guest.serving.store(true, SeqCst);
    assert_eq!(
        f.fleet.ensure_awake(AGENT).await.unwrap().state,
        VmState::Ready
    );
    assert_eq!(backend.node.script().claims.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_poll_can_confirm_power_during_the_readiness_wait() {
    let (f, guest, backend) = restart_as(true).await;
    let confirm = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        guest.starting.store(false, SeqCst);
        f.fleet.poll().await;
        assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Claiming);
        guest.serving.store(true, SeqCst);
    };
    let (result, ()) = tokio::join!(f.fleet.ensure_awake(AGENT), confirm);
    assert_eq!(result.unwrap().state, VmState::Ready);
    assert_eq!(guest.wakes.load(SeqCst), 1);
    assert_eq!(backend.node.script().claims.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn concurrent_first_messages_wait_for_the_node_then_claim_once() {
    let (f, guest, backend) = restart().await;
    let check = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Claiming);
        assert!(f.fleet.node_token(AGENT).is_none());
        assert_eq!(backend.node.script().claims.len(), 1);
        guest.serving.store(true, SeqCst);
    };
    let (one, two, ()) = tokio::join!(
        f.fleet.ensure_awake(AGENT),
        f.fleet.ensure_awake(AGENT),
        check
    );
    assert_eq!(one.unwrap().state, VmState::Ready);
    assert_eq!(two.unwrap().state, VmState::Ready);
    assert!(f.fleet.node_token(AGENT).is_some());
    assert_eq!(guest.wakes.load(SeqCst), 1);
    assert!(guest.probes.load(SeqCst) >= 4);
    assert_eq!(backend.node.script().claims.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn timeout_preserves_the_vm_and_sends_no_claim_until_a_new_request() {
    let (f, guest, backend) = restart().await;
    let err = f.fleet.ensure_awake(AGENT).await.unwrap_err();
    assert!(matches!(err, CloudError::Node { op: "health", .. }));
    assert_eq!(backend.node.script().claims.len(), 1);
    assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Claiming);
    assert!(f.fleet.node_token(AGENT).is_none());
    guest.serving.store(true, SeqCst);
    assert_eq!(
        f.fleet.ensure_awake(AGENT).await.unwrap().state,
        VmState::Ready
    );
    assert_eq!(guest.wakes.load(SeqCst), 1);
    assert_eq!(backend.node.script().claims.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_confirmed_stop_invalidates_a_cached_token_and_rearms_a_failed_wake() {
    let (f, guest, backend) = restart().await;
    guest.serving.store(true, SeqCst);
    f.fleet.ensure_awake(AGENT).await.unwrap();
    let old = f.fleet.node_token(AGENT).unwrap();
    guest.asleep.store(true, SeqCst);
    f.fleet.poll().await;
    assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Hibernated);
    assert!(f.fleet.node_token(AGENT).is_none());
    guest.serving.store(false, SeqCst);
    assert!(f.fleet.ensure_awake(AGENT).await.is_err());
    assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Claiming);
    f.fleet.poll().await;
    assert_eq!(f.fleet.view(AGENT).unwrap().state, VmState::Hibernated);
    guest.asleep.store(false, SeqCst);
    guest.serving.store(true, SeqCst);
    f.fleet.ensure_awake(AGENT).await.unwrap();
    assert!(old.expose() != f.fleet.node_token(AGENT).unwrap().expose());
    assert_eq!(guest.wakes.load(SeqCst), 3);
    assert_eq!(backend.node.script().claims.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_recycled_name_cannot_receive_the_pending_claim() {
    let (f, guest, backend) = restart().await;
    let recycle = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        guest.recycled.store(true, SeqCst);
        f.fleet.poll().await;
        guest.serving.store(true, SeqCst);
    };
    let (result, ()) = tokio::join!(f.fleet.ensure_awake(AGENT), recycle);
    assert!(matches!(result, Err(CloudError::UnconfirmedBootstrap(_))));
    assert_eq!(backend.node.script().claims.len(), 1);
    assert!(f.fleet.node_token(AGENT).is_none());
}
