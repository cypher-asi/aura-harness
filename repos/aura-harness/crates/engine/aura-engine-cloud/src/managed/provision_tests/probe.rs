//! The probe of a launched machine: it is published only after the probe's
//! task is cleaned up, and any failure or interruption of the probe cancels
//! the launch without echoing what the node said.

use super::*;
use crate::{BootEvent, BootReporter, BootStage, StageState};
use tokio::time::{advance, pause, resume, timeout};

fn safe(text: &str) {
    for secret in ["PRIVATE", TOKEN, "127.0.0.1", "Bearer"] {
        assert!(!text.contains(secret), "{text}");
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
async fn managed_publishes_the_ready_claim_only_after_probe_cleanup() {
    let deleting = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let (stub, mut calls) = probe_stub("success", deleting.clone(), release.clone());
    let f = fixture(stub).await;
    let check_unpublished = async {
        timeout(Duration::from_secs(5), deleting.notified())
            .await
            .expect("the probe reached its last step");
        assert!(f.fleet.view(AGENT).is_none());
        assert!(f.fleet.node_token(AGENT).is_none());
        assert!(f.ledger.rows().is_empty());
        release.notify_one();
    };
    let (result, ()) = tokio::join!(f.fleet.provision(request()), check_unpublished);
    let view = result.unwrap();
    check_probe_calls(&mut calls);
    assert_eq!(view.state, VmState::Ready);
    assert_eq!(view.machine.name, BASE);
    assert_eq!(view.owner, OWNER);
    assert_eq!(f.fleet.node_token(AGENT).unwrap().expose().len(), 64);
    assert_eq!(
        f.fleet.node_build(AGENT).as_deref(),
        Some(aura_launch::fake::BUILD)
    );
    assert_eq!(
        f.ledger.events(&view.ledger),
        [VmEvent::Created, VmEvent::Claimed]
    );
    f.no_old_path();
}

#[tokio::test]
async fn cancellation_during_task_cleanup_closes_claim_and_cancels_only_the_launch() {
    let deleting = Arc::new(tokio::sync::Notify::new());
    let (stub, mut calls) = probe_stub("success", deleting.clone(), Arc::default());
    let f = fixture(stub).await;
    let (boot, mut events) = BootReporter::channel();
    tokio::select! {
        _ = timeout(Duration::from_secs(5), deleting.notified()) => check_probe_calls(&mut calls),
        result = f.fleet.provision_reported(request(), &boot) => panic!("unexpected result: {result:?}"),
    }
    f.discarded().await;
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
        let f = fixture(stub).await;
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
        f.discarded().await;
    }
}

#[tokio::test]
async fn node_refusal_is_not_fleet_denial_and_does_not_echo_response() {
    let stub = Router::new().route(
        "/v1/processes",
        post(|headers: HeaderMap| async move {
            check_node_auth(&headers);
            (StatusCode::FORBIDDEN, "PRIVATE Bearer fake-zid-token")
        }),
    );
    let f = fixture(stub).await;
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
    f.discarded().await;
}

#[tokio::test]
async fn create_503_reports_only_reply_shape_and_cancels_the_launch() {
    let store = r#"{"error":"process store unavailable","ok":false}"#;
    for (body, hint) in [
        (String::new(), "empty reply"),
        (store.to_owned(), "matches unavailable process store"),
        (format!("{store}{}", " ".repeat(4096)), "unknown reply"),
        (
            r#"{"error":"process store unavailable","ok":false,"extra":"PRIVATE"}"#.to_owned(),
            "unknown reply",
        ),
        ("PRIVATE Bearer fake-zid-token".to_owned(), "unknown reply"),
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
        let f = fixture(stub).await;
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
        f.discarded().await;
    }
}
