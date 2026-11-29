use super::*;
use aura_ui::events::WorkflowAction as A;

async fn send(api: &MemoryWorkflows, id: &str, action: A) -> Vec<UiCommand> {
    let (tx, mut rx) = mpsc::channel(8);
    run_and_send(api, &tx, id, action).await;
    drop(tx);
    let mut got = Vec::new();
    while let Some(command) = rx.recv().await {
        got.push(command);
    }
    got
}

fn listed(commands: &[UiCommand]) -> Vec<WorkflowView> {
    match commands.last() {
        Some(UiCommand::SetWorkflows(rows)) => rows.clone(),
        other => panic!("the list goes back last: {other:?}"),
    }
}

fn notice(commands: &[UiCommand]) -> (bool, String) {
    match commands.first() {
        Some(UiCommand::WorkflowNotice(said)) => (said.is_ok(), said.clone().unwrap_or_else(|e| e)),
        other => panic!("a notice comes first: {other:?}"),
    }
}

#[tokio::test]
async fn each_action_changes_the_list_and_says_what_it_did() {
    let api = MemoryWorkflows::default();
    let made = send(
        &api,
        "",
        A::Create {
            name: " nightly ".into(),
        },
    )
    .await;
    assert_eq!(
        notice(&made),
        (true, "Workflow \"nightly\" made".to_string())
    );
    let rows = listed(&made);
    assert_eq!(rows.len(), 1);
    let id = rows[0].id.clone();
    assert_eq!(rows[0].name, "nightly");
    assert!(!rows[0].enabled, "a new workflow starts off");

    let renamed = listed(
        &send(
            &api,
            &id,
            A::Rename {
                name: "build".into(),
            },
        )
        .await,
    );
    assert_eq!(renamed[0].name, "build");

    let enabled = listed(&send(&api, &id, A::SetEnabled { enabled: true }).await);
    assert!(enabled[0].enabled);

    let copied = listed(&send(&api, &id, A::Duplicate).await);
    assert_eq!(copied.len(), 2);
    assert_eq!(copied[1].name, "build copy");
    assert!(!copied[1].enabled, "a copy starts off");
    assert_ne!(copied[1].id, id);

    let ran = send(&api, &id, A::RunNow).await;
    let (ok, text) = notice(&ran);
    assert!(!ok && text.contains("can't run yet"), "{text}");

    let deleted = send(&api, &id, A::Delete).await;
    assert_eq!(notice(&deleted), (true, "Deleted".to_string()));
    let rows = listed(&deleted);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "build copy");
}

#[tokio::test]
async fn a_refresh_only_sends_the_list() {
    let api = MemoryWorkflows::default();
    let sent = send(&api, "", A::Refresh).await;
    assert_eq!(sent.len(), 1);
    assert!(listed(&sent).is_empty());
}

#[tokio::test]
async fn bad_names_and_unknown_ids_are_refused() {
    let api = MemoryWorkflows::default();
    let (ok, text) = notice(&send(&api, "", A::Create { name: "  ".into() }).await);
    assert!(!ok);
    assert_eq!(text, "a workflow needs a name");
    for action in [
        A::Delete,
        A::Duplicate,
        A::RunNow,
        A::Rename { name: "x".into() },
    ] {
        let (ok, text) = notice(&send(&api, "wf-9", action).await);
        assert!(!ok);
        assert_eq!(text, "no workflow wf-9");
    }
}
