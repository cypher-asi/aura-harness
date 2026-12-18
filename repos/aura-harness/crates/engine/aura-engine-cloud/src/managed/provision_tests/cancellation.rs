//! Cancelling a launched managed start against the fake API: tracking goes
//! only on a confirmed cancel, a cancel answered late never removes or
//! marks a replacement, and a cancel for an earlier machine of the same
//! name reaches nothing. A start abandoned while its launch is answered is
//! cancelled once the answer arrives.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

/// Whether `request` cancels a launch (`DELETE /v1/cloud/launches/{id}`).
fn is_launch_cancel(request: &Request) -> bool {
    request.method() == axum::http::Method::DELETE
        && request.uri().path().starts_with("/v1/cloud/launches/")
}

/// Answer a launch's `DELETE` with 503 when `fail` is set.
async fn failing_cancel(fail: bool, request: Request, next: Next) -> Response {
    if fail && is_launch_cancel(&request) {
        return axum::response::IntoResponse::into_response(StatusCode::SERVICE_UNAVAILABLE);
    }
    next.run(request).await
}

#[tokio::test]
async fn managed_cancellation_removes_tracking_only_on_confirmation() {
    for fail in [false, true] {
        let (node, mut calls) = released_probe("success");
        let backend = Arc::new(FakeBackend::default());
        let app = backend
            .router()
            .merge(node)
            .layer(middleware::from_fn(move |r, n| failing_cancel(fail, r, n)));
        let f = serve(backend, app).await;
        let first = f.fleet.provision(request()).await.unwrap();
        check_probe_calls(&mut calls);
        let result = f
            .fleet
            .cancel_claim(&first.agent, &first.machine, "cancelled")
            .await;
        assert_eq!(deletes(&f), 1);
        assert_eq!(
            f.ledger.events(&first.ledger).contains(&VmEvent::Destroyed),
            !fail
        );
        if fail {
            assert!(result.is_err());
            assert!(matches!(
                f.fleet.view(&first.agent).unwrap().state,
                VmState::Error(_)
            ));
            assert_eq!(f.backend.provider.state().vms.len(), 1, "kept");
        } else {
            assert_eq!(result.unwrap(), Some(first.machine.id));
            assert!(!f.fleet.has(&first.agent));
            assert!(f.backend.provider.state().vms.is_empty());
        }
        f.no_old_path();
    }
}

/// Hold the answer of the first launch `DELETE`, done, until `resume`.
async fn held_cancel(
    once: Arc<AtomicBool>,
    held: Arc<Notify>,
    resume: Arc<Notify>,
    request: Request,
    next: Next,
) -> Response {
    let cancel = is_launch_cancel(&request) && !once.swap(true, Ordering::SeqCst);
    let response = next.run(request).await;
    if cancel {
        held.notify_one();
        resume.notified().await;
    }
    response
}

fn deletes(f: &Fixture) -> usize {
    f.seen()
        .iter()
        .filter(|call| call.starts_with("DELETE /v1/cloud/launches/"))
        .count()
}

/// A cancel for `first`, a machine since replaced under the same name,
/// reaches neither the fleet entry nor the replacement's launch.
async fn stale_receipt_reaches_nothing(f: &Fixture, first: &MachineInfo) {
    let sent = deletes(f);
    let stale = f.fleet.cancel_claim(AGENT, first, "stale").await.unwrap();
    assert_eq!(stale, None);
    let provider = f.fleet.provider();
    let managed = provider.managed_bootstrap().unwrap();
    assert!(matches!(
        managed.cancel(first).await,
        Err(CloudError::BadState { op: "cancel", .. })
    ));
    assert_eq!(deletes(f), sent, "no cancel was sent");
    assert_eq!(f.launch_state(), Some(LaunchState::ReadyServer));
}

#[tokio::test]
async fn delayed_managed_cancellation_cannot_remove_or_mark_a_replacement() {
    let (held, resume) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (node, _calls) = released_probe("success");
    let backend = Arc::new(FakeBackend::default());
    let (h, r) = (Arc::clone(&held), Arc::clone(&resume));
    let once = Arc::new(AtomicBool::new(false));
    let app = backend
        .router()
        .merge(node)
        .layer(middleware::from_fn(move |q, n| {
            held_cancel(Arc::clone(&once), Arc::clone(&h), Arc::clone(&r), q, n)
        }));
    let f = serve(backend, app).await;
    let first = f.fleet.provision(request()).await.unwrap();
    let replace = async {
        tokio::time::timeout(Duration::from_secs(5), held.notified())
            .await
            .unwrap();
        f.fleet.detach(&first.agent);
        let next = f.fleet.provision(request()).await.unwrap();
        resume.notify_one();
        next
    };
    let cancel = f
        .fleet
        .cancel_claim(&first.agent, &first.machine, "cancelled");
    let (result, next) = tokio::join!(cancel, replace);
    assert_eq!(result.unwrap(), None);
    let generation =
        |view: &crate::fleet::MachineView| view.machine.labels["aura.generation"].clone();
    assert_ne!(generation(&next), generation(&first));
    let current = f.fleet.view(AGENT).unwrap();
    assert_eq!(current.state, VmState::Ready);
    assert_eq!(generation(&current), generation(&next));
    assert!(!f.ledger.events(&first.ledger).contains(&VmEvent::Destroyed));
    stale_receipt_reaches_nothing(&f, &first.machine).await;
    // The replacement is still this run's launch, so it can be cancelled.
    let removed = f
        .fleet
        .cancel_claim(AGENT, &current.machine, "cancelled")
        .await
        .unwrap();
    assert_eq!(removed, Some(current.machine.id.clone()));
}

/// Hold the start of a launch until `release`, signalling `arrived`.
async fn held_start(
    arrived: Arc<Notify>,
    release: Arc<Notify>,
    request: Request,
    next: Next,
) -> Response {
    let start = request.method() == axum::http::Method::POST
        && request.uri().path() == "/v1/cloud/launches";
    if start {
        arrived.notify_one();
        release.notified().await;
    }
    next.run(request).await
}

#[tokio::test]
async fn a_launch_answered_after_its_start_was_abandoned_is_cancelled() {
    let (arrived, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let backend = Arc::new(FakeBackend::default());
    let (a, r) = (Arc::clone(&arrived), Arc::clone(&release));
    let app = backend.router().layer(middleware::from_fn(move |q, n| {
        held_start(Arc::clone(&a), Arc::clone(&r), q, n)
    }));
    let f = serve(backend, app).await;
    tokio::select! {
        _ = tokio::time::timeout(Duration::from_secs(5), arrived.notified()) => {}
        result = f.fleet.provision(request()) => panic!("unexpected result: {result:?}"),
    }
    release.notify_one();
    for _ in 0..500 {
        if f.launch_state() == Some(LaunchState::Failed) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    f.discarded().await;
}
