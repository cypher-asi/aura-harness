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
