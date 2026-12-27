use super::*;
use crate::{BootEvent, BootReporter, BootStage, StageState};
use tokio::time::{advance, pause, resume, timeout};

fn safe(text: &str) {
    for secret in [
        "PRIVATE",
        "fleet-token",
        &"a".repeat(64),
        "127.0.0.1",
        "Bearer",
    ] {
        assert!(!text.contains(secret));
    }
}

fn stages(events: &mut UnboundedReceiver<BootEvent>) -> Vec<(BootStage, StageState)> {
    let mut rows = Vec::new();
    while let Ok(event) = events.try_recv() {
        safe(&format!("{event:?}"));
        if let BootEvent::Stage { stage, state } = event {
            rows.push((stage, state));
        }
    }
    rows
}

#[tokio::test]
async fn vm_denials_identify_the_request_and_stop_without_retry_or_destroy() {
    for (denied, code) in [
        ("select", "PRIVATE"),
        ("select", "VM_CAPACITY_EXHAUSTED"),
        ("bootstrap", "PRIVATE"),
        ("bootstrap", "VM_SLOT_OCCUPIED"),
        ("bootstrap", "VM_START_UNCONFIRMED"),
    ] {
        let (tx, calls) = mpsc::unbounded_channel();
        let app = Router::new().route(
            "/v1/cloud/vms",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer fleet-token");
                    tx.send(body["action"].clone()).unwrap();
                    if body["action"] == denied {
                        return (
                            StatusCode::FORBIDDEN,
                            Json(json!({"error":{"code":code},"message":"PRIVATE Bearer fleet-token"})),
                        );
                    }
                    (StatusCode::OK, Json(super::super::tests::selection()))
                },
            ),
        );
        let mut f = serve(app, calls).await;
        let (boot, mut events) = BootReporter::channel();
        let err = f
            .fleet
            .provision_reported(request(), &boot)
            .await
            .unwrap_err();
        check_refusal(&err, denied, code);
        assert_eq!(f.calls.try_recv().unwrap(), "select");
        if denied == "bootstrap" {
            assert_eq!(f.calls.try_recv().unwrap(), "bootstrap");
        }
        if code == "VM_SLOT_OCCUPIED" {
            assert_eq!(f.calls.try_recv().unwrap(), "diagnose");
        }
        assert!(f.calls.try_recv().is_err());
        assert!(f.ledger.rows().is_empty());
        assert!(matches!(stages(&mut events).as_slice(), [
            (BootStage::Quota, StageState::Skipped(_)),
            (BootStage::Create, StageState::Started),
            (BootStage::Create, StageState::Failed(note))
        ] if note == &err.to_string()));
    }
}

async fn discarded(f: &mut Fixture) {
    assert!(f.fleet.view(&request().agent).is_none());
    assert!(f.ledger.rows().is_empty());
    assert_eq!(f.calls.try_recv().unwrap(), bootstrap_call());
    let cleanup = timeout(Duration::from_secs(5), f.calls.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        cleanup,
        json!({"action":"cancel", "name":SLOT, "generation":"c".repeat(64)})
    );
    assert!(f.calls.try_recv().is_err());
}

#[tokio::test]
async fn cancellation_during_task_cleanup_closes_claim_and_tears_down_only_the_validated_slot() {
    let deleting = Arc::new(tokio::sync::Notify::new());
    let (stub, mut calls) = probe_stub("success", deleting.clone(), Arc::default());
    let mut f = fixture(stub).await;
    let (boot, mut events) = BootReporter::channel();
    tokio::select! {
        _ = timeout(Duration::from_secs(5), deleting.notified()) => check_probe_calls(&mut calls),
        result = f.fleet.provision_reported(request(), &boot) => panic!("unexpected result: {result:?}"),
    }
    discarded(&mut f).await;
    assert!(matches!(stages(&mut events).as_slice(), [
        (BootStage::Quota, StageState::Skipped(_)),
        (BootStage::Create, StageState::Started),
        (BootStage::Create, StageState::Done {..}),
        (BootStage::Configure, StageState::Skipped(_)),
        (BootStage::Readiness, StageState::Started),
        (BootStage::Readiness, StageState::Failed(note))
    ] if note.contains("Interrupted")));
}

#[tokio::test]
async fn delete_timeout_blocks_publication_but_does_not_mask_failed_work() {
    for (status, expected) in [
        ("success", "delete: node request timed out"),
        ("failure", "disposable task failed: model access denied"),
    ] {
        let deleting = Arc::new(tokio::sync::Notify::new());
        let (stub, mut calls) = probe_stub(status, deleting.clone(), Arc::default());
        let mut f = fixture(stub).await;
        let (boot, mut events) = BootReporter::channel();
        let expire = async {
            timeout(Duration::from_secs(5), deleting.notified())
                .await
                .unwrap();
            pause();
            advance(Duration::from_secs(11)).await;
            resume();
        };
        let (result, ()) = tokio::join!(f.fleet.provision_reported(request(), &boot), expire);
        let err = result.unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
        safe(&format!("{err:?} {err}"));
        assert!(matches!(stages(&mut events).last(),
            Some((BootStage::Readiness, StageState::Failed(note))) if note.contains(expected)));
        check_probe_calls(&mut calls);
        discarded(&mut f).await;
    }
}

#[tokio::test]
async fn node_refusal_is_not_fleet_denial_and_does_not_echo_response() {
    let stub = Router::new().route(
        "/v1/processes",
        post(|headers: HeaderMap| async move {
            check_node_auth(&headers);
            (StatusCode::FORBIDDEN, "PRIVATE Bearer fleet-token")
        }),
    );
    let mut f = fixture(stub).await;
    let (boot, mut events) = BootReporter::channel();
    let err = f
        .fleet
        .provision_reported(request(), &boot)
        .await
        .unwrap_err();
    assert!(matches!(err, CloudError::Node { .. }));
    safe(&format!("{err:?} {err}"));
    assert!(
        matches!(stages(&mut events).last(), Some((BootStage::Readiness, StageState::Failed(note))) if note.contains("create") && note.contains("403"))
    );
    discarded(&mut f).await;
}

#[tokio::test]
async fn create_503_reports_only_reply_shape_and_discards_slot() {
    let store = r#"{"error":"process store unavailable","ok":false}"#;
    for (body, hint) in [
        (String::new(), "empty reply"),
        (store.to_owned(), "matches unavailable process store"),
        (format!("{store}{}", " ".repeat(4096)), "unknown reply"),
        (
            r#"{"error":"process store unavailable","ok":false,"extra":"PRIVATE"}"#.to_owned(),
            "unknown reply",
        ),
        ("PRIVATE Bearer fleet-token".to_owned(), "unknown reply"),
        (
            r#"[false,"process store unavailable"]"#.to_owned(),
            "unknown reply",
        ),
    ] {
        let stub = Router::new().route(
            "/v1/processes",
            post(move |headers: HeaderMap| async move {
                check_node_auth(&headers);
                (StatusCode::SERVICE_UNAVAILABLE, body)
            }),
        );
        let mut f = fixture(stub).await;
        let (boot, mut events) = BootReporter::channel();
        let err = f
            .fleet
            .provision_reported(request(), &boot)
            .await
            .unwrap_err();
        safe(&format!("{err:?} {err}"));
        assert!(matches!(stages(&mut events).last(),
            Some((BootStage::Readiness, StageState::Failed(note)))
            if note.contains("create: HTTP 503") && note.contains(hint)));
        discarded(&mut f).await;
    }
}

async fn delayed_bootstrap(release: Arc<tokio::sync::Notify>) -> Fixture {
    let (tx, calls) = mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/cloud/{service}",
        post(
            move |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer fleet-token");
                if body["action"] == "select" {
                    return Json(super::super::tests::selection());
                }
                tx.send(body.clone()).unwrap();
                if body["action"] == "bootstrap" {
                    release.notified().await;
                    Json(receipt())
                } else {
                    Json(json!({"machines":[]}))
                }
            },
        ),
    );
    serve(app, calls).await
}

#[tokio::test]
async fn late_valid_receipt_after_cancellation_is_discarded_without_publishing() {
    let release = Arc::new(tokio::sync::Notify::new());
    let mut f = delayed_bootstrap(release.clone()).await;
    let (boot, mut events) = BootReporter::channel();
    tokio::select! {
        call = timeout(Duration::from_secs(5), f.calls.recv()) => assert_eq!(call.unwrap().unwrap(),bootstrap_call()),
        result = f.fleet.provision_reported(request(), &boot) => panic!("unexpected result: {result:?}"),
    }
    assert!(
        matches!(stages(&mut events).last(), Some((BootStage::Create,StageState::Failed(note))) if note.contains("Interrupted"))
    );
    release.notify_one();
    let cleanup = timeout(Duration::from_secs(5), f.calls.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        cleanup,
        json!({"action":"cancel", "name":SLOT, "generation":"c".repeat(64)})
    );
    assert!(f.ledger.rows().is_empty());
    assert!(f.fleet.view(&request().agent).is_none());
}

#[tokio::test]
async fn ambiguous_bootstrap_timeout_never_reposts_or_destroys() {
    let mut f = delayed_bootstrap(Arc::default()).await;
    let expire = async {
        let call = timeout(Duration::from_secs(5), f.calls.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(call, bootstrap_call());
        pause();
        advance(TIMEOUT + Duration::from_secs(1)).await;
        resume();
    };
    let (result, ()) = tokio::join!(f.fleet.provision(request()), expire);
    let err = result.unwrap_err();
    safe(&format!("{err:?} {err}"));
    assert!(matches!(err, CloudError::UnconfirmedBootstrap(_)));
    assert!(!crate::exec_errors::is_transient(&err));
    assert!(err.to_string().contains("bootstrap") && err.to_string().contains("timed out"));
    assert!(f.calls.try_recv().is_err());
    assert!(f.ledger.rows().is_empty());
}

#[tokio::test]
async fn occupied_is_diagnosed_once_and_never_becomes_a_placement() {
    for (comparison, expected) in [
        ("match", "original hub"),
        ("mismatch", "conflicts"),
        ("unknown", "Contact support"),
        ("PRIVATE", "Contact support"),
    ] {
        let (tx, calls) = mpsc::unbounded_channel();
        let app = Router::new().route(
            "/v1/cloud/vms",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer fleet-token");
                    tx.send(body["action"].clone()).unwrap();
                    match body["action"].as_str() {
                        Some("select") => (StatusCode::OK, Json(super::super::tests::selection())),
                        Some("bootstrap") => (
                            StatusCode::FORBIDDEN,
                            Json(json!({"error":{"code":"VM_SLOT_OCCUPIED"}})),
                        ),
                        _ => {
                            assert_eq!(body, json!({"action":"diagnose"}));
                            (StatusCode::OK, Json(json!({"comparison":comparison})))
                        }
                    }
                },
            ),
        );
        let mut f = serve(app, calls).await;
        let (boot, _) = BootReporter::channel();
        let err = f
            .fleet
            .provision_reported(request(), &boot)
            .await
            .unwrap_err();
        assert!(matches!(err, CloudError::SlotOccupied(_)));
        safe(&err.to_string());
        assert!(err.to_string().contains(expected));
        for action in ["select", "bootstrap", "diagnose"] {
            assert_eq!(f.calls.try_recv().unwrap(), action);
        }
        assert!(f.calls.try_recv().is_err());
        assert!(f.ledger.rows().is_empty());
    }
}

fn check_refusal(err: &CloudError, denied: &str, code: &str) {
    safe(&format!("{err:?} {err}"));
    assert!(!err.to_string().contains("fleet access"));
    match code {
        "VM_CAPACITY_EXHAUSTED" => assert!(
            matches!(err, CloudError::VmRefused { .. })
                && err.to_string().contains("No authorized cloud VM slot")
        ),
        "VM_START_UNCONFIRMED" => assert!(matches!(err, CloudError::UnconfirmedBootstrap(_))),
        "VM_SLOT_OCCUPIED" => assert!(
            matches!(err, CloudError::SlotOccupied(_))
                && err.to_string().contains("Contact support")
        ),
        _ => assert!(matches!(err, CloudError::FleetDenied(action) if *action == denied)),
    }
}

#[tokio::test]
async fn select_distinguishes_login_from_release_readiness() {
    const ID: &str = "0123456789abcdef0123456789abcdef";
    for (status, code) in [
        (StatusCode::UNAUTHORIZED, "FRESH_SIGN_IN_REQUIRED"),
        (StatusCode::SERVICE_UNAVAILABLE, "HUB_RELEASE_UNAVAILABLE"),
    ] {
        let (tx, calls) = mpsc::unbounded_channel();
        let app = Router::new().route(
            "/v1/cloud/vms",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer fleet-token");
                    tx.send(body["action"].clone()).unwrap();
                    (
                        status,
                        Json(json!({"error":{"code":code,"request_id":ID,
                    "message":"PRIVATE Bearer fleet-token"}})),
                    )
                },
            ),
        );
        let mut f = serve(app, calls).await;
        let (boot, mut events) = BootReporter::channel();
        let err = f
            .fleet
            .provision_reported(request(), &boot)
            .await
            .unwrap_err();
        safe(&format!("{err:?} {err}"));
        if status == StatusCode::UNAUTHORIZED {
            assert!(matches!(err, CloudError::FreshSignInRequired(_)));
        } else {
            assert!(matches!(err, CloudError::SelectionUnavailable(_)));
        }
        assert!(
            err.to_string().contains(code) && err.to_string().contains(ID),
            "{err}"
        );
        assert!(
            matches!(stages(&mut events).last(), Some((BootStage::Create, StageState::Failed(note))) if note == &err.to_string())
        );
        assert_eq!(f.calls.try_recv().unwrap(), "select");
        assert!(f.calls.try_recv().is_err());
        assert!(f.ledger.rows().is_empty());
    }
}
