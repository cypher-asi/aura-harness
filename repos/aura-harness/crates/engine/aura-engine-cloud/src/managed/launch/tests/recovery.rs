//! Faults at the client/API boundary and ownership races.

use super::*;

#[tokio::test]
async fn only_a_missing_or_older_protocol_uses_the_legacy_endpoint() {
    use axum::{http::StatusCode, routing::get};
    for (status, body, supported) in [
        (StatusCode::OK, r#"{"launch_protocol":0}"#, Some(false)),
        (StatusCode::OK, r#"{"launch_protocol":2}"#, Some(true)),
        (StatusCode::OK, "invalid", None),
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable", None),
    ] {
        let app = axum::Router::new().route(
            "/v1/cloud/launches/capabilities",
            get(move || async move { (status, body) }),
        );
        let dir = tempfile::tempdir().unwrap();
        let fleet = serve(&dir, app);
        assert_eq!(fleet.uses_launches().await.ok(), supported);
        if supported.is_none() {
            assert!(fleet.launches_supported.get().is_none());
            let err = fleet
                .bootstrap(BASE, AGENT, OWNER, "desktop", None)
                .await
                .err()
                .unwrap();
            assert!(err.to_string().contains("launch capabilities"), "{err}");
        }
    }
}

/// Emulate the older, member-only lookup on Start. The node token must
/// also match before the client takes ownership of the returned receipt.
#[tokio::test(start_paused = true)]
async fn lost_replies_from_an_older_api_cannot_cancel_an_incumbent() {
    use axum::http::{Method, StatusCode};
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let original = serve(&dir, backend.router());
    let slot = launch(&original).await.unwrap();
    original.ready(&slot.machine).await.unwrap();
    let id = original.launched.lock()[BASE].id;
    let old = backend.store.contents().launches[&id].view(None);
    let counts = Arc::new([AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)]);
    let observed = Arc::clone(&counts);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let old = old.clone();
            let seen = Arc::clone(&observed);
            async move {
                if r.uri().path() == "/v1/cloud/launches" {
                    if seen[0].fetch_add(1, Ordering::SeqCst) == 0 {
                        return StatusCode::BAD_GATEWAY.into_response();
                    }
                    return axum::Json(old).into_response();
                }
                if r.method() == Method::DELETE {
                    seen[2].fetch_add(1, Ordering::SeqCst);
                }
                if r.uri().path().ends_with("/advance")
                    && seen[1].fetch_add(1, Ordering::SeqCst) == 0
                {
                    n.run(r).await;
                    return StatusCode::BAD_GATEWAY.into_response();
                }
                n.run(r).await
            }
        }));
    let dir = tempfile::tempdir().unwrap();
    let attempted = serve(&dir, app);
    let error = launch(&attempted).await.err().unwrap();
    assert!(matches!(error, CloudError::Launch(err) if err.code == Code::NodeTokenMismatch));
    assert_eq!(
        counts.each_ref().map(|n| n.load(Ordering::SeqCst)),
        [2, 2, 0]
    );
    assert!(attempted.launched.lock().is_empty());
    assert_eq!(backend.provider.state().vms.len(), 1);
    assert_eq!(backend.node.script().claims.len(), 1);
}

#[tokio::test]
async fn stale_receipts_cannot_cancel_publish_or_forget_a_replacement() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let old = launch(&fleet).await.unwrap().machine;
    let old_id = fleet.launched.lock()[BASE].id;
    fleet.cancel(&old).await.unwrap();
    assert!(fleet.ready(&old).await.is_err());
    let new = launch(&fleet).await.unwrap().machine;
    assert_eq!(old.name, new.name);
    assert_ne!(old.labels["aura.generation"], new.labels["aura.generation"]);
    assert!(fleet.cancel(&old).await.is_err());
    assert!(fleet.ready(&old).await.is_err());
    let before = backend.node.script().claims.clone();
    let stale = fleet.reclaim(&old, AGENT).await.err().unwrap();
    assert!(matches!(stale, CloudError::Launch(error) if error.code == Code::SlotConflict));
    assert_eq!(backend.node.script().claims, before);
    // A concurrent duplicate DELETE can return after the replacement.
    fleet.cancel_launch(BASE, old_id).await.unwrap();
    let id = fleet.launched.lock()[BASE].id;
    assert_eq!(
        backend.store.contents().launches[&id].state,
        LaunchState::ReadyServer
    );
    fleet.ready(&new).await.unwrap();
    assert_eq!(
        backend.store.contents().launches[&id].state,
        LaunchState::Ready
    );
    assert_eq!(backend.provider.state().vms.len(), 1);
}

#[tokio::test]
async fn mismatched_advance_id_cannot_redirect_the_next_call_or_publish() {
    let backend = Arc::new(FakeBackend::default());
    let app = backend
        .router()
        .layer(middleware::from_fn(|r: Request, n: Layer| async move {
            if r.uri().path().ends_with("/advance") {
                return axum::Json(serde_json::json!({
                    "id": uuid::Uuid::new_v4(), "phase":"create", "state":"pending"
                }))
                .into_response();
            }
            n.run(r).await
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let error = launch(&fleet).await.err().unwrap();
    assert!(matches!(
        error,
        CloudError::InvalidResponse {
            op: "launch advance",
            ..
        }
    ));
    assert!(fleet.launched.lock().is_empty());
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test]
async fn lost_start_ready_and_cancel_replies_do_not_repeat_provider_effects() {
    use aura_launch::fake::Call;
    use axum::http::{Method, StatusCode};
    let backend = Arc::new(FakeBackend::default());
    let counts = Arc::new([AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)]);
    let seen = Arc::clone(&counts);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let seen = Arc::clone(&seen);
            async move {
                let path = r.uri().path();
                let lose = if path == "/v1/cloud/launches" {
                    seen[0].fetch_add(1, Ordering::SeqCst) == 0
                } else if path.ends_with("/ready") {
                    // Only the status read can confirm this acknowledgement.
                    seen[1].fetch_add(1, Ordering::SeqCst);
                    true
                } else {
                    r.method() == Method::DELETE && seen[2].fetch_add(1, Ordering::SeqCst) == 0
                };
                let reply = n.run(r).await;
                if lose {
                    StatusCode::BAD_GATEWAY.into_response()
                } else {
                    reply
                }
            }
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let slot = launch(&fleet).await.unwrap();
    fleet.ready(&slot.machine).await.unwrap();
    fleet.cancel(&slot.machine).await.unwrap();
    assert_eq!(
        counts.each_ref().map(|n| n.load(Ordering::SeqCst)),
        [2, 3, 2]
    );
    assert_eq!(backend.store.contents().launches.len(), 1);
    assert_eq!(backend.provider.calls_of(Call::Create).len(), 1);
    assert_eq!(backend.provider.calls_of(Call::Destroy).len(), 1);
    assert!(backend.store.contents().rows.is_empty());
}

#[tokio::test]
async fn cancel_repeats_delete_even_if_another_request_still_holds_the_launch() {
    use axum::http::Method;
    let backend = Arc::new(FakeBackend::default());
    let seen = Arc::new(AtomicU32::new(0));
    let deletes = Arc::clone(&seen);
    let store = Arc::clone(&backend);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let deletes = Arc::clone(&deletes);
            let store = Arc::clone(&store);
            async move {
                if r.method() == Method::DELETE && deletes.fetch_add(1, Ordering::SeqCst) == 0 {
                    let mut pending = store
                        .store
                        .contents()
                        .launches
                        .values()
                        .next()
                        .unwrap()
                        .view(Some(0));
                    pending.state = LaunchState::Running;
                    return axum::Json(pending).into_response();
                }
                if r.uri().path().ends_with("/advance") && deletes.load(Ordering::SeqCst) > 0 {
                    return axum::http::StatusCode::FORBIDDEN.into_response();
                }
                n.run(r).await
            }
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let slot = launch(&fleet).await.unwrap();
    fleet.cancel(&slot.machine).await.unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    assert!(backend.provider.state().vms.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_stalled_api_is_bounded_and_never_reported_as_clean() {
    use aura_launch::wire::{CleanupState, Phase};
    let backend = Arc::new(FakeBackend::default());
    let calls = Arc::new(AtomicU32::new(0));
    let observed = Arc::clone(&calls);
    let app = backend
        .router()
        .layer(middleware::from_fn(move |r: Request, n: Layer| {
            let observed = Arc::clone(&observed);
            async move {
                if r.uri().path().ends_with("/advance") {
                    observed.fetch_add(1, Ordering::SeqCst);
                    return axum::http::StatusCode::BAD_GATEWAY.into_response();
                }
                n.run(r).await
            }
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let err = launch(&fleet).await.err().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert!(!err.is_retryable_launch());
    let CloudError::Launch(failure) = err else {
        panic!("expected launch error")
    };
    assert_eq!(failure.code, Code::ApiUnreachable);
    assert_eq!(failure.phase, Phase::Create);
    assert_eq!(failure.cleanup, CleanupState::Unknown);
    assert!(backend
        .store
        .contents()
        .launches
        .contains_key(&failure.launch.unwrap()));
}

#[tokio::test(start_paused = true)]
async fn a_pending_cleanup_preserves_the_original_error_when_its_budget_expires() {
    use aura_launch::wire::CleanupState;
    let backend = Arc::new(FakeBackend::default());
    backend.node.script().start_exit = 1;
    let app = backend
        .router()
        .layer(middleware::from_fn(|r: Request, n: Layer| async move {
            let advancing = r.uri().path().ends_with("/advance");
            let response = n.run(r).await;
            if !advancing {
                return response;
            }
            let bytes = axum::body::to_bytes(response.into_body(), 262144)
                .await
                .unwrap();
            let mut view: aura_launch::wire::LaunchView = serde_json::from_slice(&bytes).unwrap();
            view.state = LaunchState::CleanupPending;
            view.cleanup = CleanupState::Pending {
                remaining: vec!["reservation".into()],
            };
            view.retry_after = Some(u32::MAX);
            axum::Json(view).into_response()
        }));
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, app);
    let start = tokio::time::Instant::now();
    let err = launch(&fleet).await.err().unwrap();
    assert_eq!(start.elapsed().as_secs(), 600);
    assert!(!err.is_retryable_launch());
    assert!(err.to_string().contains("reservation"), "{err}");
    assert!(matches!(err, CloudError::Launch(failure) if failure.code == Code::NodeStartFailed));
}

#[tokio::test(start_paused = true)]
async fn a_lost_wake_reply_resumes_only_a_confirmed_pending_wake() {
    use crate::provider::VmProvider;
    use axum::http::{Method, StatusCode};
    for committed in [false, true] {
        let backend = Arc::new(FakeBackend::default());
        let seen = Arc::new([AtomicU32::new(0), AtomicU32::new(0)]);
        let calls = Arc::clone(&seen);
        let app = backend
            .router()
            .layer(middleware::from_fn(move |r: Request, n: Layer| {
                let calls = Arc::clone(&calls);
                async move {
                    if r.uri().path().ends_with("/wake") {
                        calls[0].fetch_add(1, Ordering::SeqCst);
                        if committed {
                            n.run(r).await;
                        }
                        return StatusCode::BAD_GATEWAY.into_response();
                    }
                    if r.method() == Method::GET && !r.uri().path().ends_with("/capabilities") {
                        calls[1].fetch_add(1, Ordering::SeqCst);
                    }
                    n.run(r).await
                }
            }));
        let dir = tempfile::tempdir().unwrap();
        let fleet = serve(&dir, app);
        let slot = launch(&fleet).await.unwrap();
        fleet.ready(&slot.machine).await.unwrap();
        VmProvider::hibernate(&fleet, BASE).await.unwrap();
        let result = VmProvider::wake(&fleet, BASE).await;
        assert_eq!(result.is_ok(), committed, "{result:?}");
        assert_eq!(seen.each_ref().map(|n| n.load(Ordering::SeqCst)), [1, 1]);
        let id = fleet.launched.lock()[BASE].id;
        let expected = if committed {
            LaunchState::Ready
        } else {
            LaunchState::Sleeping
        };
        assert_eq!(backend.store.contents().launches[&id].state, expected);
        assert_eq!(
            backend
                .provider
                .calls_of(aura_launch::fake::Call::Start)
                .len(),
            usize::from(committed)
        );
    }
}

#[tokio::test]
async fn a_renewal_cannot_change_the_pinned_release_or_node_build() {
    let backend = Arc::new(FakeBackend::default());
    let dir = tempfile::tempdir().unwrap();
    let fleet = serve(&dir, backend.router());
    let slot = launch(&fleet).await.unwrap();
    let id = fleet.launched.lock()[BASE].id;
    let original = backend.store.contents().launches[&id].view(None);
    for key in [
        "aura.build",
        "aura.release",
        "aura.install",
        "aura.role",
        "node.build",
    ] {
        let mut view = original.clone();
        let machine = view.machine.as_mut().unwrap();
        if key == "node.build" {
            machine.node.as_mut().unwrap().build = "f".repeat(BUILD.len());
        } else {
            machine
                .labels
                .insert(key.into(), "f".repeat(machine.labels[key].len()));
        }
        let app = backend
            .router()
            .layer(middleware::from_fn(move |r: Request, n: Layer| {
                let view = view.clone();
                async move {
                    if r.uri().path().ends_with("/claim") {
                        return axum::Json(view).into_response();
                    }
                    n.run(r).await
                }
            }));
        let restarted = serve(&dir, app);
        assert!(
            matches!(
                restarted.reclaim(&slot.machine, AGENT).await,
                Err(CloudError::UnconfirmedBootstrap(_))
            ),
            "{key}"
        );
    }
}
