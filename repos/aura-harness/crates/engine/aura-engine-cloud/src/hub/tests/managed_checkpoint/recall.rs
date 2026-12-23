//! Refusing a managed recall must leave a usable cloud writer.
use super::*;
use axum::{Json, Router};
use serde_json::json;

pub(super) fn routes(app: Router, workspace: PathBuf, asked: Arc<Mutex<Vec<String>>>) -> Router {
    let sealed = Arc::clone(&asked);
    app.route(
        "/v1/sync/seal/{agent}/{id}",
        post(
            move |axum::extract::Path((_, id)): axum::extract::Path<(String, String)>| async move {
                sealed.lock().push(format!("seal {id}"));
                Json(json!({"head_seq":0}))
            },
        ),
    )
    .route(
        "/v1/sync/release/{agent}/{id}",
        post(
            move |axum::extract::Path((_, id)): axum::extract::Path<(String, String)>| async move {
                asked.lock().push(format!("release {id}"));
                Json(())
            },
        ),
    )
    .route(
        "/agents/{agent}/head",
        get(|| async { Json(json!({"head_seq":0})) }),
    )
    .route("/agents/{agent}/record", get(|| async { Json(json!([])) }))
    .route("/v1/sync/session/{agent}", get(|| async { Json(()) }))
    .route(
        "/v1/sync/traces",
        get(|| async { Json(json!({"runs":[],"next_since":0})) }),
    )
    .route(
        "/v1/workspace/recall-branches",
        get(move || async move {
            let tip = test_git(&workspace, &["rev-parse", SECOND]);
            Json(json!([[SECOND, tip]]))
        }),
    )
}

#[tokio::test]
async fn recall_releases_a_refused_move_then_copies_the_task_commit_on_retry() {
    let at = managed(Node::Current).await;
    test_git(&at.machine, &["checkout", "-qb", SECOND]);
    let tip = test_commit(&at.machine, "draft", "not shipped");
    test_git(&at.machine, &["checkout", "-q", PIN]);
    test_git(&at.project, &["checkout", "-qb", SECOND]);
    let boot = BootReporter::none();
    let recall = || at.hub.recall(at.agent, "local", &boot);
    let err = recall().await.expect_err("checked out locally");
    assert!(err.to_string().contains("local branch"), "{err}");
    assert!(at.hub.is_placed(at.agent));
    assert_eq!(test_git(&at.machine, &["rev-parse", SECOND]), tip);
    let calls = at.asked.lock().clone();
    let id = calls[0].strip_prefix("seal ").unwrap();
    assert_eq!(calls[1], format!("release {id}"));
    test_git(&at.project, &["checkout", "-q", "main"]);
    recall().await.expect("second move succeeds");
    assert!(!at.hub.is_placed(at.agent));
    assert_eq!(test_git(&at.project, &["rev-parse", SECOND]), tip);
    assert_eq!(at.asked.lock().len(), 3, "no release after teardown");
}

#[tokio::test]
async fn archive_rev140_renewal_resumes_after_sign_in_and_copies_later_vm_only_edits() {
    let at = managed(Node::Current).await;
    let (hub, agent) = (&at.hub, at.agent);
    let first = hub.reserve_archive(agent, 1, 0, false).unwrap().unwrap();
    let failed = CloudError::Auth("could not renew ZID session".into());
    hub.archive_failed(&first, &failed, 1).unwrap();
    assert!(!hub.archive_due(agent, 1, 60_000, false));
    assert!(hub.archive_due(agent, 1, 60_001, false));
    let mut retry = hub.reserve_archive(agent, 1, 2, true).unwrap().unwrap();
    assert!(hub.reserve_archive(agent, 1, 2, true).unwrap().is_none());
    test_git(&at.machine, &["checkout", "-qb", SECOND]);
    let tip = test_commit(&at.machine, "draft", "later VM-only work");
    test_git(&at.machine, &["checkout", "-q", PIN]);
    let boot = BootReporter::none();
    hub.pin_archive(&mut retry).await.unwrap();
    hub.recall_archive(&retry, || true, &boot).await.unwrap();
    assert_eq!(test_git(&at.project, &["rev-parse", SECOND]), tip);
    assert!(!hub.is_placed(agent));
    assert!(!hub.archive_due(agent, 1, u64::MAX, true));
    assert_eq!(at.asked.lock().len(), 1);
}

#[tokio::test]
async fn archive_exp370_timeout_survives_restart_and_empty_or_failed_inventory() {
    let at = managed(Node::Current).await;
    let agent = at.agent;
    let first = at.hub.reserve_archive(agent, 2, 0, false).unwrap().unwrap();
    let timeout = CloudError::Timeout {
        op: "launch advance",
        after: Duration::from_secs(120),
    };
    at.hub.archive_failed(&first, &timeout, 120_000).unwrap();
    let fake = FakeProvider::new();
    let hub =
        test_support::managed_work_hub(at.dir.path(), Arc::clone(&at.hub.store), fake.clone())
            .unwrap();
    hub.start(&HashSet::new()).await;
    assert!(hub.is_placed(agent));
    assert!(!hub.archive_due(agent, 2, 179_999, true));
    let mut retry = hub
        .reserve_archive(agent, 2, 180_000, false)
        .unwrap()
        .unwrap();
    assert_eq!(retry.seal, first.seal);
    assert!(hub.pin_archive(&mut retry).await.is_err());
    fake.timeout_next_get();
    assert!(hub.pin_archive(&mut retry).await.is_err());
    assert!(hub.is_placed(agent));
    assert!(fake.calls_matching("Destroy(").is_empty());
    assert!(!hub.archive_due(agent, 2, 299_999, false));
    assert!(hub.archive_due(agent, 2, 300_000, false));
    hub.shutdown();
}

#[tokio::test]
async fn archive_cannot_end_a_restored_member_or_a_different_generation() {
    let at = managed(Node::Current).await;
    let (hub, agent) = (&at.hub, at.agent);
    let old = hub.reserve_archive(agent, 5, 0, false).unwrap().unwrap();
    let boot = BootReporter::none();
    assert!(hub.recall_archive(&old, || false, &boot).await.is_err());
    let new = hub.reserve_archive(agent, 6, 1, false).unwrap().unwrap();
    assert!(hub.recall_archive(&old, || true, &boot).await.is_err());
    hub.placements
        .lock()
        .agents
        .get_mut(&agent.to_hex())
        .unwrap()
        .owner = Some(alice());
    assert!(hub.recall_archive(&new, || true, &boot).await.is_err());
    assert!(hub.is_placed(agent));
    assert!(at.asked.lock().is_empty());
}

#[tokio::test]
async fn legacy_archive_salvages_work_but_never_cancels_an_unproven_allocation() {
    let at = managed(Node::Current).await;
    let (hub, agent) = (&at.hub, at.agent);
    hub.placements.lock().allocations.clear();
    test_git(&at.machine, &["checkout", "-qb", SECOND]);
    let tip = test_commit(&at.machine, "later", "uncheckpointed VM-only work");
    test_git(&at.machine, &["checkout", "-q", PIN]);
    let mut attempt = hub.reserve_archive(agent, 1, 0, false).unwrap().unwrap();
    hub.pin_archive(&mut attempt).await.unwrap();
    let err = hub
        .recall_archive(&attempt, || true, &BootReporter::none())
        .await
        .unwrap_err();
    assert!(err
        .to_string()
        .contains("cannot verify original allocation"));
    assert_eq!(test_git(&at.project, &["rev-parse", SECOND]), tip);
    assert!(hub.is_placed(agent));
    assert_eq!(at.asked.lock().len(), 2, "release seal after salvage");
    hub.archive_failed(&attempt, &err, 10).unwrap();
    assert!(!hub.archive_due(agent, 1, u64::MAX, true));
}

#[tokio::test]
async fn archive_contention_retries_and_backoff_stops_at_thirty_minutes() {
    let at = managed(Node::Current).await;
    let (hub, agent) = (&at.hub, at.agent);
    let _held = hub.begin_transfer(agent).unwrap();
    let mut now = 0;
    for minutes in [1, 2, 4, 8, 16, 30, 30] {
        let attempt = hub.reserve_archive(agent, 1, now, false).unwrap().unwrap();
        let err = hub
            .recall_archive(&attempt, || true, &BootReporter::none())
            .await
            .unwrap_err();
        hub.archive_failed(&attempt, &err, now).unwrap();
        now += minutes * 60_000;
        assert!(!hub.archive_due(agent, 1, now - 1, false));
        assert!(hub.archive_due(agent, 1, now, false));
    }
    assert!(at.asked.lock().is_empty());
}

#[tokio::test]
async fn verified_archive_after_restart_requires_exact_source_identity() {
    let at = managed(Node::Current).await;
    let agent = at.agent;
    let hex = agent.to_hex();
    let first = at.hub.reserve_archive(agent, 1, 0, false).unwrap().unwrap();
    let original = at.hub.fleet.view(&hex).unwrap().machine;
    // Crash window: the verified copy is durable but cancellation hasn't run.
    at.hub.mark_verified(&first, || Ok(())).unwrap();
    let store = Arc::clone(&at.hub.store);
    drop(at.hub);

    let mut renamed = original.clone();
    renamed.name.push_str("-other");
    let mut foreign = original.clone();
    foreign
        .labels
        .insert(names::LABEL_OWNER.into(), "ffffffff".into());
    let mut unknown = original.clone();
    unknown.labels.remove(names::LABEL_OWNER);
    for (inventory, exact) in [
        (vec![&foreign], false),
        (vec![&renamed], false),
        (vec![&unknown], false),
        (vec![&original, &renamed], false),
        (vec![&original], true),
    ] {
        let fake = FakeProvider::new();
        let hub = test_support::managed_work_hub(at.dir.path(), Arc::clone(&store), fake.clone())
            .unwrap();
        let retry = hub
            .reserve_archive(agent, 1, u64::MAX, false)
            .unwrap()
            .unwrap();
        assert!(hub.fleet.view(&hex).is_none());
        for &machine in &inventory {
            fake.insert_machine(machine.clone());
        }
        let result = hub
            .recall_archive(&retry, || true, &BootReporter::none())
            .await;
        assert!(fake.calls_matching("Destroy(").is_empty());
        if exact {
            result.unwrap();
            assert_eq!(fake.calls_matching("CancelGeneration(").len(), 1);
            assert!(fake.machine(&original.name).is_none());
            assert!(!hub.is_placed(agent));
        } else {
            assert!(result.is_err());
            assert!(fake.calls_matching("CancelGeneration(").is_empty());
            assert!(inventory.iter().all(|m| fake.machine(&m.name).is_some()));
            assert!(hub.is_placed(agent));
        }
    }
}
