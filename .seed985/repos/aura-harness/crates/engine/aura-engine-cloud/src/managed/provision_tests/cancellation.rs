//! Exercise real publication and conditional cleanup against disposable HTTP
//! endpoints. The cancellation reply cannot race ahead of the replacement.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

async fn gated_fixture(
    status: StatusCode,
    resume: Arc<Notify>,
    probe: Arc<Notify>,
) -> (Fixture, UnboundedReceiver<&'static str>) {
    let (node, calls) = probe_stub("success", Arc::new(Notify::new()), probe);
    let (sent, requests) = mpsc::unbounded_channel();
    let second = Arc::new(AtomicBool::new(false));
    let app = node.route(
        "/v1/cloud/vms",
        post(move |Json(body): Json<Value>| async move {
            match body["action"].as_str() {
                Some("select") => (StatusCode::OK, Json(super::super::tests::selection())),
                Some("bootstrap") => {
                    let mut response = receipt();
                    if second.swap(true, Ordering::SeqCst) {
                        response["machines"][0]["labels"]["aura.generation"] =
                            json!("d".repeat(64));
                    }
                    (StatusCode::OK, Json(response))
                }
                Some("cancel") => {
                    sent.send(body).unwrap();
                    resume.notified().await;
                    (status, Json(json!({"machines":[]})))
                }
                _ => panic!("unexpected name-only operation"),
            }
        }),
    );
    (serve(app, requests).await, calls)
}

#[tokio::test]
async fn delayed_managed_cancellation_cannot_remove_or_mark_a_replacement() {
    for status in [StatusCode::OK, StatusCode::FORBIDDEN] {
        let resume = Arc::new(Notify::new());
        let probe = Arc::new(Notify::new());
        let (mut f, mut calls) = gated_fixture(status, resume.clone(), probe.clone()).await;
        probe.notify_one();
        let first = f.fleet.provision(request()).await.unwrap();
        check_probe_calls(&mut calls);
        let agent = &first.agent;
        let replace = async {
            let body = tokio::time::timeout(Duration::from_secs(5), f.calls.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                body,
                json!({"action":"cancel","name":SLOT,"generation":"c".repeat(64)})
            );
            f.fleet.detach(agent);
            probe.notify_one();
            let next = f.fleet.provision(request()).await.unwrap();
            assert_eq!(next.machine.labels["aura.generation"], "d".repeat(64));
            resume.notify_one();
        };
        let cancel = f.fleet.cancel_claim(agent, &first.machine, "cancelled");
        let (result, ()) = tokio::join!(cancel, replace);
        if status.is_success() {
            assert_eq!(result.unwrap(), None);
        } else {
            assert!(result.is_err());
        }
        check_probe_calls(&mut calls);
        assert_eq!(
            f.fleet
                .cancel_claim(agent, &first.machine, "stale")
                .await
                .unwrap(),
            None
        );
        assert!(f.calls.try_recv().is_err());
        let current = f.fleet.view(agent).unwrap();
        assert_eq!(current.state, VmState::Ready);
        assert_eq!(current.machine.labels["aura.generation"], "d".repeat(64));
        assert_eq!(f.fleet.node_token(agent).unwrap().expose(), "a".repeat(64));
        assert!(!f.ledger.events(&first.ledger).contains(&VmEvent::Destroyed));
    }
}

#[tokio::test]
async fn managed_cancellation_removes_tracking_only_on_confirmation() {
    for status in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
        let resume = Arc::new(Notify::new());
        let probe = Arc::new(Notify::new());
        let (mut f, mut calls) = gated_fixture(status, resume.clone(), probe.clone()).await;
        probe.notify_one();
        let first = f.fleet.provision(request()).await.unwrap();
        check_probe_calls(&mut calls);
        resume.notify_one();
        let result = f
            .fleet
            .cancel_claim(&first.agent, &first.machine, "cancelled")
            .await;
        assert_eq!(
            f.calls.try_recv().unwrap(),
            json!({"action":"cancel","name":SLOT,"generation":"c".repeat(64)})
        );
        assert!(f.calls.try_recv().is_err());
        assert_eq!(
            f.ledger.events(&first.ledger).contains(&VmEvent::Destroyed),
            status.is_success()
        );
        if status.is_success() {
            assert_eq!(result.unwrap(), Some(first.machine.id));
            assert!(!f.fleet.has(&first.agent));
        } else {
            assert!(result.is_err());
            assert!(matches!(
                f.fleet.view(&first.agent).unwrap().state,
                VmState::Error(_)
            ));
        }
    }
}
