//! Exercise desktop progress and transport limits without waiting on real time.

use super::*;
use crate::boot::{BootEvent, BootReporter, BootStage};
use std::time::Duration;
use tokio::time::Instant;

fn lose_first_replies(backend: &Arc<FakeBackend>, observed: Arc<[AtomicU32; 2]>) -> axum::Router {
    backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let calls = Arc::clone(&observed);
            async move {
                let first = match r.uri().path() {
                    "/v1/cloud/launches" => calls[0].fetch_add(1, Ordering::SeqCst) == 0,
                    path if path.ends_with("/advance") => {
                        calls[1].fetch_add(1, Ordering::SeqCst) == 0
                    }
                    _ => false,
                };
                let response = n.run(r).await;
                if first {
                    // The API committed the request. Its reply never arrives.
                    return std::future::pending().await;
                }
                response
            }
        }))
}

#[tokio::test(start_paused = true)]
async fn stalled_start_and_advance_reuse_the_same_reservation_and_token() {
    let backend = Arc::new(FakeBackend::default());
    backend.provider.state().boot_polls = 1;
    let calls = Arc::new([AtomicU32::new(0), AtomicU32::new(0)]);
    let app = lose_first_replies(&backend, Arc::clone(&calls));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let (boot, mut events) = BootReporter::channel();
    let started = Instant::now();
    let slot = fleet
        .bootstrap_with_reporter(BASE, AGENT, OWNER, "desktop", None, &boot)
        .await
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(140));
    assert_eq!(calls[0].load(Ordering::SeqCst), 2);
    assert_eq!(backend.store.contents().launches.len(), 1);
    assert_eq!(
        backend
            .provider
            .calls_of(aura_launch::fake::Call::Create)
            .len(),
        1
    );
    assert_eq!(backend.node.script().claims.len(), 1);
    let mut waits = Vec::new();
    while let Ok(event) = events.try_recv() {
        let text = format!("{event:?}");
        assert!(!text.contains(slot.node_token.expose()));
        assert!(!text.contains(TOKEN));
        if let BootEvent::Waiting {
            stage: BootStage::Create,
            what,
            ..
        } = event
        {
            waits.push(what);
        }
    }
    assert_eq!(waits.last(), Some(&None));
    let waits = waits.into_iter().flatten().collect::<Vec<_>>().join("\n");
    assert!(waits.contains("reserving"), "{waits}");
    assert_eq!(waits.matches("unconfirmed, retry").count(), 2);
}

#[tokio::test(start_paused = true)]
async fn server_boot_waits_and_failure_are_visible_before_cleanup_finishes() {
    use aura_launch::fake::{Call, FakeFault};
    let backend = Arc::new(FakeBackend::default());
    backend.provider.state().boot_polls = 1;
    backend.provider.fail(Call::Destroy, FakeFault::Timeout, 1);
    backend.node.script().start_exit = 1;
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let (boot, mut events) = BootReporter::channel();
    let request = fleet.bootstrap_with_reporter(BASE, AGENT, OWNER, "desktop", None, &boot);
    tokio::pin!(request);
    let mut saw_boot = false;
    let mut failure = None;
    loop {
        tokio::select! {
            _ = &mut request => panic!("failure should be reported while cleanup is pending"),
            event = events.recv() => match event.unwrap() {
                BootEvent::Log { stderr: true, line, .. } => failure = Some(line),
                BootEvent::Waiting { what: Some(what), .. } if what.contains("cleaning up") => break,
                BootEvent::Waiting { what: Some(what), .. } if what.contains("machine to start") => saw_boot = true,
                _ => {}
            }
        }
    }
    assert!(saw_boot);
    assert_eq!(backend.provider.state().vms.len(), 1);
    let error = request.await.err().unwrap();
    assert!(error.to_string().contains(&failure.unwrap()));
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test(start_paused = true)]
async fn temporary_record_error_after_a_commit_resumes_the_same_launch() {
    use aura_launch::wire::{messages, Phase};
    let backend = Arc::new(FakeBackend::default());
    let starts = Arc::new(AtomicU32::new(0));
    let observed = Arc::clone(&starts);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let starts = Arc::clone(&observed);
            async move {
                let starting = r.uri().path() == "/v1/cloud/launches";
                let response = n.run(r).await;
                if starting && starts.fetch_add(1, Ordering::SeqCst) == 0 {
                    let body = messages::record_unavailable(Phase::Reserve).into_body();
                    return (
                        axum::http::StatusCode::SERVICE_UNAVAILABLE,
                        axum::Json(body),
                    )
                        .into_response();
                }
                response
            }
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    launch(&fleet).await.unwrap();
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert_eq!(backend.store.contents().launches.len(), 1);
    assert_eq!(backend.provider.state().vms.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_different_account_cannot_resume_a_launch() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let driver = fleet.driver(None);
    let mut session = fleet.auth.vault().zid_session().unwrap();
    session.identity_id = "other".into();
    fleet.auth.vault().save_zid_session(&session).unwrap();
    let result = driver
        .drive(
            super::super::request::Call::Start,
            &(),
            aura_launch::wire::Phase::Reserve,
            None,
        )
        .await;
    assert!(matches!(result, Err(CloudError::Auth(_))));
    assert!(backend.store.contents().launches.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_unconfirmed_record_never_authorizes_a_fresh_placement() {
    use aura_launch::wire::{messages, CleanupState, Phase};
    let app = Arc::new(FakeBackend::default())
        .router()
        .layer(middleware::from_fn(|r: Request, n: Layer| async move {
            if r.uri().path().ends_with("/advance") {
                let body = messages::record_unavailable(Phase::Create).into_body();
                return (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    axum::Json(body),
                )
                    .into_response();
            }
            n.run(r).await
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let error = launch(&fleet).await.err().unwrap();
    assert!(!error.is_retryable_launch());
    assert!(matches!(error, CloudError::Launch(failure)
        if failure.code == Code::ServiceNotReady && failure.cleanup == CleanupState::Unknown));
}

/// Exercise both inventory checks with the same generation that the
/// server is trying to clean up. A real owner must still prevent a fork.
#[tokio::test(start_paused = true)]
async fn retry_after_exit_three_cleans_the_failed_generation_and_protects_the_live_one() {
    use aura_launch::fake::{Call, FakeFault};
    let backend = Arc::new(FakeBackend::default());
    let app = with_inventory(&backend);
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let owner = fleet.owner();
    let base = fleet.account_base().unwrap();
    backend.caller().machine_base.clone_from(&base);
    let start = || fleet.bootstrap(&base, AGENT, OWNER, "desktop", None);
    backend.node.script().start_exit = 3;
    backend.provider.fail(Call::Destroy, FakeFault::Timeout, 2);
    let error = start().await.err().unwrap();
    assert!(error.to_string().contains("exit code 3"), "{error}");
    assert_eq!(backend.provider.state().vms.len(), 1);
    for old in [None, Some("aura-legacy-0001")] {
        assert_eq!(
            fleet.placement_blocker(&owner, old, AGENT).await.unwrap(),
            None
        );
    }
    backend.node.script().start_exit = 0;
    let slot = start().await.unwrap();
    fleet.ready(&slot.machine).await.unwrap();
    assert!(start().await.is_err());
    assert_eq!(backend.provider.calls_of(Call::Create).len(), 2);
    assert_eq!(backend.provider.state().vms.len(), 1);
    assert_eq!(
        fleet
            .placement_blocker(&owner, Some(&base), AGENT)
            .await
            .unwrap()
            .as_deref(),
        Some(base.as_str())
    );
}

fn with_inventory(backend: &Arc<FakeBackend>) -> axum::Router {
    let routes = backend.router();
    let inventory = Arc::clone(backend);
    let list = axum::routing::post(move || async move {
        let rows: Vec<_> = inventory
            .provider
            .state()
            .vms
            .values()
            .map(|vm| {
                serde_json::json!({
                    "name": vm.name, "domain": vm.domain, "region": "test",
                    "labels": vm.labels, "status": "running"
                })
            })
            .collect();
        axum::Json(serde_json::json!({"machines": rows}))
    });
    routes
        .route("/v1/cloud/fleet", list.clone())
        .route("/v1/cloud/vms", list)
}

#[tokio::test(start_paused = true)]
async fn a_racing_reservation_reselects_a_free_slot_without_repeating_the_move() {
    use aura_launch::fake::{Call, Row};
    let backend = Arc::new(FakeBackend::default());
    backend.store.contents().racing = Some(Row {
        ordinal: 0,
        machine: BASE.into(),
        generation: "d".repeat(64),
        member: Some("b".repeat(64)),
    });
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let (boot, mut events) = BootReporter::channel();
    let slot = fleet
        .bootstrap_with_reporter(BASE, AGENT, OWNER, "desktop", None, &boot)
        .await
        .unwrap();
    assert_eq!(slot.machine.name, format!("{BASE}-1"));
    assert_eq!(backend.provider.calls_of(Call::Create).len(), 1);
    assert_eq!(backend.store.contents().launches.len(), 1);
    let mut waited = false;
    while let Ok(event) = events.try_recv() {
        if let BootEvent::Waiting {
            what: Some(text), ..
        } = event
        {
            waited |= text.contains("reservation");
        }
    }
    assert!(waited);
}

#[tokio::test(start_paused = true)]
async fn persistent_conflict_keeps_the_same_request_and_stops_with_the_reference() {
    use aura_launch::wire::{messages, StartRequest};
    use axum::{routing::post, Json};
    let attempts = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let seen = Arc::clone(&attempts);
    let app = axum::Router::new().route(
        "/v1/cloud/launches",
        post(move |Json(start): Json<StartRequest>| async move {
            seen.lock()
                .push((start.idempotency_key, start.node_token_hash));
            (
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                Json(
                    messages::slot_contended()
                        .with_request_id("reservation-ref")
                        .into_body(),
                ),
            )
        }),
    );
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let error = fleet
        .launch(BASE, AGENT, OWNER, "desktop", None, &BootReporter::none())
        .await
        .err()
        .unwrap();
    assert!(error.to_string().contains("reservation-ref"), "{error}");
    assert!(!error.is_retryable_launch());
    let attempts = attempts.lock();
    assert_eq!(attempts.len(), 3);
    assert!(attempts.windows(2).all(|pair| pair[0] == pair[1]));
}

#[tokio::test]
async fn placement_checks_only_the_primary_then_start_guards_all_numbered_slots() {
    use aura_launch::fake::{Call, Row};
    use axum::{routing::post, Json};
    use serde_json::{json, Value};
    let backend = Arc::new(FakeBackend::default());
    let (sent, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let router = backend.router().route(
        "/v1/cloud/vms",
        post(move |Json(request): Json<Value>| async move {
            sent.send(request).unwrap();
            Json(json!({"machines":[]}))
        }),
    );
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, router);
    let base = fleet.account_base().unwrap();
    backend.caller().machine_base.clone_from(&base);
    backend.store.contents().rows.push(Row {
        ordinal: 69,
        machine: format!("{base}-69"),
        generation: "d".repeat(64),
        member: Some(AGENT.into()),
    });
    let owner = fleet.owner();
    assert_eq!(
        fleet.placement_blocker(&owner, None, AGENT).await.unwrap(),
        None
    );
    assert_eq!(
        calls.try_recv().unwrap(),
        json!({"action":"get","name":base})
    );
    assert!(fleet
        .bootstrap(&base, AGENT, OWNER, "desktop", None)
        .await
        .is_err());
    assert!(calls.is_empty());
    assert!(backend.provider.calls_of(Call::Create).is_empty());
}
